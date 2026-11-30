//! Single media/audio snapshot for all monitor panels.
use crate::winrt::MediaInfo;
use std::{sync::{Arc,Mutex},time::Duration};
use serde::Serialize;
#[derive(Clone,Default,Serialize)]
pub struct Status{pub media:Option<MediaInfo>,pub microphone:Option<bool>,pub speaker:Option<crate::audio::Speaker>}
#[derive(Clone,Default)]
pub struct MediaState{value:Arc<Mutex<Status>>,audio_gate:Arc<Mutex<()>>}
impl MediaState{
    pub fn get(&self)->Status{self.value.lock().unwrap_or_else(|e|e.into_inner()).clone()}
    pub fn start(&self){
        let audio=self.clone();
        std::thread::spawn(move||loop{
            {
                let _gate=audio.audio_gate.lock().unwrap_or_else(|e|e.into_inner());
                let muted=crate::audio::microphone(false).ok();
                let speaker=crate::audio::speaker(None,false).ok();
                let mut s=audio.value.lock().unwrap_or_else(|e|e.into_inner());s.microphone=muted;s.speaker=speaker;
            }
            std::thread::sleep(Duration::from_secs(2));
        });
        let media=self.clone();
        std::thread::spawn(move||loop{
            let value=crate::winrt::media().ok();
            media.value.lock().unwrap_or_else(|e|e.into_inner()).media=value;
            std::thread::sleep(Duration::from_secs(3));
        });
    }
    pub fn change_speaker(&self,volume:Option<u8>,toggle:bool)->Result<crate::audio::Speaker,String>{
        let _gate=self.audio_gate.lock().unwrap_or_else(|e|e.into_inner());
        let value=crate::audio::speaker(volume,toggle)?;
        self.value.lock().unwrap_or_else(|e|e.into_inner()).speaker=Some(value);Ok(value)
    }
    pub fn change_mic(&self)->Result<bool,String>{
        let _gate=self.audio_gate.lock().unwrap_or_else(|e|e.into_inner());
        let value=crate::audio::microphone(true)?;
        self.value.lock().unwrap_or_else(|e|e.into_inner()).microphone=Some(value);Ok(value)
    }
}
