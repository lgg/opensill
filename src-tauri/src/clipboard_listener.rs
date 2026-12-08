//! Native notifications with a bounded channel; polling fallback remains if registration fails.
use std::sync::mpsc::{self, Receiver};
pub fn start() -> Receiver<()> {
    let (tx, rx) = mpsc::sync_channel(1);
    #[cfg(windows)]
    std::thread::spawn(move || {
        use windows_sys::Win32::{
            System::DataExchange::{AddClipboardFormatListener, RemoveClipboardFormatListener},
            UI::WindowsAndMessaging::*,
        };
        let class: Vec<u16> = "STATIC".encode_utf16().chain(Some(0)).collect();
        unsafe {
            let window = CreateWindowExW(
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
            if window.is_null() {
                return;
            }
            if AddClipboardFormatListener(window) == 0 {
                DestroyWindow(window);
                return;
            }
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                if msg.message == WM_CLIPBOARDUPDATE {
                    if matches!(tx.try_send(()), Err(mpsc::TrySendError::Disconnected(_))) {
                        break;
                    }
                } else {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            RemoveClipboardFormatListener(window);
            DestroyWindow(window);
        }
    });
    #[cfg(not(windows))]
    drop(tx);
    rx
}
