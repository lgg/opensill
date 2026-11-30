//! Default communications microphone, not an app-specific call mute.
#[cfg(windows)]
pub fn microphone(toggle: bool) -> Result<bool, String> {
    use windows::Win32::{Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eCommunications, Endpoints::IAudioEndpointVolume}, System::Com::{CoInitializeEx, CoUninitialize, CoCreateInstance, COINIT_MULTITHREADED, CLSCTX_ALL}};
    struct ComGuard;
    impl Drop for ComGuard { fn drop(&mut self) { unsafe { CoUninitialize() }; } }
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().map_err(|e|e.to_string())?;
        let _com = ComGuard;
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator,None,CLSCTX_ALL).map_err(|e|e.to_string())?;
        let device=enumerator.GetDefaultAudioEndpoint(eCapture,eCommunications).map_err(|e|e.to_string())?;
        let endpoint: IAudioEndpointVolume=device.Activate(CLSCTX_ALL,None).map_err(|e|e.to_string())?;
        let mut muted=endpoint.GetMute().map_err(|e|e.to_string())?.as_bool();
        if toggle {
            endpoint.SetMute(!muted,std::ptr::null()).map_err(|e|e.to_string())?;
            muted=endpoint.GetMute().map_err(|e|e.to_string())?.as_bool();
        }
        Ok(muted)
    }
}
#[cfg(not(windows))]
pub fn microphone(_: bool) -> Result<bool,String> { Err("Windows adapter only".into()) }

#[derive(Clone,Copy,Debug,serde::Serialize,serde::Deserialize)]
pub struct Speaker{pub volume:u8,pub muted:bool}
#[cfg(windows)]
pub fn speaker(volume:Option<u8>,toggle:bool)->Result<Speaker,String>{
    use windows::Win32::{Media::Audio::{IMMDeviceEnumerator,MMDeviceEnumerator,eRender,eMultimedia,Endpoints::IAudioEndpointVolume},System::Com::{CoInitializeEx,CoUninitialize,CoCreateInstance,COINIT_MULTITHREADED,CLSCTX_ALL}};
    if volume.is_some_and(|v|v>100){return Err("Volume must be 0–100".into());}
    struct Guard;impl Drop for Guard{fn drop(&mut self){unsafe{CoUninitialize()}}}
    unsafe{
        CoInitializeEx(None,COINIT_MULTITHREADED).ok().map_err(|e|e.to_string())?;
        let _guard=Guard;
        let enumerator:IMMDeviceEnumerator=CoCreateInstance(&MMDeviceEnumerator,None,CLSCTX_ALL).map_err(|e|e.to_string())?;
        let device=enumerator.GetDefaultAudioEndpoint(eRender,eMultimedia).map_err(|e|e.to_string())?;
        let endpoint:IAudioEndpointVolume=device.Activate(CLSCTX_ALL,None).map_err(|e|e.to_string())?;
        if let Some(v)=volume{endpoint.SetMasterVolumeLevelScalar(f32::from(v)/100.,std::ptr::null()).map_err(|e|e.to_string())?;}
        if toggle{let muted=endpoint.GetMute().map_err(|e|e.to_string())?.as_bool();endpoint.SetMute(!muted,std::ptr::null()).map_err(|e|e.to_string())?;}
        let level=endpoint.GetMasterVolumeLevelScalar().map_err(|e|e.to_string())?;
        if !level.is_finite(){return Err("Invalid audio endpoint volume".into());}
        Ok(Speaker{volume:(level.clamp(0.,1.)*100.).round() as u8,muted:endpoint.GetMute().map_err(|e|e.to_string())?.as_bool()})
    }
}
#[cfg(not(windows))]
pub fn speaker(_:Option<u8>,_:bool)->Result<Speaker,String>{Err("Windows adapter only".into())}
