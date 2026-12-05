//! Native clock and notification adapter; timer state lives in opensill-core.
use opensill_core::timer::{CallState, CountdownState};
pub use opensill_core::timer::{CallStatus, CountdownStatus};
use std::{sync::Mutex, time::Duration};

/// Windows uptime includes suspend/hibernate and is independent of wall-clock
/// adjustments. https://learn.microsoft.com/windows/win32/sysinfo/windows-time
#[cfg(windows)]
fn now_ms() -> u64 {
    unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() }
}
#[cfg(not(windows))]
fn now_ms() -> u64 {
    use std::{sync::OnceLock, time::Instant};
    static START: OnceLock<Instant> = OnceLock::new();
    START
        .get_or_init(Instant::now)
        .elapsed()
        .as_millis()
        .min(u128::from(u64::MAX)) as u64
}
#[derive(Default)]
pub struct CallTimer(Mutex<CallState>);
impl CallTimer {
    pub fn status(&self) -> CallStatus {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .status(now_ms())
    }
    pub fn set(&self, running: bool, expected: &str) -> Result<CallStatus, String> {
        self.0
            .lock()
            .map_err(|_| "Call timer unavailable")?
            .set(running, expected, now_ms())
    }
}
#[derive(Default)]
pub struct Countdown(Mutex<CountdownState>);
impl Countdown {
    pub fn start(&self, minutes: u32, expected: &str) -> Result<CountdownStatus, String> {
        self.0
            .lock()
            .map_err(|_| "Countdown unavailable")?
            .start(minutes, expected, now_ms())
    }
    pub fn stop(&self, expected: &str) -> Result<CountdownStatus, String> {
        self.0
            .lock()
            .map_err(|_| "Countdown unavailable")?
            .stop(expected, now_ms())
    }
    pub fn set_paused(&self, paused: bool, expected: &str) -> Result<CountdownStatus, String> {
        self.0
            .lock()
            .map_err(|_| "Countdown unavailable")?
            .set_paused(paused, expected, now_ms())
    }
    pub fn status(&self) -> CountdownStatus {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .status(now_ms())
    }
    fn expire(&self) -> Option<u64> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .expire(now_ms())
    }
    fn current_expiration(&self, generation: u64) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .current_expiration(generation)
    }
    pub fn worker(app: tauri::AppHandle) {
        use tauri::Manager;
        use tauri_plugin_dialog::DialogExt;
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_millis(500));
            if crate::ensure_running(&app).is_err() {
                break;
            }
            if let Some(generation) = app.state::<Countdown>().expire() {
                // A restart/stop between expiry and queued delivery invalidates
                // the old alert. Already displayed native alerts remain dismissible.
                let handle = app.clone();
                let _ = app.run_on_main_thread(move || {
                    if handle.state::<Countdown>().current_expiration(generation)
                        && !handle
                            .state::<crate::Lifecycle>()
                            .quitting
                            .load(std::sync::atomic::Ordering::Acquire)
                    {
                        handle
                            .dialog()
                            .message("Time is up!")
                            .title("OpenSill — reminder")
                            .show(|_| {});
                    }
                });
            }
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_adapter_preserves_token_and_rejects_stale_requests() {
        let t = Countdown::default();
        let a = t.start(1, "0").unwrap();
        assert!(t.stop("0").is_err());
        assert_eq!(t.status().token, a.token);
        let b = t.set_paused(true, &a.token).unwrap();
        assert!(b.paused);
        assert!(t.set_paused(false, &a.token).is_err());
        assert!(t.stop(&b.token).unwrap().remaining.is_none());
        let c = CallTimer::default();
        let started = c.set(true, "0").unwrap();
        assert!(c.set(false, "0").is_err());
        assert!(c.set(false, &started.token).unwrap().elapsed.is_none());
    }
}
