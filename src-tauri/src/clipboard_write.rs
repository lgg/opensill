//! Explicit writes are isolated from capture. The native writer owns a message-only
//! window on a dedicated message-loop thread, so another clipboard application can
//! replace its fully rendered content without waiting for our pipe reader.
use crate::clipboard_formats::{Bundle, MAX_PAYLOAD};
use std::sync::Mutex;
static WRITER: Mutex<Writer> = Mutex::new(Writer::new());
#[derive(serde::Serialize, serde::Deserialize)]
struct WriteRequest {
    bundle: Bundle,
    expected_version: Option<crate::clipboard::Version>,
}
struct Writer {
    #[cfg(windows)]
    client: Option<crate::worker_ipc::Client<WriteRequest, Result<bool, String>>>,
}
impl Writer {
    const fn new() -> Self {
        Self {
            #[cfg(windows)]
            client: None,
        }
    }
    fn write(
        &mut self,
        value: Bundle,
        expected_version: Option<crate::clipboard::Version>,
        cancel: impl Fn() -> bool,
    ) -> Result<bool, String> {
        value.validate()?;
        if cancel() {
            return Err("Clipboard write cancelled before dispatch".into());
        }
        if expected_version.as_ref().is_some_and(|v| v.sequence == 0) {
            return Ok(false);
        }
        #[cfg(windows)]
        {
            use crate::worker_ipc::{Client, TransportError};
            let client = self.client.get_or_insert_with(Client::default);
            client.request_preflight("--opensill-clipboard-writer",WriteRequest{bundle:value,expected_version},MAX_PAYLOAD+4096,4096,std::time::Duration::from_secs(3),cancel)
                .map_err(|e|match e{
                    TransportError::Timeout=>"Clipboard write timed out; contents may have changed. Check before retrying.",
                    TransportError::Unavailable=>"Clipboard writer unavailable; retry.",
                    TransportError::Cancelled=>"Clipboard write cancelled before dispatch.",
                }.to_string())?
        }
        #[cfg(not(windows))]
        {
            let _ = value;
            Err("Windows adapter only".into())
        }
    }
}
pub fn text_checked(text: String, cancel: impl Fn() -> bool) -> Result<(), String> {
    if text.len() > opensill_core::MAX_COPY_TEXT || text.contains('\0') {
        return Err("Invalid or oversized clipboard text".into());
    }
    bundle_checked(Bundle::text(&text), cancel)
}
pub fn bundle_checked(value: Bundle, cancel: impl Fn() -> bool) -> Result<(), String> {
    if cancel() {
        return Err("Clipboard write cancelled before dispatch".into());
    }
    let mut writer = WRITER
        .try_lock()
        .map_err(|_| "Another clipboard write is running; retry")?;
    if writer.write(value, None, cancel)? {
        Ok(())
    } else {
        Err("Clipboard write refused".into())
    }
}
/// Refuse automatic replacement when the native clipboard version changed.
/// Revocation is checked before dispatch. After dispatch, do not terminate a
/// multi-format write solely because the initiating window became hidden.
pub fn text_if_unchanged_checked(
    text: &str,
    expected: Option<crate::clipboard::Version>,
    cancel: impl Fn() -> bool,
) -> Result<bool, String> {
    if text.len() > opensill_core::MAX_COPY_TEXT || text.contains('\0') {
        return Err("Invalid or oversized clipboard text".into());
    }
    if cancel() {
        return Err("Clipboard write cancelled before dispatch".into());
    }
    let Some(version) = expected.filter(|v| v.sequence != 0) else {
        return Ok(false);
    };
    if crate::clipboard::version().as_ref() != Some(&version) {
        return Ok(false);
    }
    let mut writer = WRITER
        .try_lock()
        .map_err(|_| "Another clipboard write is running; retry")?;
    writer.write(Bundle::text(text), Some(version), cancel)
}
pub fn native_history_checked(id: &str, cancel: impl Fn() -> bool) -> Result<(), String> {
    if id.is_empty() || id.len() > 1024 {
        return Err("Invalid Windows history item".into());
    }
    if cancel() {
        return Err("Windows history restore cancelled before dispatch".into());
    }
    let _guard = WRITER
        .try_lock()
        .map_err(|_| "Another clipboard write is running; retry")?;
    crate::winrt_worker::Worker::default().restore_checked(id, cancel)
}
#[cfg(windows)]
pub fn serve() -> std::io::Result<()> {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let (tx, rx) = std::sync::mpsc::sync_channel::<Option<isize>>(1);
    std::thread::spawn(move || {
        let class: Vec<u16> = "STATIC".encode_utf16().chain(Some(0)).collect();
        unsafe {
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                std::ptr::null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            if hwnd.is_null() {
                let _ = tx.send(None);
                return;
            }
            if tx.send(Some(hwnd as isize)).is_err() {
                DestroyWindow(hwnd);
                return;
            }
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            DestroyWindow(hwnd);
        }
    });
    let owner = rx
        .recv_timeout(std::time::Duration::from_secs(2))
        .ok()
        .flatten()
        .ok_or_else(crate::worker_ipc::invalid)?;
    crate::worker_ipc::serve(MAX_PAYLOAD + 4096, 4096, |request: WriteRequest| {
        Ok(crate::clipboard_formats::restore_checked(
            request.bundle,
            owner,
            request.expected_version,
        ))
    })
}
#[cfg(not(windows))]
pub fn serve() -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "Windows adapter only",
    ))
}
#[cfg(test)]
mod tests {
    #[test]
    fn rejects_nul_before_native_write() {
        assert!(super::text_checked("a\0b".into(), || false).is_err());
    }
}

#[cfg(test)]
mod conditional_tests {
    use super::*;
    #[test]
    fn unknown_sequence_refuses_without_invoking_native_writer() {
        assert_eq!(
            text_if_unchanged_checked("computed", None, || false).unwrap(),
            false
        );
        assert_eq!(
            text_if_unchanged_checked(
                "computed",
                Some(crate::clipboard::Version {
                    sequence: 0,
                    owner: "0".into()
                }),
                || false
            )
            .unwrap(),
            false
        );
        assert!(text_if_unchanged_checked("bad\0text", None, || false).is_err());
    }
}

#[cfg(test)]
mod cancellation_tests {
    use super::*;
    #[test]
    fn revoked_writes_never_acquire_native_writer() {
        let _held = WRITER.lock().unwrap();
        assert!(text_checked("value".into(), || true)
            .unwrap_err()
            .contains("cancelled before dispatch"));
        assert!(bundle_checked(Bundle::text("value"), || true)
            .unwrap_err()
            .contains("cancelled before dispatch"));
        assert!(native_history_checked("item", || true)
            .unwrap_err()
            .contains("cancelled before dispatch"));
        assert!(text_if_unchanged_checked("value", None, || true)
            .unwrap_err()
            .contains("cancelled before dispatch"));
    }
}
