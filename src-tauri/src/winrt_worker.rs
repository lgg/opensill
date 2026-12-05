//! Native WinRT operations can wait indefinitely on a COM broker or app provider.
//! Use independent workers for media, OCR and optional Windows clipboard history.
use crate::{
    system_clipboard::Item,
    winrt::{MediaInfo, OcrLanguage},
};
use serde::{Deserialize, Serialize};
use std::{io, time::Duration};

const REQUEST_LIMIT: usize = 64 * 1024;
const RESPONSE_LIMIT: usize = 512 * 1024;
#[derive(Serialize, Deserialize)]
enum Request {
    Media,
    MediaControl(String, Option<String>),
    Ocr(String, Option<String>),
    OcrLanguages,
    History,
    Restore(String),
    AudioStatus,
    MicrophoneSet(bool, String),
    Speaker(Option<u8>, Option<bool>, Option<i8>, String),
}
#[derive(Serialize, Deserialize)]
enum Response {
    Media(Option<MediaInfo>),
    Control(Option<bool>),
    Text(String),
    OcrLanguages(Vec<OcrLanguage>),
    History(Vec<Item>),
    Restored,
    AudioStatus(
        Option<crate::audio::Microphone>,
        Option<crate::audio::Speaker>,
    ),
    Mic(crate::audio::Microphone),
    Speaker(crate::audio::Speaker),
}
type Reply = Result<Response, String>;
#[derive(Debug)]
enum RequestError {
    Invalid,
    BudgetExhausted,
    Cancelled,
    RevokedBeforeDispatch,
    Timeout,
    Unavailable,
    Unsupported,
    Native(String),
}
impl From<RequestError> for String {
    fn from(error: RequestError) -> Self {
        match error {
            RequestError::Invalid => "Invalid native request".into(),
            RequestError::BudgetExhausted => "Windows operation time budget exhausted".into(),
            RequestError::Cancelled => "Windows operation cancelled".into(),
            RequestError::RevokedBeforeDispatch => {
                "Windows operation cancelled before dispatch".into()
            }
            RequestError::Timeout => {
                "Windows operation timed out; state may have changed. Check before retrying.".into()
            }
            RequestError::Unavailable => "Windows operation unavailable; retry.".into(),
            RequestError::Unsupported => "Windows adapter only".into(),
            RequestError::Native(message) => message,
        }
    }
}

fn restore_error(error: RequestError) -> String {
    match error {
        RequestError::Cancelled => {
            "Windows history restore cancelled; clipboard may have changed. Check before retrying."
                .into()
        }
        other => other.into(),
    }
}

fn valid(r: &Request) -> bool {
    match r {
        Request::Media | Request::History | Request::AudioStatus | Request::OcrLanguages => true,
        Request::MicrophoneSet(_, token) => crate::audio::valid_device_token(token),
        Request::Speaker(volume, muted, delta, token) => {
            crate::audio::valid_speaker_request(*volume, *muted, *delta)
                && crate::audio::valid_device_token(token)
        }
        Request::MediaControl(s, app) => match (s.as_str(), app.as_deref()) {
            ("play" | "pause", Some(a)) => crate::winrt::valid_media_app(a),
            ("next" | "previous", a) => a.is_none_or(crate::winrt::valid_media_app),
            ("play_pause", None) => true,
            _ => false,
        },
        Request::Ocr(s, language) => {
            !s.is_empty()
                && s.len() <= 32768
                && !s.contains('\0')
                && language
                    .as_deref()
                    .is_none_or(crate::winrt::valid_ocr_language)
        }
        Request::Restore(s) => !s.is_empty() && s.len() <= 1024 && !s.contains('\0'),
    }
}
pub fn serve() -> io::Result<()> {
    crate::worker_ipc::serve(REQUEST_LIMIT, RESPONSE_LIMIT, |r: Request| {
        if !valid(&r) {
            return Err(crate::worker_ipc::invalid());
        }
        let result = match r {
            Request::Media => crate::winrt::media().map(Response::Media),
            Request::MediaControl(action, app) => {
                crate::winrt::media_control(&action, app.as_deref()).map(Response::Control)
            }
            Request::OcrLanguages => crate::winrt::ocr_languages().map(Response::OcrLanguages),
            Request::Ocr(path, language) => {
                crate::winrt::ocr(std::path::Path::new(&path), language.as_deref()).and_then(
                    |text| {
                        if text.len() > 256 * 1024 {
                            Err("OCR output exceeds limit".into())
                        } else {
                            Ok(Response::Text(text))
                        }
                    },
                )
            }
            Request::History => crate::system_clipboard::list().map(Response::History),
            Request::Restore(id) => {
                crate::system_clipboard::restore(&id).map(|_| Response::Restored)
            }
            Request::AudioStatus => Ok(Response::AudioStatus(
                crate::audio::microphone(None, None).ok(),
                crate::audio::speaker(None, None, None, None).ok(),
            )),
            Request::MicrophoneSet(muted, token) => {
                crate::audio::microphone(Some(muted), Some(&token)).map(Response::Mic)
            }
            Request::Speaker(volume, muted, delta, token) => {
                crate::audio::speaker(volume, muted, delta, Some(&token)).map(Response::Speaker)
            }
        };
        Ok(result)
    })
}
#[derive(Default)]
pub struct Worker {
    #[cfg(windows)]
    client: crate::worker_ipc::Client<Request, Reply>,
}
impl Worker {
    pub(crate) fn reset(&mut self) {
        #[cfg(windows)]
        self.client.reset();
    }
    fn ask(&mut self, request: Request, seconds: u64) -> Result<Response, String> {
        self.ask_cancellable(request, Duration::from_secs(seconds), || false)
            .map_err(String::from)
    }
    fn ask_cancellable(
        &mut self,
        request: Request,
        timeout: Duration,
        cancel: impl Fn() -> bool,
    ) -> Result<Response, RequestError> {
        if !valid(&request) {
            return Err(RequestError::Invalid);
        }
        if timeout.is_zero() {
            return Err(RequestError::BudgetExhausted);
        }
        if cancel() {
            return Err(RequestError::Cancelled);
        }
        #[cfg(windows)]
        {
            use crate::worker_ipc::TransportError;
            self.client
                .request_cancellable(
                    "--opensill-winrt-worker",
                    request,
                    REQUEST_LIMIT,
                    RESPONSE_LIMIT,
                    timeout,
                    cancel,
                )
                .map_err(|error| match error {
                    TransportError::Timeout => RequestError::Timeout,
                    TransportError::Unavailable => RequestError::Unavailable,
                    TransportError::Cancelled => RequestError::Cancelled,
                })?
                .map_err(RequestError::Native)
        }
        #[cfg(not(windows))]
        {
            Err(RequestError::Unsupported)
        }
    }
    fn ask_preflight(
        &mut self,
        request: Request,
        seconds: u64,
        revoked: impl Fn() -> bool,
    ) -> Result<Response, RequestError> {
        if !valid(&request) {
            return Err(RequestError::Invalid);
        }
        if revoked() {
            return Err(RequestError::RevokedBeforeDispatch);
        }
        #[cfg(windows)]
        {
            use crate::worker_ipc::TransportError;
            self.client
                .request_preflight(
                    "--opensill-winrt-worker",
                    request,
                    REQUEST_LIMIT,
                    RESPONSE_LIMIT,
                    Duration::from_secs(seconds),
                    revoked,
                )
                .map_err(|error| match error {
                    TransportError::Timeout => RequestError::Timeout,
                    TransportError::Unavailable => RequestError::Unavailable,
                    TransportError::Cancelled => RequestError::RevokedBeforeDispatch,
                })?
                .map_err(RequestError::Native)
        }
        #[cfg(not(windows))]
        {
            let _ = seconds;
            Err(RequestError::Unsupported)
        }
    }
    pub fn audio_status(
        &mut self,
    ) -> Result<
        (
            Option<crate::audio::Microphone>,
            Option<crate::audio::Speaker>,
        ),
        String,
    > {
        match self.ask(Request::AudioStatus, 3)? {
            Response::AudioStatus(mic, speaker) => Ok((mic, speaker)),
            _ => Err("Invalid audio response".into()),
        }
    }
    pub fn set_mic(
        &mut self,
        muted: bool,
        expected: String,
        revoked: impl Fn() -> bool,
    ) -> Result<crate::audio::Microphone, String> {
        match self.ask_preflight(Request::MicrophoneSet(muted, expected), 3, revoked)? {
            Response::Mic(v) => Ok(v),
            _ => Err("Invalid audio response".into()),
        }
    }
    pub fn change_speaker(
        &mut self,
        volume: Option<u8>,
        muted: Option<bool>,
        delta: Option<i8>,
        expected: String,
        revoked: impl Fn() -> bool,
    ) -> Result<crate::audio::Speaker, String> {
        match self.ask_preflight(Request::Speaker(volume, muted, delta, expected), 3, revoked)? {
            Response::Speaker(v) => Ok(v),
            _ => Err("Invalid audio response".into()),
        }
    }
    pub fn media(&mut self) -> Result<Option<MediaInfo>, String> {
        match self.ask(Request::Media, 2)? {
            Response::Media(v) => Ok(v),
            _ => Err("Invalid media response".into()),
        }
    }
    pub fn control(
        &mut self,
        action: &str,
        expected_app: Option<&str>,
        revoked: impl Fn() -> bool,
    ) -> Result<Option<bool>, String> {
        match self.ask_preflight(
            Request::MediaControl(action.into(), expected_app.map(str::to_owned)),
            3,
            revoked,
        )? {
            Response::Control(v) => Ok(v),
            _ => Err("Invalid media response".into()),
        }
    }
    pub fn ocr_languages(&mut self) -> Result<Vec<OcrLanguage>, String> {
        match self.ask(Request::OcrLanguages, 5)? {
            Response::OcrLanguages(v) => Ok(v),
            _ => Err("Invalid OCR languages response".into()),
        }
    }
    pub fn ocr(
        &mut self,
        path: &std::path::Path,
        language: Option<&str>,
        timeout: Duration,
        cancel: impl Fn() -> bool,
    ) -> Result<String, String> {
        match self.ask_cancellable(
            Request::Ocr(
                path.to_str().ok_or("Unsupported path encoding")?.into(),
                language.map(str::to_owned),
            ),
            timeout,
            cancel,
        )? {
            Response::Text(v) => Ok(v),
            _ => Err("Invalid OCR response".into()),
        }
    }
    pub fn history(&mut self) -> Result<Vec<Item>, String> {
        match self.ask(Request::History, 5)? {
            Response::History(v) => Ok(v),
            _ => Err("Invalid history response".into()),
        }
    }
    pub fn restore_checked(&mut self, id: &str, cancel: impl Fn() -> bool) -> Result<(), String> {
        match self
            .ask_cancellable(Request::Restore(id.into()), Duration::from_secs(5), cancel)
            .map_err(restore_error)?
        {
            Response::Restored => Ok(()),
            _ => Err("Invalid history response".into()),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_error_text_cannot_masquerade_as_transport_cancellation() {
        let native = RequestError::Native("Windows operation cancelled".into());
        assert_eq!(restore_error(native), "Windows operation cancelled");
        assert!(restore_error(RequestError::Cancelled).contains("clipboard may have changed"));
        assert!(restore_error(RequestError::Timeout).contains("timed out"));
    }

    #[test]
    fn revoked_audio_and_playback_operations_never_start_the_worker() {
        let mut worker = Worker::default();
        let token = "a".repeat(64);
        assert!(worker
            .set_mic(true, token.clone(), || true)
            .unwrap_err()
            .contains("cancelled before dispatch"));
        assert!(worker
            .change_speaker(None, None, Some(5), token, || true)
            .unwrap_err()
            .contains("cancelled before dispatch"));
        assert!(worker
            .control("pause", Some("player.exe"), || true)
            .unwrap_err()
            .contains("cancelled before dispatch"));
        assert!(worker
            .control("invalid", None, || false)
            .unwrap_err()
            .contains("Invalid native request"));
    }
    #[test]
    fn expired_or_cancelled_ocr_does_not_start_native_worker() {
        let mut worker = Worker::default();
        let path = std::path::Path::new("image.png");
        assert!(worker
            .ocr(path, None, Duration::ZERO, || false)
            .unwrap_err()
            .contains("budget"));
        assert!(worker
            .ocr(path, None, Duration::from_secs(30), || true)
            .unwrap_err()
            .contains("cancelled"));
    }
    #[test]
    fn ocr_worker_validates_language_and_path_before_dispatch() {
        assert!(valid(&Request::OcrLanguages));
        assert!(valid(&Request::Ocr(
            "image.png".into(),
            Some("ru-RU".into())
        )));
        assert!(valid(&Request::Ocr("image.png".into(), None)));
        assert!(!valid(&Request::Ocr(
            "image.png".into(),
            Some("../ru".into())
        )));
        assert!(!valid(&Request::Ocr(String::new(), Some("ru".into()))));
    }
    #[test]
    fn rejects_invalid_commands() {
        assert!(!valid(&Request::Restore("".into())));
        assert!(!valid(&Request::MediaControl("unknown".into(), None)));
        assert!(valid(&Request::MediaControl("next".into(), None)));
        assert!(valid(&Request::MediaControl(
            "play".into(),
            Some("player.exe".into())
        )));
        assert!(!valid(&Request::MediaControl("pause".into(), None)));
        assert!(!valid(&Request::MediaControl(
            "play_pause".into(),
            Some("player.exe".into())
        )));
        assert!(valid(&Request::History));
        let token = "a".repeat(64);
        assert!(!valid(&Request::Speaker(
            Some(101),
            None,
            None,
            token.clone()
        )));
        assert!(!valid(&Request::Speaker(None, None, None, token.clone())));
        assert!(valid(&Request::Speaker(
            None,
            Some(true),
            None,
            token.clone()
        )));
        assert!(valid(&Request::Speaker(
            None,
            Some(false),
            None,
            token.clone()
        )));
        assert!(valid(&Request::Speaker(None, None, Some(5), token.clone())));
        assert!(!valid(&Request::Speaker(
            None,
            Some(true),
            Some(5),
            token.clone()
        )));
        assert!(!valid(&Request::Speaker(
            Some(40),
            Some(true),
            None,
            token.clone()
        )));
        assert!(!valid(&Request::Speaker(
            Some(40),
            None,
            None,
            String::new()
        )));
        assert!(valid(&Request::MicrophoneSet(true, token)));
        assert!(!valid(&Request::MicrophoneSet(false, String::new())));
    }
}
