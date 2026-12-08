//! Single media/audio snapshot for all monitor panels.
use crate::winrt::MediaInfo;
use serde::Serialize;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
#[derive(Clone, Default, Serialize)]
pub struct Status {
    pub media: Option<MediaInfo>,
    pub media_available: bool,
    pub microphone: Option<crate::audio::Microphone>,
    pub speaker: Option<crate::audio::Speaker>,
}
impl Status {
    fn set_media(&mut self, result: Result<Option<MediaInfo>, String>) {
        self.media_available = result.is_ok();
        self.media = result.ok().flatten();
    }
    pub fn for_widgets(mut self, media: bool, call: bool) -> Self {
        if !media {
            self.media = None;
            self.media_available = false;
        }
        if !media && !call {
            self.speaker = None;
        }
        if !call {
            self.microphone = None;
        }
        self
    }
}
#[derive(Clone, Default)]
pub struct MediaState {
    value: Arc<Mutex<Status>>,
    audio_worker: Arc<Mutex<crate::winrt_worker::Worker>>,
    media_worker: Arc<Mutex<crate::winrt_worker::Worker>>,
}
impl MediaState {
    pub fn get(&self) -> Status {
        self.value.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub fn start(&self, app: tauri::AppHandle) {
        let audio = self.clone();
        let audio_app = app.clone();
        std::thread::spawn(move || {
            while crate::ensure_running(&audio_app).is_ok() {
                if !crate::displays::demand(&audio_app).audio {
                    if let Ok(mut worker) = audio.audio_worker.try_lock() {
                        worker.reset();
                        let mut s = audio.value.lock().unwrap_or_else(|e| e.into_inner());
                        s.microphone = None;
                        s.speaker = None;
                    }
                    std::thread::sleep(Duration::from_secs(1));
                    continue;
                }
                {
                    let mut worker = audio.audio_worker.lock().unwrap_or_else(|e| e.into_inner());
                    let (muted, speaker) = worker.audio_status().unwrap_or((None, None));
                    let mut s = audio.value.lock().unwrap_or_else(|e| e.into_inner());
                    s.microphone = muted;
                    s.speaker = speaker;
                }
                std::thread::sleep(Duration::from_secs(2));
            }
            audio
                .audio_worker
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .reset();
        });
        let media = self.clone();
        std::thread::spawn(move || {
            while crate::ensure_running(&app).is_ok() {
                if !crate::displays::demand(&app).media {
                    if let Ok(mut worker) = media.media_worker.try_lock() {
                        worker.reset();
                        media
                            .value
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .set_media(Err("Media not requested".into()));
                    }
                    std::thread::sleep(Duration::from_secs(1));
                    continue;
                }
                {
                    let mut worker = media.media_worker.lock().unwrap_or_else(|e| e.into_inner());
                    let value = worker.media();
                    media
                        .value
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .set_media(value);
                }
                std::thread::sleep(Duration::from_secs(3));
            }
            media
                .media_worker
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .reset();
        });
    }
    pub fn control(
        &self,
        action: &str,
        expected_app: Option<&str>,
        revoked: impl Fn() -> bool,
    ) -> Result<Option<bool>, String> {
        let mut worker = self
            .media_worker
            .try_lock()
            .map_err(|_| "Media service is busy; retry")?;
        let result = match worker.control(action, expected_app, &revoked) {
            Ok(result) => result,
            Err(error) => {
                self.value
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .set_media(Err(error.clone()));
                return Err(error);
            }
        };
        // A refusal can mean capabilities changed. A missing session
        // must invalidate the old title immediately, not leave stale controls
        // on every monitor until the next background poll.
        // Never hold the snapshot lock across native IPC.
        let media = if revoked() {
            Err("Media review revoked".into())
        } else if result.is_none() {
            Ok(None)
        } else {
            worker.media()
        };
        self.value
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_media(media);
        Ok(result)
    }
    pub fn change_speaker(
        &self,
        volume: Option<u8>,
        muted: Option<bool>,
        delta: Option<i8>,
        expected: String,
        revoked: impl Fn() -> bool,
    ) -> Result<crate::audio::Speaker, String> {
        let mut worker = self
            .audio_worker
            .try_lock()
            .map_err(|_| "Audio service is busy; retry")?;
        let value = match worker.change_speaker(volume, muted, delta, expected, revoked) {
            Ok(value) => value,
            Err(error) => {
                self.value.lock().unwrap_or_else(|e| e.into_inner()).speaker = None;
                return Err(error);
            }
        };
        self.value.lock().unwrap_or_else(|e| e.into_inner()).speaker = Some(value.clone());
        Ok(value)
    }
    pub fn change_mic(
        &self,
        muted: bool,
        expected: String,
        revoked: impl Fn() -> bool,
    ) -> Result<crate::audio::Microphone, String> {
        let mut worker = self
            .audio_worker
            .try_lock()
            .map_err(|_| "Audio service is busy; retry")?;
        let value = match worker.set_mic(muted, expected, revoked) {
            Ok(value) => value,
            Err(error) => {
                self.value
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .microphone = None;
                return Err(error);
            }
        };
        self.value
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .microphone = Some(value.clone());
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disabled_widgets_do_not_receive_media_or_endpoint_details() {
        let status = Status {
            media: Some(MediaInfo {
                title: "Private title".into(),
                ..Default::default()
            }),
            media_available: true,
            microphone: Some(crate::audio::Microphone {
                muted: true,
                device_token: "mic".into(),
            }),
            speaker: Some(crate::audio::Speaker {
                volume: 10,
                muted: false,
                device_token: "speaker".into(),
            }),
        };
        let call = status.clone().for_widgets(false, true);
        assert!(
            call.media.is_none()
                && !call.media_available
                && call.speaker.is_some()
                && call.microphone.is_some()
        );
        let music = status.clone().for_widgets(true, false);
        assert!(music.media.is_some() && music.speaker.is_some() && music.microphone.is_none());
        let hidden = status.clone().for_widgets(false, false);
        assert!(hidden.media.is_none() && hidden.speaker.is_none() && hidden.microphone.is_none());
        assert_eq!(
            status.for_widgets(true, true).media.unwrap().title,
            "Private title"
        );
    }
}

#[cfg(test)]
mod availability_tests {
    use super::*;
    #[test]
    fn unavailable_empty_and_identified_sessions_remain_distinct() {
        let mut s = Status::default();
        assert!(!s.media_available);
        s.set_media(Ok(None));
        assert!(s.media_available && s.media.is_none());
        s.set_media(Ok(Some(MediaInfo {
            app: "player".into(),
            ..Default::default()
        })));
        assert!(s.media_available && s.media.is_some());
        s.set_media(Err("worker timed out".into()));
        assert!(!s.media_available && s.media.is_none());
        assert!(!s.for_widgets(false, true).media_available);
    }
}
