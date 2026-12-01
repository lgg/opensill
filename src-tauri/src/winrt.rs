//! Native Windows 10 media and OCR adapters. Initialize COM per blocking operation.
use serde::{Serialize,Deserialize};
#[derive(Clone,Default,Serialize,Deserialize)]
pub struct MediaInfo{pub title:String,pub artist:String,pub app:String,pub playing:bool,pub can_toggle:bool,pub can_next:bool,pub can_previous:bool}
#[cfg(windows)]
pub(crate) struct Com;
#[cfg(windows)]
impl Com{
    pub(crate) fn init()->Result<Self,String>{
        use windows::Win32::System::WinRT::{RoInitialize,RO_INIT_MULTITHREADED};
        unsafe{RoInitialize(RO_INIT_MULTITHREADED).map_err(|e|e.to_string())?;}Ok(Self)
    }
}
#[cfg(windows)]
impl Drop for Com{fn drop(&mut self){unsafe{windows::Win32::System::WinRT::RoUninitialize()}}}
fn bounded_media_label(value:String)->String{
    value.chars().filter(|c|!c.is_control()).take(512).collect()
}
pub(crate) fn valid_media_app(value:&str)->bool{
    !value.trim().is_empty()&&value.len()<=1024&&!value.chars().any(char::is_control)
}
#[cfg(windows)]
pub fn media()->Result<MediaInfo,String>{
    use windows::Media::Control::{GlobalSystemMediaTransportControlsSessionManager as Manager,GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status};
    let _com=Com::init()?;
    let manager=Manager::RequestAsync().and_then(|v|v.join()).map_err(|e|e.to_string())?;
    let session=manager.GetCurrentSession().map_err(|_|"No active media session")?;
    let info=session.TryGetMediaPropertiesAsync().and_then(|v|v.join()).map_err(|e|e.to_string())?;
    let playback=session.GetPlaybackInfo().map_err(|e|e.to_string())?;
    let playing=playback.PlaybackStatus().map(|v|v==Status::Playing).unwrap_or(false);
    let controls=playback.Controls().map_err(|e|e.to_string())?;
    let can_toggle=controls.IsPlayPauseToggleEnabled().unwrap_or(false);
    let can_next=controls.IsNextEnabled().unwrap_or(false);let can_previous=controls.IsPreviousEnabled().unwrap_or(false);
    let app=session.SourceAppUserModelId().map(|v|v.to_string_lossy()).unwrap_or_default();
    let identified=valid_media_app(&app);
    Ok(MediaInfo{title:bounded_media_label(info.Title().map(|v|v.to_string_lossy()).unwrap_or_default()),artist:bounded_media_label(info.Artist().map(|v|v.to_string_lossy()).unwrap_or_default()),app:if identified{app}else{String::new()},playing,can_toggle:identified&&can_toggle,can_next:identified&&can_next,can_previous:identified&&can_previous})
}
#[cfg(not(windows))]
pub fn media()->Result<MediaInfo,String>{Err("Windows adapter only".into())}
#[cfg(windows)]
pub fn ocr(path:&std::path::Path)->Result<String,String>{
    use windows::{core::HSTRING,Storage::{StorageFile,FileAccessMode},Graphics::Imaging::{BitmapDecoder,BitmapPixelFormat,BitmapAlphaMode},Media::Ocr::OcrEngine};
    // Revalidate inside the isolated worker, not only in the requesting UI process.
    if !crate::local_path::existing(path)||!path.is_file(){return Err("Image is not an existing local file".into());}
    if std::fs::metadata(path).map_err(|e|e.to_string())?.len()>100*1024*1024{return Err("Image exceeds 100 MB".into());}
    let _com=Com::init()?;
    let engine=OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_|"Install a Windows OCR language pack")?;
    let file=StorageFile::GetFileFromPathAsync(&HSTRING::from(path.to_string_lossy().as_ref())).and_then(|v|v.join()).map_err(|e|e.to_string())?;
    let stream=file.OpenAsync(FileAccessMode::Read).and_then(|v|v.join()).map_err(|e|e.to_string())?;
    let decoder=BitmapDecoder::CreateAsync(&stream).and_then(|v|v.join()).map_err(|e|e.to_string())?;
    let max=OcrEngine::MaxImageDimension().map_err(|e|e.to_string())?;
    let width=decoder.PixelWidth().map_err(|e|e.to_string())?;
    let height=decoder.PixelHeight().map_err(|e|e.to_string())?;
    if width==0||height==0||width>max||height>max||u64::from(width)*u64::from(height)>40_000_000{return Err(format!("Image exceeds Windows OCR limits ({max}px per side, 40 million pixels); resize first"));}
    let bitmap=decoder.GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Bgra8,BitmapAlphaMode::Ignore).and_then(|v|v.join()).map_err(|e|e.to_string())?;
    let result=engine.RecognizeAsync(&bitmap).and_then(|v|v.join()).map_err(|e|e.to_string())?;
    result.Text().map(|v|v.to_string_lossy()).map_err(|e|e.to_string())
}
#[cfg(not(windows))]
pub fn ocr(_: &std::path::Path)->Result<String,String>{Err("Windows adapter only".into())}

// A generic fallback button was rendered without an identified native
// session. It must not silently become a targeted action on a new session.
fn same_media_session(expected_app:Option<&str>,actual:&str)->bool{
    valid_media_app(actual)&&expected_app==Some(actual)
}
#[cfg(windows)]
pub fn media_control(action:&str,expected_app:Option<&str>)->Result<Option<bool>,String>{
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Manager;
    let _com=Com::init()?;
    let manager=Manager::RequestAsync().and_then(|v|v.join()).map_err(|e|e.to_string())?;
    let session=match manager.GetCurrentSession(){
        Ok(session)=>session,
        // windows-core projects a successful null interface as Error::empty(),
        // not an ordinary COM failure (such as access denied).
        Err(e) if e.code()==windows::core::Error::empty().code()=>{
            return if expected_app.is_some(){Err("Media session changed; retry".into())}else{Ok(None)};
        }
        Err(e)=>return Err(format!("Cannot query current media session: {e}")),
    };
    let actual=session.SourceAppUserModelId().map_err(|e|e.to_string())?.to_string_lossy();
    if !same_media_session(expected_app,&actual){return Err("Media session identity unavailable or changed; refresh and retry".into());}
    let controls=session.GetPlaybackInfo().and_then(|p|p.Controls()).map_err(|e|e.to_string())?;
    let supported=match action{"play_pause"=>controls.IsPlayPauseToggleEnabled(),"next"=>controls.IsNextEnabled(),"previous"=>controls.IsPreviousEnabled(),_=>return Err("Unknown media action".into())}.map_err(|e|e.to_string())?;
    if !supported{return Ok(Some(false));}
    let result=match action{
        "play_pause"=>session.TryTogglePlayPauseAsync(),
        "next"=>session.TrySkipNextAsync(),
        "previous"=>session.TrySkipPreviousAsync(),
        _=>return Err("Unknown media action".into()),
    }.and_then(|v|v.join()).map_err(|e|e.to_string())?;
    Ok(Some(result))
}
#[cfg(not(windows))]
pub fn media_control(_: &str,_:Option<&str>)->Result<Option<bool>,String>{Err("Windows adapter only".into())}

#[cfg(test)]
mod metadata_tests{
    use super::*;
    #[test]fn generic_control_does_not_target_newly_discovered_session(){
        assert!(!same_media_session(None,"player.exe"));
        assert!(!same_media_session(Some("old.exe"),"player.exe"));
        assert!(!same_media_session(Some(""),""));
        assert!(same_media_session(Some("player.exe"),"player.exe"));
    }
    #[test]fn bounds_metadata_without_truncating_identity(){
        assert_eq!(bounded_media_label("😀".repeat(513)).chars().count(),512);
        assert_eq!(bounded_media_label("a\0b".into()),"ab");
        assert!(valid_media_app("player.exe"));
        assert!(!valid_media_app(" "));assert!(!valid_media_app("a\0b"));assert!(!valid_media_app(&"x".repeat(1025)));
    }
}
