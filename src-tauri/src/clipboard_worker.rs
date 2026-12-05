//! Persistent native clipboard worker: terminate on delayed rendering rather than
//! abandoning a thread that might hold the Windows clipboard lock.
use crate::{
    clipboard::{CaptureBaseline, CaptureMode, CaptureStatus, NativeCaptureError, Snapshot},
    clipboard_formats::{Bundle, MAX_IMAGE_INPUT},
    worker_ipc,
};
use serde::{Deserialize, Serialize};
use std::io;
const MAX_REQUEST: usize = 32 * 1024;
const MAX_RESPONSE: usize = MAX_IMAGE_INPUT + 1024 * 1024;
#[derive(Serialize, Deserialize)]
struct Request {
    baseline: CaptureBaseline,
    mode: CaptureMode,
    excluded: Vec<String>,
}
type Response = Result<(Snapshot, Bundle), NativeCaptureError>;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    Busy,
    Timeout,
    Unavailable,
    Cancelled,
}
impl From<NativeCaptureError> for ReadError {
    fn from(error: NativeCaptureError) -> Self {
        match error {
            NativeCaptureError::Busy => Self::Busy,
            NativeCaptureError::Unavailable => Self::Unavailable,
        }
    }
}
impl ReadError {
    pub fn capture_status(self) -> CaptureStatus {
        match self {
            Self::Busy => CaptureStatus::Busy,
            Self::Cancelled => CaptureStatus::Cancelled,
            Self::Timeout => CaptureStatus::Timeout,
            Self::Unavailable => CaptureStatus::Unavailable,
        }
    }
    pub fn status(self) -> &'static str {
        self.capture_status().label()
    }
}
fn valid_request(r: &Request) -> bool {
    r.baseline.valid() && opensill_core::settings::valid_capture_exclusions(&r.excluded)
}
pub fn serve() -> io::Result<()> {
    worker_ipc::serve(MAX_REQUEST, MAX_RESPONSE, |r: Request| {
        if !valid_request(&r) {
            return Err(worker_ipc::invalid());
        }
        Ok(crate::clipboard::read_bundle(
            r.baseline,
            r.mode,
            &r.excluded,
        ))
    })
}
#[derive(Default)]
pub struct Reader {
    #[cfg(windows)]
    client: worker_ipc::Client<Request, Response>,
}
impl Reader {
    pub(crate) fn reset(&mut self) {
        #[cfg(windows)]
        self.client.reset();
    }
    pub fn read(
        &mut self,
        baseline: CaptureBaseline,
        mode: CaptureMode,
        excluded: &[String],
        cancel: impl Fn() -> bool,
    ) -> Result<(Snapshot, Bundle), ReadError> {
        if cancel() {
            return Err(ReadError::Cancelled);
        }
        #[cfg(windows)]
        {
            let request = Request {
                baseline,
                mode,
                excluded: excluded.to_vec(),
            };
            if !valid_request(&request) {
                return Err(ReadError::Unavailable);
            }
            self.client
                .request_cancellable(
                    "--opensill-clipboard-worker",
                    request,
                    MAX_REQUEST,
                    MAX_RESPONSE,
                    mode.timeout(),
                    cancel,
                )
                .map_err(|e| match e {
                    worker_ipc::TransportError::Timeout => ReadError::Timeout,
                    worker_ipc::TransportError::Cancelled => ReadError::Cancelled,
                    _ => ReadError::Unavailable,
                })?
                .map_err(ReadError::from)
        }
        #[cfg(not(windows))]
        {
            crate::clipboard::read_bundle(baseline, mode, excluded).map_err(ReadError::from)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_read_failures_are_distinct_from_clipboard_contention() {
        for (error, expected) in [
            (NativeCaptureError::Busy, ReadError::Busy),
            (NativeCaptureError::Unavailable, ReadError::Unavailable),
        ] {
            let frame = bincode::serialize(&error).unwrap();
            let decoded: NativeCaptureError = bincode::deserialize(&frame).unwrap();
            assert_eq!(ReadError::from(decoded), expected);
        }
    }
    #[test]
    fn typed_modes_roundtrip_and_validate_exclusions() {
        let baseline = CaptureBaseline::test_baseline(42);
        for mode in [
            CaptureMode::Preview,
            CaptureMode::History,
            CaptureMode::Image,
        ] {
            let request = Request {
                baseline,
                mode,
                excluded: vec!["keepass.exe".into()],
            };
            assert!(valid_request(&request));
            let bytes = bincode::serialize(&request).unwrap();
            let decoded: Request = bincode::deserialize(&bytes).unwrap();
            assert_eq!(decoded.mode, mode);
            assert!(valid_request(&decoded));
        }
        assert!(!valid_request(&Request {
            baseline,
            mode: CaptureMode::Preview,
            excluded: vec!["bad\0name".into()],
        }));
        assert!(!valid_request(&Request {
            baseline: CaptureBaseline::test_baseline(0),
            mode: CaptureMode::Image,
            excluded: vec![],
        }));
        assert_eq!(
            CaptureMode::Preview.timeout(),
            std::time::Duration::from_secs(2)
        );
        assert_eq!(
            CaptureMode::History.timeout(),
            std::time::Duration::from_secs(2)
        );
        assert_eq!(
            CaptureMode::Image.timeout(),
            std::time::Duration::from_secs(5)
        );
    }
}
