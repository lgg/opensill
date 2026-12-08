//! Optional native shell reservation. All operations run on the window UI thread.
//! Docked profiles reserve desktop space; explicitly selected overlay profiles do not.
use opensill_core::{settings::Edge, Rect};
#[cfg(windows)]
mod native {
    use super::*;
    use std::{
        cell::RefCell,
        collections::HashMap,
        sync::atomic::{AtomicU32, Ordering},
    };
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        UI::{
            Shell::*,
            WindowsAndMessaging::{
                RegisterWindowMessageW, WM_ACTIVATE, WM_DISPLAYCHANGE, WM_NCDESTROY,
                WM_POWERBROADCAST, WM_SETTINGCHANGE, WM_WINDOWPOSCHANGED,
            },
        },
    };
    const SUBCLASS_ID: usize = 0x4f53;
    static CALLBACK: AtomicU32 = AtomicU32::new(0);
    static RESTART: AtomicU32 = AtomicU32::new(0);
    #[derive(Clone, Copy)]
    struct Entry {
        registered: bool,
        edge: Edge,
        full: Rect,
        thickness: u32,
        actual: Option<Rect>,
        dirty: bool,
    }
    impl Entry {
        fn merge_notification(&mut self, current: &Self) -> bool {
            if !current.registered {
                return false;
            }
            self.dirty |= current.dirty;
            true
        }
    }
    thread_local! {static BARS:RefCell<HashMap<isize,Entry>>=RefCell::new(HashMap::new());}
    fn message(name: &str) -> u32 {
        let w: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        unsafe { RegisterWindowMessageW(w.as_ptr()) }
    }
    fn data(hwnd: HWND) -> APPBARDATA {
        APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            uCallbackMessage: CALLBACK.load(Ordering::Acquire),
            uEdge: 0,
            rc: RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            lParam: 0,
        }
    }
    unsafe extern "system" fn callback(
        hwnd: HWND,
        msg: u32,
        w: WPARAM,
        l: LPARAM,
        _id: usize,
        _refdata: usize,
    ) -> LRESULT {
        let custom = CALLBACK.load(Ordering::Acquire);
        let restart = RESTART.load(Ordering::Acquire);
        if msg == WM_NCDESTROY {
            remove(hwnd as isize);
        } else if (custom != 0 && msg == custom)
            || (restart != 0 && msg == restart)
            || matches!(msg, WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_POWERBROADCAST)
        {
            // Never call the shell recursively from a notification. The next reconciliation handles it.
            BARS.with(|bars| {
                if let Ok(mut bars) = bars.try_borrow_mut() {
                    if let Some(entry) = bars.get_mut(&(hwnd as isize)) {
                        entry.dirty = true;
                        if msg == restart {
                            entry.registered = false;
                        }
                    }
                }
            });
        }
        let result = unsafe { DefSubclassProc(hwnd, msg, w, l) };
        if matches!(msg, WM_WINDOWPOSCHANGED | WM_ACTIVATE) {
            let registered = BARS.with(|bars| {
                bars.try_borrow()
                    .ok()
                    .and_then(|b| b.get(&(hwnd as isize)).map(|e| e.registered))
                    .unwrap_or(false)
            });
            if registered {
                let mut notification = data(hwnd);
                let message = if msg == WM_WINDOWPOSCHANGED {
                    ABM_WINDOWPOSCHANGED
                } else {
                    // WM_ACTIVATE's low word is WA_INACTIVE (0), WA_ACTIVE (1)
                    // or WA_CLICKACTIVE (2). ABM_ACTIVATE requires a BOOL in lParam.
                    notification.lParam = activation_lparam(w);
                    ABM_ACTIVATE
                };
                unsafe {
                    SHAppBarMessage(message, &mut notification);
                }
            }
        }
        result
    }
    fn activation_lparam(w: WPARAM) -> LPARAM {
        if w & 0xffff != 0 {
            1
        } else {
            0
        }
    }
    #[cfg(test)]
    mod activation_tests {
        use super::*;
        #[test]
        fn reentrant_shell_notification_survives_geometry_publication() {
            let mut next = Entry {
                registered: true,
                edge: Edge::Bottom,
                full: Rect {
                    x: 0,
                    y: 0,
                    width: 1920,
                    height: 1080,
                },
                thickness: 92,
                actual: None,
                dirty: false,
            };
            let mut notified = next;
            notified.dirty = true;
            assert!(next.merge_notification(&notified));
            assert!(next.dirty);
            notified.registered = false;
            assert!(!next.merge_notification(&notified));
        }
        #[test]
        fn activation_uses_low_word_not_minimized_flag() {
            assert_eq!(activation_lparam(0), 0);
            assert_eq!(activation_lparam(0x10000), 0);
            assert_eq!(activation_lparam(1), 1);
            assert_eq!(activation_lparam(0x10002), 1);
        }
    }
    pub fn remove(handle: isize) -> bool {
        let hwnd = handle as HWND;
        let old = BARS.with(|bars| {
            bars.try_borrow_mut()
                .ok()
                .and_then(|mut map| map.remove(&handle))
        });
        if let Some(old) = old {
            unsafe {
                if old.registered {
                    SHAppBarMessage(ABM_REMOVE, &mut data(hwnd));
                }
                RemoveWindowSubclass(hwnd, Some(callback), SUBCLASS_ID);
            }
            true
        } else {
            false
        }
    }
    pub fn reserve(handle: isize, full: Rect, edge: Edge, thickness: u32) -> Result<Rect, String> {
        let hwnd = handle as HWND;
        if hwnd.is_null() || full.width == 0 || full.height == 0 || thickness == 0 {
            return Err("Invalid AppBar geometry".into());
        }
        if CALLBACK.load(Ordering::Acquire) == 0 {
            CALLBACK.store(message("OpenSill.AppBar.Notify"), Ordering::Release);
        }
        if RESTART.load(Ordering::Acquire) == 0 {
            RESTART.store(message("TaskbarCreated"), Ordering::Release);
        }
        if CALLBACK.load(Ordering::Acquire) == 0 {
            return Err("Cannot register AppBar message".into());
        }
        let previous = BARS.with(|bars| bars.borrow().get(&handle).copied());
        if let Some(old) = previous {
            if old.registered
                && !old.dirty
                && old.edge == edge
                && old.full == full
                && old.thickness == thickness
            {
                if let Some(r) = old.actual {
                    return Ok(r);
                }
            }
        } else if unsafe { SetWindowSubclass(hwnd, Some(callback), SUBCLASS_ID, 0) } == 0 {
            return Err("Cannot attach AppBar callback".into());
        }
        let mut entry = Entry {
            registered: previous.is_some_and(|p| p.registered),
            edge,
            full,
            thickness,
            actual: None,
            dirty: false,
        };
        BARS.with(|bars| bars.borrow_mut().insert(handle, entry));
        let mut abd = data(hwnd);
        if !entry.registered {
            // Mark the pending registration before the shell call so a
            // reentrant restart or destruction can invalidate it. Never
            // recreate an entry that a callback has removed.
            entry.registered = true;
            BARS.with(|bars| bars.borrow_mut().insert(handle, entry));
            if unsafe { SHAppBarMessage(ABM_NEW, &mut abd) } == 0 {
                remove(handle);
                return Err("Shell refused AppBar registration".into());
            }
            let valid = BARS.with(|bars| bars.borrow().get(&handle).is_some_and(|e| e.registered));
            if !valid {
                unsafe {
                    SHAppBarMessage(ABM_REMOVE, &mut data(hwnd));
                }
                remove(handle);
                return Err("AppBar registration invalidated by shell notification".into());
            }
        }
        // Do not derive the proposal from the work area: it already excludes our existing reservation.
        abd.uEdge = match edge {
            Edge::Left => ABE_LEFT,
            Edge::Top => ABE_TOP,
            Edge::Right => ABE_RIGHT,
            Edge::Bottom => ABE_BOTTOM,
        };
        let Some(right) = i32::try_from(i64::from(full.x) + i64::from(full.width)).ok() else {
            remove(handle);
            return Err("Display bounds overflow".into());
        };
        let Some(bottom) = i32::try_from(i64::from(full.y) + i64::from(full.height)).ok() else {
            remove(handle);
            return Err("Display bounds overflow".into());
        };
        abd.rc = RECT {
            left: full.x,
            top: full.y,
            right,
            bottom,
        };
        if unsafe { SHAppBarMessage(ABM_QUERYPOS, &mut abd) } == 0 {
            remove(handle);
            return Err("Shell refused AppBar query".into());
        }
        let n = i32::try_from(thickness).unwrap_or(i32::MAX);
        match edge {
            Edge::Left => abd.rc.right = abd.rc.left.saturating_add(n).min(right),
            Edge::Right => abd.rc.left = abd.rc.right.saturating_sub(n).max(full.x),
            Edge::Top => abd.rc.bottom = abd.rc.top.saturating_add(n).min(bottom),
            Edge::Bottom => abd.rc.top = abd.rc.bottom.saturating_sub(n).max(full.y),
        }
        let rect = |r: RECT| -> Option<Rect> {
            let width = u32::try_from(i64::from(r.right) - i64::from(r.left)).ok()?;
            let height = u32::try_from(i64::from(r.bottom) - i64::from(r.top)).ok()?;
            (width > 0 && height > 0).then_some(Rect {
                x: r.left,
                y: r.top,
                width,
                height,
            })
        };
        let Some(proposed) = rect(abd.rc) else {
            remove(handle);
            return Err("No AppBar space available".into());
        };
        if !previous.is_some_and(|p| p.registered && p.actual == Some(proposed) && p.edge == edge) {
            if unsafe { SHAppBarMessage(ABM_SETPOS, &mut abd) } == 0 {
                remove(handle);
                return Err("Shell refused AppBar position".into());
            }
        }
        let Some(actual) = rect(abd.rc) else {
            remove(handle);
            return Err("Invalid shell AppBar position".into());
        };
        if actual.x < full.x
            || actual.y < full.y
            || i64::from(actual.x) + i64::from(actual.width) > i64::from(right)
            || i64::from(actual.y) + i64::from(actual.height) > i64::from(bottom)
        {
            remove(handle);
            return Err("Shell returned a position outside the display".into());
        }
        entry.actual = Some(actual);
        let saved = BARS.with(|bars| {
            let mut bars = bars.borrow_mut();
            // The shell can deliver TaskbarCreated or destroy the window
            // reentrantly while we are asking for a position.
            let Some(current) = bars.get(&handle) else {
                return false;
            };
            // ABN_POSCHANGED or a topology notification may arrive during
            // ABM_QUERYPOS/SETPOS. Preserve that invalidation for the next
            // pass rather than replacing it with the original clean entry.
            if !entry.merge_notification(current) {
                return false;
            }
            bars.insert(handle, entry);
            true
        });
        if !saved {
            remove(handle);
            return Err("AppBar registration changed during positioning".into());
        }
        Ok(actual)
    }
    pub fn remove_all() {
        let handles = BARS.with(|bars| bars.borrow().keys().copied().collect::<Vec<_>>());
        for hwnd in handles {
            remove(hwnd);
        }
    }
}
#[cfg(windows)]
pub use native::{remove, remove_all, reserve};
#[cfg(not(windows))]
pub fn reserve(_: isize, _: Rect, _: Edge, _: u32) -> Result<Rect, String> {
    Err("Shell reservation is Windows-only".into())
}
#[cfg(not(windows))]
pub fn remove(_: isize) -> bool {
    false
}
#[cfg(not(windows))]
pub fn remove_all() {}
