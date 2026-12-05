//! Selection state is independent of the clipboard. Native UIA calls are supervised
//! in a separate process, with generation and exact window identity checks.
use crate::clipboard::Snapshot;
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Target {
    hwnd: isize,
    pid: u32,
}
fn target(hwnd: Option<isize>) -> Option<Target> {
    let hwnd = hwnd?;
    Some(Target {
        hwnd,
        pid: crate::foreground::window_pid(hwnd)?,
    })
}
#[derive(Clone)]
struct Captured {
    at: Instant,
    target: Target,
    epoch: u64,
    policy: u64,
    value: Snapshot,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SelectionStatus {
    #[default]
    Waiting,
    Paused,
    NoConsumer,
    NoTarget,
    Excluded,
    Ready,
    NoSelection,
    Timeout,
    Unavailable,
}

impl SelectionStatus {
    fn label(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Paused => "paused",
            Self::NoConsumer => "no selection-enabled panel",
            Self::NoTarget => "no external target",
            Self::Excluded => "excluded or unidentified application",
            Self::Ready => "ready",
            Self::NoSelection => "no readable selection",
            Self::Timeout => "selection provider timed out",
            Self::Unavailable => "selection worker unavailable",
        }
    }
}

#[derive(Default)]
struct SelectionSlot {
    value: Option<Captured>,
    status: SelectionStatus,
}

#[derive(Clone)]
pub struct SelectionState {
    slot: Arc<Mutex<SelectionSlot>>,
    enabled: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
}
impl Default for SelectionState {
    fn default() -> Self {
        Self {
            slot: Arc::new(Mutex::new(SelectionSlot::default())),
            enabled: Arc::new(AtomicBool::new(true)),
            generation: Arc::new(AtomicU64::new(0)),
        }
    }
}
impl SelectionState {
    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }
    pub fn status(&self) -> &'static str {
        let slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        if self.enabled() {
            slot.status.label()
        } else {
            SelectionStatus::Paused.label()
        }
    }

    fn invalidate_locked(&self, slot: &mut SelectionSlot) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        *slot = SelectionSlot::default();
    }
    pub fn invalidate(&self) {
        let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        self.invalidate_locked(&mut slot);
    }
    fn transition(&self, desired: impl FnOnce(bool) -> bool) -> bool {
        // Serialize tray toggles, explicit panel state changes and capture
        // publication. A resumed reader must never see a previous epoch's value.
        let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        let current = self.enabled();
        let enabled = desired(current);
        if current != enabled {
            self.invalidate_locked(&mut slot);
            self.enabled.store(enabled, Ordering::Release);
        }
        enabled
    }
    pub fn set_enabled(&self, enabled: bool) {
        self.transition(|_| enabled);
    }
    pub fn toggle(&self) -> bool {
        self.transition(|current| !current)
    }
    pub fn snapshot(&self, policy: u64) -> Option<Snapshot> {
        self.for_target(crate::foreground::target(), policy)
    }
    pub(crate) fn for_target(&self, hwnd: Option<isize>, policy: u64) -> Option<Snapshot> {
        let id = target(hwnd)?;
        let slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        if !self.enabled() {
            return None;
        }
        slot.value
            .as_ref()
            .filter(|s| {
                s.at.elapsed() < Duration::from_secs(2)
                    && s.target == id
                    && s.epoch == self.generation()
                    && s.policy == policy
            })
            .map(|s| s.value.clone())
    }
    // Publish the status and its payload under one lock. A status that
    // describes an unavailable selection must also clear the old payload.
    fn publish(&self, id: Target, epoch: u64, policy: u64, value: Snapshot) {
        let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        if self.enabled() && self.generation() == epoch {
            slot.value = Some(Captured {
                at: Instant::now(),
                target: id,
                epoch,
                policy,
                value,
            });
            slot.status = SelectionStatus::Ready;
        }
    }

    fn clear(&self, epoch: u64, status: SelectionStatus) {
        debug_assert_ne!(status, SelectionStatus::Ready);
        let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        if self.enabled() && self.generation() == epoch {
            slot.value = None;
            slot.status = status;
        }
    }
    #[cfg(windows)]
    pub fn start(&self, app: tauri::AppHandle) {
        use crate::{
            selection_worker::{Reader, Request},
            worker_ipc::TransportError,
        };
        use tauri::Manager;
        let state = self.clone();
        std::thread::spawn(move || {
            let mut reader = Reader::default();
            let mut failed: Option<(Target, Instant)> = None;
            let mut last_epoch = state.generation();
            let mut last_policy = None;
            let mut last_target = None;
            let mut active = false;
            while crate::ensure_running(&app).is_ok() {
                let demanded = state.enabled() && crate::displays::demand(&app).selection;
                if !demanded {
                    if active {
                        state.invalidate();
                        app.state::<crate::panel_context::KeyboardContext>()
                            .discard_selection();
                        active = false;
                    }
                    reader.reset();
                    failed = None;
                    last_target = None;
                    if state.enabled() {
                        state.clear(state.generation(), SelectionStatus::NoConsumer);
                    }
                    std::thread::sleep(Duration::from_millis(450));
                    continue;
                }
                active = true;
                let epoch = state.generation();
                let prefs = app.state::<crate::settings::Preferences>().shared().0;
                let policy = prefs.capture_policy();
                if epoch != last_epoch || last_policy != Some(policy) {
                    failed = None;
                    last_epoch = epoch;
                    last_policy = Some(policy);
                }
                let Some(id) = target(crate::foreground::target()) else {
                    // Frozen keyboard-panel context is held separately. Do not retain
                    // a live selection across an observed loss of foreground.
                    state.clear(epoch, SelectionStatus::NoTarget);
                    last_target = None;
                    failed = None;
                    std::thread::sleep(Duration::from_millis(450));
                    continue;
                };
                if last_target != Some(id) {
                    state.clear(epoch, SelectionStatus::Waiting);
                    last_target = Some(id);
                    failed = None;
                }
                if failed.is_some_and(|(t, at)| t == id && at.elapsed() < Duration::from_secs(8)) {
                    std::thread::sleep(Duration::from_millis(450));
                    continue;
                }
                let executable = crate::foreground::window_executable(id.hwnd);
                if executable.is_empty() || prefs.excludes(&executable) {
                    state.clear(epoch, SelectionStatus::Excluded);
                    std::thread::sleep(Duration::from_millis(450));
                    continue;
                }
                let request = Request {
                    target: id.hwnd,
                    pid: id.pid,
                    parent_pid: std::process::id(),
                    excluded: prefs.excluded_apps.clone(),
                };
                match reader.read(request, || {
                    crate::ensure_running(&app).is_err()
                        || !state.enabled()
                        || state.generation() != epoch
                        || target(crate::foreground::target()) != Some(id)
                        || app
                            .state::<crate::settings::Preferences>()
                            .shared()
                            .0
                            .capture_policy()
                            != policy
                        || !crate::displays::demand(&app).selection
                }) {
                    Ok(text) => {
                        failed = None;
                        if target(crate::foreground::target()) == Some(id) {
                            if let Some(text) = text {
                                let value = Snapshot {
                                    kind: opensill_core::classify(&text),
                                    text,
                                    status: crate::clipboard::CaptureStatus::Ready,
                                    source: opensill_core::actions::InputSource::Selection,
                                    files: Vec::new(),
                                    image_available: false,
                                    sequence: None,
                                    capture_owner: None,
                                };
                                state.publish(id, epoch, policy, value);
                            } else {
                                state.clear(epoch, SelectionStatus::NoSelection);
                            }
                        } else {
                            state.clear(epoch, SelectionStatus::NoTarget);
                        }
                    }
                    Err(TransportError::Cancelled) => {
                        failed = None;
                        state.clear(epoch, SelectionStatus::Waiting);
                        continue;
                    }
                    Err(e) => {
                        failed = Some((id, Instant::now()));
                        state.clear(
                            epoch,
                            if e == TransportError::Timeout {
                                SelectionStatus::Timeout
                            } else {
                                SelectionStatus::Unavailable
                            },
                        );
                    }
                }
                std::thread::sleep(Duration::from_millis(450));
            }
            reader.reset();
            state.invalidate();
        });
    }
    #[cfg(not(windows))]
    pub fn start(&self, _: tauri::AppHandle) {}
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn concurrent_tray_toggles_are_serialized() {
        let state = SelectionState::default();
        let initial = state.generation();
        let barrier = Arc::new(std::sync::Barrier::new(3));
        let threads: Vec<_> = (0..2)
            .map(|_| {
                let state = state.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    state.toggle()
                })
            })
            .collect();
        barrier.wait();
        let mut outcomes: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
        outcomes.sort_unstable();
        assert_eq!(outcomes, vec![false, true]);
        assert!(state.enabled());
        assert_eq!(state.generation(), initial + 2);
    }
    #[test]
    fn late_status_from_old_generation_cannot_replace_waiting_state() {
        let state = SelectionState::default();
        let initial = state.generation();
        state.clear(initial, SelectionStatus::NoSelection);
        assert_eq!(state.status(), "no readable selection");
        state.set_enabled(false);
        state.set_enabled(true);
        assert_eq!(state.status(), "waiting");
        state.clear(initial, SelectionStatus::Timeout);
        assert_eq!(state.status(), "waiting");
        state.clear(state.generation(), SelectionStatus::NoSelection);
        assert_eq!(state.status(), "no readable selection");
    }
    #[test]
    fn old_generation_cannot_publish_after_resume() {
        let s = SelectionState::default();
        let id = Target { hwnd: 1, pid: 2 };
        let generation = s.generation();
        s.set_enabled(false);
        s.set_enabled(true);
        s.publish(
            id,
            generation,
            0,
            Snapshot {
                text: "old".into(),
                kind: opensill_core::ContextKind::Text,
                status: crate::clipboard::CaptureStatus::Ready,
                source: opensill_core::actions::InputSource::Selection,
                files: vec![],
                image_available: false,
                sequence: None,
                capture_owner: None,
            },
        );
        assert!(s.slot.lock().unwrap().value.is_none());
        s.publish(
            id,
            s.generation(),
            0,
            Snapshot {
                text: "new".into(),
                kind: opensill_core::ContextKind::Text,
                status: crate::clipboard::CaptureStatus::Ready,
                source: opensill_core::actions::InputSource::Selection,
                files: vec![],
                image_available: false,
                sequence: None,
                capture_owner: None,
            },
        );
        assert!(s.slot.lock().unwrap().value.is_some());
        assert_eq!(s.status(), "ready");
        s.clear(generation, SelectionStatus::Timeout);
        assert!(s.slot.lock().unwrap().value.is_some());
        assert_eq!(s.status(), "ready");
        s.clear(s.generation(), SelectionStatus::Timeout);
        assert!(s.slot.lock().unwrap().value.is_none());
        assert_eq!(s.status(), "selection provider timed out");
        s.invalidate();
        assert_eq!(s.status(), "waiting");
    }
}
