//! Default communications microphone and multimedia speaker. Bind mutations
//! to the device identity displayed by the caller, not a newly selected default.
#[derive(Clone,Debug,serde::Serialize,serde::Deserialize)]
pub struct Microphone{pub muted:bool,pub device_token:String}
#[derive(Clone,Debug,serde::Serialize,serde::Deserialize)]
pub struct Speaker{pub volume:u8,pub muted:bool,pub device_token:String}
pub(crate) fn valid_device_token(token:&str)->bool{
    token.len()==64&&token.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f'))
}
fn device_token(id:&str)->String{
    use sha2::{Digest,Sha256};
    format!("{:x}",Sha256::digest(id.as_bytes()))
}
fn check_device(actual:&str,expected:Option<&str>,mutating:bool)->Result<(),String>{
    if mutating&&expected!=Some(actual){return Err("Default audio device changed or was not reviewed; refresh before retrying".into());}
    Ok(())
}
#[cfg(windows)]
fn identity(device:&windows::Win32::Media::Audio::IMMDevice)->Result<String,String>{
    use windows::Win32::System::Com::CoTaskMemFree;
    let id=unsafe{device.GetId()}.map_err(|e|e.to_string())?;
    struct Free(windows::core::PWSTR);
    impl Drop for Free{fn drop(&mut self){unsafe{CoTaskMemFree(Some(self.0.0.cast()));}}}
    if id.is_null(){return Err("Audio endpoint identity unavailable".into());}
    let id=Free(id);
    let value=unsafe{id.0.to_string()}.map_err(|_|"Invalid audio endpoint identity")?;
    if value.is_empty(){return Err("Audio endpoint identity unavailable".into());}
    Ok(device_token(&value))
}
#[cfg(windows)]
pub fn microphone(toggle:bool,expected:Option<&str>)->Result<Microphone,String>{
    use windows::Win32::{Media::Audio::{IMMDeviceEnumerator,MMDeviceEnumerator,eCapture,eCommunications,Endpoints::IAudioEndpointVolume},System::Com::{CoInitializeEx,CoUninitialize,CoCreateInstance,COINIT_MULTITHREADED,CLSCTX_ALL}};
    struct Guard;
    impl Drop for Guard{fn drop(&mut self){unsafe{CoUninitialize()};}}
    unsafe{
        CoInitializeEx(None,COINIT_MULTITHREADED).ok().map_err(|e|e.to_string())?;
        let _guard=Guard;
        let enumerator:IMMDeviceEnumerator=CoCreateInstance(&MMDeviceEnumerator,None,CLSCTX_ALL).map_err(|e|e.to_string())?;
        let device=enumerator.GetDefaultAudioEndpoint(eCapture,eCommunications).map_err(|e|e.to_string())?;
        let device_token=identity(&device)?;
        check_device(&device_token,expected,toggle)?;
        let endpoint:IAudioEndpointVolume=device.Activate(CLSCTX_ALL,None).map_err(|e|e.to_string())?;
        let mut muted=endpoint.GetMute().map_err(|e|e.to_string())?.as_bool();
        if toggle{
            let current=enumerator.GetDefaultAudioEndpoint(eCapture,eCommunications).map_err(|e|e.to_string())?;
            check_device(&identity(&current)?,Some(&device_token),true)?;
            endpoint.SetMute(!muted,std::ptr::null()).map_err(|e|e.to_string())?;
            muted=endpoint.GetMute().map_err(|e|e.to_string())?.as_bool();
        }
        Ok(Microphone{muted,device_token})
    }
}
#[cfg(not(windows))]
pub fn microphone(_:bool,_:Option<&str>)->Result<Microphone,String>{Err("Windows adapter only".into())}

#[cfg(windows)]
pub fn speaker(volume:Option<u8>,toggle:bool,expected:Option<&str>)->Result<Speaker,String>{
    use windows::Win32::{Media::Audio::{IMMDeviceEnumerator,MMDeviceEnumerator,eRender,eMultimedia,Endpoints::IAudioEndpointVolume},System::Com::{CoInitializeEx,CoUninitialize,CoCreateInstance,COINIT_MULTITHREADED,CLSCTX_ALL}};
    if volume.is_some_and(|v|v>100)||volume.is_some()&&toggle{return Err("Choose a volume (0–100) or toggle mute, not both".into());}
    struct Guard;impl Drop for Guard{fn drop(&mut self){unsafe{CoUninitialize()}}}
    unsafe{
        CoInitializeEx(None,COINIT_MULTITHREADED).ok().map_err(|e|e.to_string())?;
        let _guard=Guard;
        let enumerator:IMMDeviceEnumerator=CoCreateInstance(&MMDeviceEnumerator,None,CLSCTX_ALL).map_err(|e|e.to_string())?;
        let device=enumerator.GetDefaultAudioEndpoint(eRender,eMultimedia).map_err(|e|e.to_string())?;
        let device_token=identity(&device)?;
        let mutating=volume.is_some()||toggle;
        check_device(&device_token,expected,mutating)?;
        let endpoint:IAudioEndpointVolume=device.Activate(CLSCTX_ALL,None).map_err(|e|e.to_string())?;
        if mutating{
            let current=enumerator.GetDefaultAudioEndpoint(eRender,eMultimedia).map_err(|e|e.to_string())?;
            check_device(&identity(&current)?,Some(&device_token),true)?;
        }
        if let Some(v)=volume{endpoint.SetMasterVolumeLevelScalar(f32::from(v)/100.,std::ptr::null()).map_err(|e|e.to_string())?;}
        if toggle{let muted=endpoint.GetMute().map_err(|e|e.to_string())?.as_bool();endpoint.SetMute(!muted,std::ptr::null()).map_err(|e|e.to_string())?;}
        let level=endpoint.GetMasterVolumeLevelScalar().map_err(|e|e.to_string())?;
        if !level.is_finite(){return Err("Invalid audio endpoint volume".into());}
        Ok(Speaker{volume:(level.clamp(0.,1.)*100.).round() as u8,muted:endpoint.GetMute().map_err(|e|e.to_string())?.as_bool(),device_token})
    }
}
#[cfg(not(windows))]
pub fn speaker(_:Option<u8>,_:bool,_:Option<&str>)->Result<Speaker,String>{Err("Windows adapter only".into())}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn audio_mutations_require_the_displayed_endpoint(){
        let a=device_token("device-a");let b=device_token("device-b");
        assert!(valid_device_token(&a));assert_ne!(a,b);
        assert!(check_device(&a,Some(&a),true).is_ok());
        assert!(check_device(&a,Some(&b),true).is_err());
        assert!(check_device(&a,None,true).is_err());
        assert!(check_device(&a,None,false).is_ok());
        assert!(!valid_device_token("raw device ID"));
        assert!(!valid_device_token(&"G".repeat(64)));
    }
}
