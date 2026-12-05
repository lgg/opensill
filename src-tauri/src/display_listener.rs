//! Hidden top-level window receives Windows topology/power broadcasts, unlike HWND_MESSAGE.
//! Coalesce events without losing a topology invalidation behind a layout wakeup.
use std::{
    sync::{
        atomic::{AtomicU8, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
        Arc,
    },
    time::Duration,
};
const LAYOUT: u8 = 1;
const TOPOLOGY: u8 = 2;
struct Signal {
    wake: SyncSender<()>,
    flags: Arc<AtomicU8>,
}
pub struct Events {
    wake: Receiver<()>,
    flags: Arc<AtomicU8>,
}
impl Signal {
    fn notify(&self, flags: u8) {
        self.flags.fetch_or(flags, Ordering::Release);
        let _ = self.wake.try_send(());
    }
}
impl Events {
    pub fn recv_timeout(&self, wait: Duration) -> Result<bool, RecvTimeoutError> {
        self.wake.recv_timeout(wait)?;
        Ok(self.flags.swap(0, Ordering::AcqRel) & TOPOLOGY != 0)
    }
}
fn channel() -> (Signal, Events) {
    let (tx, rx) = mpsc::sync_channel(1);
    let flags = Arc::new(AtomicU8::new(0));
    (
        Signal {
            wake: tx,
            flags: flags.clone(),
        },
        Events { wake: rx, flags },
    )
}
pub fn start() -> Events {
    let (signal, events) = channel();
    #[cfg(windows)]
    std::thread::spawn(move || {
        use windows_sys::Win32::{
            Foundation::{HWND, LPARAM, LRESULT, WPARAM},
            UI::{
                Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
                WindowsAndMessaging::*,
            },
        };
        const ID: usize = 0x4f54;
        unsafe extern "system" fn notify(
            hwnd: HWND,
            msg: u32,
            w: WPARAM,
            l: LPARAM,
            _id: usize,
            data: usize,
        ) -> LRESULT {
            let flags = match msg {
                WM_DISPLAYCHANGE | WM_DEVICECHANGE | WM_POWERBROADCAST => TOPOLOGY | LAYOUT,
                WM_SETTINGCHANGE | WM_DPICHANGED => LAYOUT,
                _ => 0,
            };
            if flags != 0 {
                let signal = unsafe { &*(data as *const Signal) };
                signal.notify(flags);
            }
            unsafe { DefSubclassProc(hwnd, msg, w, l) }
        }
        let class: Vec<u16> = "STATIC".encode_utf16().chain(Some(0)).collect();
        unsafe {
            let window = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            if window.is_null() {
                return;
            }
            // Signal lives on this thread until the subclass is removed.
            if SetWindowSubclass(window, Some(notify), ID, &signal as *const _ as usize) == 0 {
                DestroyWindow(window);
                return;
            }
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            RemoveWindowSubclass(window, Some(notify), ID);
            DestroyWindow(window);
        }
    });
    #[cfg(not(windows))]
    drop(signal);
    events
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn topology_invalidation_survives_a_full_layout_notification_channel() {
        let (signal, events) = channel();
        signal.notify(LAYOUT);
        signal.notify(TOPOLOGY | LAYOUT);
        signal.notify(LAYOUT);
        assert!(events.recv_timeout(Duration::ZERO).unwrap());
        assert_eq!(
            events.recv_timeout(Duration::ZERO),
            Err(RecvTimeoutError::Timeout)
        );
        signal.notify(LAYOUT);
        assert!(!events.recv_timeout(Duration::ZERO).unwrap());
        signal.notify(TOPOLOGY);
        assert!(events.recv_timeout(Duration::ZERO).unwrap());
    }
}
