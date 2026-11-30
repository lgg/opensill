//! Single media/audio snapshot for all monitor panels.
use crate::winrt::MediaInfo;
use std::{sync::{Arc,Mutex},time::Duration};
use serde::Serialize;
#[derive(Clone,Default,Serialize)]
pub struct Status{pub media:Option<MediaInfo>,pub microphone:Option<bool>,pub speaker:Option<crate::audio::Speaker>}
#[derive(Clone,Default)]
pub struct MediaState(Arc<Mutex<Status>>);
impl MediaState{
    pub fn get(&self)->Status{self.0.lock().unwrap_or_else(|e|e.into_inner()).clone()}
    pub fn start(&self){
        let audio=self.clone();
        std::thread::spawn(move||loop{
            let muted=crate::audio::microphone(false).ok();
            let speaker=crate::audio::speaker(None,false).ok();
            {let mut s=audio.0.lock().unwrap_or_else(|e|e.into_inner());s.microphone=muted;s.speaker=speaker;}
            std::thread::sleep(Duration::from_secs(2));
        });
        let media=self.clone();
        std::thread::spawn(move||loop{
            let value=crate::winrt::media().ok();
            media.0.lock().unwrap_or_else(|e|e.into_inner()).media=value;
            std::thread::sleep(Duration::from_secs(3));
        });
    }
    pub fn set_speaker(&self,value:crate::audio::Speaker){self.0.lock().unwrap_or_else(|e|e.into_inner()).speaker=Some(value);}
    pub fn set_mic(&self,value:bool){self.0.lock().unwrap_or_else(|e|e.into_inner()).microphone=Some(value);}
}
