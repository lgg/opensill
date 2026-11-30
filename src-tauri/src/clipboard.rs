//! Single reader, bounded native text capture. No history or writes here.
use opensill_core::{classify, ContextKind};
use serde::Serialize;
use std::{sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}}, time::Duration};

#[derive(Clone, Serialize, PartialEq, Eq)]
pub struct Snapshot {
    pub text: String,
    pub kind: ContextKind,
    pub status: &'static str,
    pub source: &'static str,
}
impl Snapshot {
    fn empty(status: &'static str) -> Self {
        Self { text: String::new(), kind: ContextKind::Empty, status, source: "clipboard" }
    }
    fn text(text: String) -> Self {
        Self { kind: classify(&text), text, status: "ready", source: "clipboard" }
    }
}
#[derive(Clone)]
pub struct ClipboardState {
    snapshot: Arc<Mutex<Snapshot>>,
    refresh: Arc<AtomicBool>,
    enabled: Arc<AtomicBool>,
}
impl Default for ClipboardState {
    fn default() -> Self {
        Self {
            snapshot: Arc::new(Mutex::new(Snapshot::empty("waiting"))),
            refresh: Arc::new(AtomicBool::new(true)),
            enabled: Arc::new(AtomicBool::new(true)),
        }
    }
}
impl ClipboardState {
    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub fn refresh(&self) { self.refresh.store(true, Ordering::Release); }
    pub fn enabled(&self) -> bool { self.enabled.load(Ordering::Acquire) }
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Release);
        if !enabled { self.publish(Snapshot::empty("paused")); }
        self.refresh();
    }
    fn publish(&self, value: Snapshot) {
        let mut snapshot = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        *snapshot = if self.enabled() { value } else { Snapshot::empty("paused") };
    }
    pub fn start(&self, history: crate::history::History) {
        let state = self.clone();
        std::thread::spawn(move || {
            let mut last = None;
            let mut retry = 0;
            let mut observed_once = false;
            let mut was_enabled = false;
            let mut record_change = false;
            loop {
                if state.enabled() {
                    if !was_enabled { observed_once = false; record_change = false; }
                    was_enabled = true;
                    let seq = sequence();
                    let force = state.refresh.swap(false, Ordering::AcqRel);
                    if force || seq != last {
                        if seq != last { record_change = observed_once && seq.is_some() && history.enabled(); }
                        else if force { record_change = false; }
                        observed_once = true;
                        // Invalidate old text before any potentially delayed native rendering.
                        state.publish(Snapshot::empty("reading"));
                        last = seq;
                        retry = 0;
                    }
                    if state.snapshot().status == "reading" {
                        match read_text() {
                            Ok(value) => {
                                // Discard a capture if the clipboard changed during read.
                                if sequence() == seq && !state.refresh.load(Ordering::Acquire) {
                                    if record_change && value.status == "ready" && state.enabled() {
                                        // No clipboard lock is held by this point. Failure never stops capture.
                                        if let Err(e) = history.record(&value.text) { eprintln!("History record failed: {e}"); }
                                    }
                                    record_change = false;
                                    state.publish(value);
                                } else { state.refresh(); }
                            }
                            Err(()) => {
                                retry += 1;
                                if retry >= 3 { state.publish(Snapshot::empty("busy")); }
                            }
                        }
                    }
                } else { was_enabled = false; }
                std::thread::sleep(Duration::from_millis(350));
            }
        });
    }
}

#[cfg(windows)]
fn sequence() -> Option<u32> {
    let n = unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() };
    (n != 0).then_some(n)
}
#[cfg(not(windows))]
fn sequence() -> Option<u32> { None }

#[cfg(windows)]
fn read_text() -> Result<Snapshot, ()> {
    use windows_sys::Win32::System::{DataExchange::*, Memory::*};
    use windows_sys::Win32::Foundation::HGLOBAL;
    const CF_UNICODETEXT: u32 = 13;
    const LIMIT: usize = 256 * 1024;
    struct ClipboardGuard;
    impl Drop for ClipboardGuard { fn drop(&mut self) { unsafe { CloseClipboard(); } } }
    struct GlobalGuard(HGLOBAL);
    impl Drop for GlobalGuard { fn drop(&mut self) { unsafe { GlobalUnlock(self.0); } } }

    // Register privacy markers before opening clipboard. Conservatively skip marked items.
    let markers = ["ExcludeClipboardContentFromMonitorProcessing", "CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"];
    let excluded = markers.map(|s| {
        let name: Vec<u16> = s.encode_utf16().chain(Some(0)).collect();
        unsafe { RegisterClipboardFormatW(name.as_ptr()) }
    });
    let units = {
        if unsafe { OpenClipboard(std::ptr::null_mut()) } == 0 { return Err(()); }
        let _clipboard = ClipboardGuard;
        if excluded[0] == 0 || excluded[1] == 0 || excluded[2] == 0 {
            return Ok(Snapshot::empty("privacy check unavailable"));
        }
        if unsafe { IsClipboardFormatAvailable(excluded[0]) } != 0 {
            return Ok(Snapshot::empty("private clipboard"));
        }
        // These two markers carry a DWORD: zero means do not include/upload.
        for marker in &excluded[1..] {
            if unsafe { IsClipboardFormatAvailable(*marker) } != 0 {
                let h = unsafe { GetClipboardData(*marker) };
                if h.is_null() || unsafe { GlobalSize(h) } < 4 { return Ok(Snapshot::empty("private clipboard")); }
                let p = unsafe { GlobalLock(h) };
                if p.is_null() { return Ok(Snapshot::empty("private clipboard")); }
                let _unlock = GlobalGuard(h);
                if unsafe { std::ptr::read_unaligned(p.cast::<u32>()) } == 0 {
                    return Ok(Snapshot::empty("private clipboard"));
                }
            }
        }
        if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) } == 0 {
            return Ok(Snapshot::empty("no text"));
        }
        let handle = unsafe { GetClipboardData(CF_UNICODETEXT) };
        if handle.is_null() { return Err(()); }
        let bytes = unsafe { GlobalSize(handle) };
        if bytes == 0 || bytes > LIMIT || bytes % 2 != 0 {
            return Ok(Snapshot::empty("text too large or invalid"));
        }
        let pointer = unsafe { GlobalLock(handle) };
        if pointer.is_null() { return Err(()); }
        let _unlock = GlobalGuard(handle);
        let slice = unsafe { std::slice::from_raw_parts(pointer.cast::<u16>(), bytes / 2) };
        let end = slice.iter().position(|&v| v == 0).unwrap_or(slice.len());
        slice[..end].to_vec()
    }; // Both GlobalUnlock and CloseClipboard happen before decoding and classification.
    Ok(Snapshot::text(String::from_utf16_lossy(&units)))
}
#[cfg(not(windows))]
fn read_text() -> Result<Snapshot, ()> {
    Ok(Snapshot::empty("Windows adapter only"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn disabling_clears_and_prevents_publication() {
        let s = ClipboardState::default();
        s.publish(Snapshot::text("secret".into()));
        s.set_enabled(false);
        s.publish(Snapshot::text("stale".into()));
        assert_eq!(s.snapshot().status, "paused");
        assert!(s.snapshot().text.is_empty());
    }
    #[test] fn distinguishes_clipboard_source() {
        assert_eq!(Snapshot::text("https://example.org".into()).kind, ContextKind::Url);
        assert_eq!(Snapshot::text("text".into()).source, "clipboard");
    }
}
