//! Default communications microphone, not an app-specific call mute.
#[cfg(windows)]
pub fn microphone(toggle: bool) -> Result<bool, String> {
    use windows::Win32::{Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eCommunications, Endpoints::IAudioEndpointVolume}, System::Com::{CoInitializeEx, CoUninitialize, CoCreateInstance, COINIT_MULTITHREADED, CLSCTX_ALL}};
    use windows::core::BOOL;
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
            endpoint.SetMute(BOOL::from(!muted),std::ptr::null()).map_err(|e|e.to_string())?;
            muted=endpoint.GetMute().map_err(|e|e.to_string())?.as_bool();
        }
        Ok(muted)
    }
}
#[cfg(not(windows))]
pub fn microphone(_: bool) -> Result<bool,String> { Err("Windows adapter only".into()) }
