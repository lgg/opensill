//! Native Windows 10 media and OCR adapters. Initialize COM per blocking operation.
use serde::{Serialize,Deserialize};
#[derive(Clone,Default,Serialize,Deserialize)]
pub struct MediaInfo{pub title:String,pub artist:String,pub app:String,pub playing:bool}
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
#[cfg(windows)]
pub fn media()->Result<MediaInfo,String>{
    use windows::Media::Control::{GlobalSystemMediaTransportControlsSessionManager as Manager,GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status};
    let _com=Com::init()?;
    let manager=Manager::RequestAsync().and_then(|v|v.join()).map_err(|e|e.to_string())?;
    let session=manager.GetCurrentSession().map_err(|_|"No active media session")?;
    let info=session.TryGetMediaPropertiesAsync().and_then(|v|v.join()).map_err(|e|e.to_string())?;
    let playing=session.GetPlaybackInfo().and_then(|v|v.PlaybackStatus()).map(|v|v==Status::Playing).unwrap_or(false);
    Ok(MediaInfo{title:info.Title().map(|v|v.to_string_lossy()).unwrap_or_default(),artist:info.Artist().map(|v|v.to_string_lossy()).unwrap_or_default(),app:session.SourceAppUserModelId().map(|v|v.to_string_lossy()).unwrap_or_default(),playing})
}
#[cfg(not(windows))]
pub fn media()->Result<MediaInfo,String>{Err("Windows adapter only".into())}
#[cfg(windows)]
pub fn ocr(path:&std::path::Path)->Result<String,String>{
    use windows::{core::HSTRING,Storage::{StorageFile,FileAccessMode},Graphics::Imaging::{BitmapDecoder,BitmapPixelFormat,BitmapAlphaMode},Media::Ocr::OcrEngine};
    let _com=Com::init()?;
    let engine=OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_|"Install a Windows OCR language pack")?;
    let file=StorageFile::GetFileFromPathAsync(&HSTRING::from(path.to_string_lossy().as_ref())).and_then(|v|v.join()).map_err(|e|e.to_string())?;
    let stream=file.OpenAsync(FileAccessMode::Read).and_then(|v|v.join()).map_err(|e|e.to_string())?;
    let decoder=BitmapDecoder::CreateAsync(&stream).and_then(|v|v.join()).map_err(|e|e.to_string())?;
    let max=OcrEngine::MaxImageDimension().map_err(|e|e.to_string())?;
    if decoder.PixelWidth().map_err(|e|e.to_string())?>max||decoder.PixelHeight().map_err(|e|e.to_string())?>max{return Err(format!("Image exceeds Windows OCR limit ({max}px); resize first"));}
    let bitmap=decoder.GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Bgra8,BitmapAlphaMode::Ignore).and_then(|v|v.join()).map_err(|e|e.to_string())?;
    let result=engine.RecognizeAsync(&bitmap).and_then(|v|v.join()).map_err(|e|e.to_string())?;
    result.Text().map(|v|v.to_string_lossy()).map_err(|e|e.to_string())
}
#[cfg(not(windows))]
pub fn ocr(_: &std::path::Path)->Result<String,String>{Err("Windows adapter only".into())}

#[cfg(windows)]
pub fn media_control(action:&str)->Result<Option<bool>,String>{
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Manager;
    let _com=Com::init()?;
    let manager=Manager::RequestAsync().and_then(|v|v.join()).map_err(|e|e.to_string())?;
    let Ok(session)=manager.GetCurrentSession()else{return Ok(None)};
    let result=match action{
        "play_pause"=>session.TryTogglePlayPauseAsync(),
        "next"=>session.TrySkipNextAsync(),
        "previous"=>session.TrySkipPreviousAsync(),
        _=>return Err("Unknown media action".into()),
    }.and_then(|v|v.join()).map_err(|e|e.to_string())?;
    Ok(Some(result))
}
#[cfg(not(windows))]
pub fn media_control(_: &str)->Result<Option<bool>,String>{Err("Windows adapter only".into())}
