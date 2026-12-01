//! Single media/audio snapshot for all monitor panels.
use crate::winrt::MediaInfo;
use std::{sync::{Arc,Mutex},time::Duration};
use serde::Serialize;
#[derive(Clone,Default,Serialize)]
pub struct Status{pub media:Option<MediaInfo>,pub microphone:Option<crate::audio::Microphone>,pub speaker:Option<crate::audio::Speaker>}
#[derive(Clone,Default)]
pub struct MediaState{value:Arc<Mutex<Status>>,audio_worker:Arc<Mutex<crate::winrt_worker::Worker>>,media_worker:Arc<Mutex<crate::winrt_worker::Worker>>}
impl MediaState{
    pub fn get(&self)->Status{self.value.lock().unwrap_or_else(|e|e.into_inner()).clone()}
    pub fn start(&self){
        let audio=self.clone();
        std::thread::spawn(move||loop{
            {
                let mut worker=audio.audio_worker.lock().unwrap_or_else(|e|e.into_inner());
                let (muted,speaker)=worker.audio_status().unwrap_or((None,None));
                let mut s=audio.value.lock().unwrap_or_else(|e|e.into_inner());s.microphone=muted;s.speaker=speaker;
            }
            std::thread::sleep(Duration::from_secs(2));
        });
        let media=self.clone();
        std::thread::spawn(move||loop{
            {
                let mut worker=media.media_worker.lock().unwrap_or_else(|e|e.into_inner());
                let value=worker.media().ok();
                media.value.lock().unwrap_or_else(|e|e.into_inner()).media=value;
            }
            std::thread::sleep(Duration::from_secs(3));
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
