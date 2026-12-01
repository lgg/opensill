//! Single media/audio snapshot for all monitor panels.
use crate::winrt::MediaInfo;
use std::{sync::{Arc,Mutex},time::Duration};
use serde::Serialize;
#[derive(Clone,Default,Serialize)]
pub struct Status{pub media:Option<MediaInfo>,pub microphone:Option<crate::audio::Microphone>,pub speaker:Option<crate::audio::Speaker>}
impl Status{
    pub fn for_widgets(mut self,media:bool,call:bool)->Self{
        if !media{self.media=None;}
        if !media&&!call{self.speaker=None;}
        if !call{self.microphone=None;}
        self
    }
}
#[derive(Clone,Default)]
pub struct MediaState{value:Arc<Mutex<Status>>,audio_worker:Arc<Mutex<crate::winrt_worker::Worker>>,media_worker:Arc<Mutex<crate::winrt_worker::Worker>>}
impl MediaState{
    pub fn get(&self)->Status{self.value.lock().unwrap_or_else(|e|e.into_inner()).clone()}
    pub fn start(&self,app:tauri::AppHandle){
        let audio=self.clone();let audio_app=app.clone();
        std::thread::spawn(move||{
            let mut active=false;
            while crate::ensure_running(&audio_app).is_ok(){
                if !crate::displays::demand(&audio_app).audio{
                    if active{
                        let mut worker=audio.audio_worker.lock().unwrap_or_else(|e|e.into_inner());worker.reset();
                        let mut s=audio.value.lock().unwrap_or_else(|e|e.into_inner());s.microphone=None;s.speaker=None;
                        active=false;
                    }
                    std::thread::sleep(Duration::from_secs(1));continue;
                }
                {
                    let mut worker=audio.audio_worker.lock().unwrap_or_else(|e|e.into_inner());
                    let (muted,speaker)=worker.audio_status().unwrap_or((None,None));
                    let mut s=audio.value.lock().unwrap_or_else(|e|e.into_inner());s.microphone=muted;s.speaker=speaker;
                }
                active=true;std::thread::sleep(Duration::from_secs(2));
            }
            audio.audio_worker.lock().unwrap_or_else(|e|e.into_inner()).reset();
        });
        let media=self.clone();
        std::thread::spawn(move||{
            let mut active=false;
            while crate::ensure_running(&app).is_ok(){
                if !crate::displays::demand(&app).media{
                    if active{
                        media.media_worker.lock().unwrap_or_else(|e|e.into_inner()).reset();
                        media.value.lock().unwrap_or_else(|e|e.into_inner()).media=None;
                        active=false;
                    }
                    std::thread::sleep(Duration::from_secs(1));continue;
                }
                {
                    let mut worker=media.media_worker.lock().unwrap_or_else(|e|e.into_inner());
                    let value=worker.media().ok();
                    media.value.lock().unwrap_or_else(|e|e.into_inner()).media=value;
                }
                active=true;std::thread::sleep(Duration::from_secs(3));
            }
            media.media_worker.lock().unwrap_or_else(|e|e.into_inner()).reset();
        });
    }
    pub fn control(&self,action:&str,expected_app:Option<&str>)->Result<Option<bool>,String>{
        let mut worker=self.media_worker.try_lock().map_err(|_|"Media service is busy; retry")?;
        let result=match worker.control(action,expected_app){
            Ok(result)=>result,
            Err(error)=>{
                self.value.lock().unwrap_or_else(|e|e.into_inner()).media=None;
                return Err(error);
            }
        };
        // A refusal can mean capabilities changed. A missing session
        // must invalidate the old title immediately, not leave stale controls
        // on every monitor until the next background poll.
        // Never hold the snapshot lock across native IPC.
        let media=if result.is_some(){worker.media().ok()}else{None};
        self.value.lock().unwrap_or_else(|e|e.into_inner()).media=media;
        Ok(result)
    }
    pub fn change_speaker(&self,volume:Option<u8>,muted:Option<bool>,delta:Option<i8>,expected:String)->Result<crate::audio::Speaker,String>{
        let mut worker=self.audio_worker.try_lock().map_err(|_|"Audio service is busy; retry")?;
        let value=match worker.change_speaker(volume,muted,delta,expected){
            Ok(value)=>value,
            Err(error)=>{self.value.lock().unwrap_or_else(|e|e.into_inner()).speaker=None;return Err(error);}
        };
        self.value.lock().unwrap_or_else(|e|e.into_inner()).speaker=Some(value.clone());Ok(value)
    }
    pub fn change_mic(&self,muted:bool,expected:String)->Result<crate::audio::Microphone,String>{
        let mut worker=self.audio_worker.try_lock().map_err(|_|"Audio service is busy; retry")?;
        let value=match worker.set_mic(muted,expected){
            Ok(value)=>value,
            Err(error)=>{self.value.lock().unwrap_or_else(|e|e.into_inner()).microphone=None;return Err(error);}
        };
        self.value.lock().unwrap_or_else(|e|e.into_inner()).microphone=Some(value.clone());Ok(value)
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn disabled_widgets_do_not_receive_media_or_endpoint_details(){
        let status=Status{
            media:Some(MediaInfo{title:"Private title".into(),..Default::default()}),
            microphone:Some(crate::audio::Microphone{muted:true,device_token:"mic".into()}),
            speaker:Some(crate::audio::Speaker{volume:10,muted:false,device_token:"speaker".into()}),
        };
        let call=status.clone().for_widgets(false,true);
        assert!(call.media.is_none()&&call.speaker.is_some()&&call.microphone.is_some());
        let music=status.clone().for_widgets(true,false);
        assert!(music.media.is_some()&&music.speaker.is_some()&&music.microphone.is_none());
        let hidden=status.clone().for_widgets(false,false);
        assert!(hidden.media.is_none()&&hidden.speaker.is_none()&&hidden.microphone.is_none());
        assert_eq!(status.for_widgets(true,true).media.unwrap().title,"Private title");
    }
}
