//! UIA runs on a dedicated thread: slow providers cannot block clipboard or UI.
use std::{sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}}, time::{Duration, Instant}};
use crate::clipboard::Snapshot;
use opensill_core::classify;

#[derive(Clone)]
pub struct SelectionState {
    value: Arc<Mutex<Option<(Instant, Option<isize>, Snapshot)>>>,
    enabled: Arc<AtomicBool>,
}
impl Default for SelectionState {
    fn default() -> Self {
        Self { value: Arc::new(Mutex::new(None)), enabled: Arc::new(AtomicBool::new(true)) }
    }
}
impl SelectionState {
    pub fn enabled(&self) -> bool { self.enabled.load(Ordering::Acquire) }
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Release);
        if !enabled { self.publish(None); }
    }
    pub fn snapshot(&self) -> Option<Snapshot> { self.for_target(crate::foreground::target()) }
    pub(crate) fn for_target(&self,target:Option<isize>) -> Option<Snapshot> {
        if !self.enabled() { return None; }
        self.value.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
            .filter(|(at,captured,_)| at.elapsed() < Duration::from_secs(2)&&*captured==target)
            .map(|(_,_,s)| s.clone())
    }
    fn publish(&self, value: Option<Snapshot>) { self.publish_for(crate::foreground::target(),value); }
    fn publish_for(&self,target:Option<isize>,value:Option<Snapshot>){
        let mut slot = self.value.lock().unwrap_or_else(|e| e.into_inner());
        *slot = if self.enabled() { value.map(|s|(Instant::now(),target,s)) } else { None };
    }
    #[cfg(windows)]
    pub fn start(&self,app:tauri::AppHandle) {
        use uiautomation::{UIAutomation, patterns::UITextPattern};
        use tauri::Manager;
        let state = self.clone();
        std::thread::spawn(move || {
            let mut automation = None;
            loop {
                if state.enabled() {
                    let prefs=app.state::<crate::settings::Preferences>().get();
                    if prefs.excludes(&crate::foreground::executable()){state.publish(None);std::thread::sleep(Duration::from_millis(450));continue;}
                    if automation.is_none() { automation = UIAutomation::new().ok(); }
                    let target=crate::foreground::target();
                    let captured = automation.as_ref().and_then(|a| {
                        let element = a.get_focused_element().ok()?;
                        if element.get_process_id().ok()? as u32 == std::process::id() {
                            return None;
                        }
                        // Fail closed for unknown password status. Never synthesize Ctrl+C.
                        if element.is_password().ok()? { return None; }
                        let pattern = element.get_pattern::<UITextPattern>().ok()?;
                        let ranges = pattern.get_selection().ok()?;
                        if ranges.len() != 1 { return None; }
                        let range = ranges.first()?;
                        if range.get_enclosing_element().ok()?.is_password().ok()? { return None; }
                        let text = range.get_text(8193).ok()?;
                        if text.trim().is_empty() || text.chars().count() > 8192 { return None; }
                        Some(Snapshot { kind: classify(&text), text, status: "ready".into(), source: "selection".into(),files:Vec::new(),image_available:false,sequence:None })
                    });
                    if target==crate::foreground::target(){state.publish_for(target,captured);}else{state.publish(None);}
                }
                std::thread::sleep(Duration::from_millis(450));
            }
        });
    }
    #[cfg(not(windows))]
    pub fn start(&self,_:tauri::AppHandle) {}
}
#[cfg(test)]
mod tests {
    use super::*;
    use opensill_core::ContextKind;
    #[test] fn pause_drops_selection() {
        let s = SelectionState::default();
        s.publish(Some(Snapshot{text:"abc".into(),kind:ContextKind::Text,status:"ready".into(),source:"selection".into(),files:Vec::new(),image_available:false,sequence:None}));
        assert!(s.snapshot().is_some());
        s.set_enabled(false);
        assert!(s.snapshot().is_none());
    }
}
