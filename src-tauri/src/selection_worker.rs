//! UI Automation providers may hang indefinitely; isolate them from the host.
use serde::{Deserialize, Serialize};
use std::io;
const REQUEST_LIMIT: usize = 32 * 1024;
const RESPONSE_LIMIT: usize = 64 * 1024;
const MAX_SELECTION_UNITS: usize = 8192;
fn valid_selection(text: &str) -> bool {
    !text.trim().is_empty()
        && !text.contains('\0')
        && text.encode_utf16().count() <= MAX_SELECTION_UNITS
}
// Range endpoint equality alone cannot prove text equality: an editor can
// replace content in place without moving the selected range.
fn same_selection(before: &str, after: &str) -> bool {
    valid_selection(before) && valid_selection(after) && before == after
}
#[derive(Serialize, Deserialize)]
pub struct Request {
    pub target: isize,
    pub pid: u32,
    pub parent_pid: u32,
    pub excluded: Vec<String>,
}
impl Request {
    fn valid(&self) -> bool {
        self.target != 0
            && self.pid != 0
            && self.parent_pid != 0
            && self.pid != self.parent_pid
            && opensill_core::settings::valid_capture_exclusions(&self.excluded)
    }
}
#[cfg(windows)]
pub fn serve() -> io::Result<()> {
    use uiautomation::{patterns::UITextPattern, UIAutomation};
    let mut automation = None;
    crate::worker_ipc::serve(REQUEST_LIMIT, RESPONSE_LIMIT, |r: Request| {
        if !r.valid() {
            return Err(crate::worker_ipc::invalid());
        }
        let current = || {
            crate::foreground::target() == Some(r.target)
                && crate::foreground::window_pid(r.target) == Some(r.pid)
        };
        if !current() {
            return Ok(None);
        }
        let name = crate::foreground::window_executable(r.target);
        if name.is_empty() || opensill_core::settings::capture_excludes(&r.excluded, &name) {
            return Ok(None);
        }
        if automation.is_none() {
            automation = UIAutomation::new().ok();
        }
        let text = automation.as_ref().and_then(|a| {
            let root = a.get_raw_view_walker().ok()?;
            let belongs = |element: &uiautomation::UIElement| -> Option<bool> {
                // Prove the element is in the foreground window's UIA ancestry.
                // A renderer PID can legitimately differ from the browser window PID.
                let mut node = element.clone();
                for _ in 0..64 {
                    let pid = node.get_process_id().ok()? as u32;
                    if pid == r.parent_pid
                        || pid == std::process::id()
                        || node.is_password().ok()?
                    {
                        return Some(false);
                    }
                    let executable = crate::foreground::process_executable(pid);
                    if executable.is_empty()
                        || opensill_core::settings::capture_excludes(&r.excluded, &executable)
                    {
                        return Some(false);
                    }
                    let handle = node.get_native_window_handle().ok()?;
                    let hwnd: isize = handle.into();
                    if hwnd == r.target {
                        return Some(pid == r.pid);
                    }
                    node = root.get_parent(&node).ok()?;
                }
                Some(false)
            };
            let element = a.get_focused_element().ok()?;
            if !belongs(&element)? {
                return None;
            }
            let pattern = element.get_pattern::<UITextPattern>().ok()?;
            let ranges = pattern.get_selection().ok()?;
            if ranges.len() != 1 {
                return None;
            }
            let range = ranges.first()?;
            let enclosing = range.get_enclosing_element().ok()?;
            if !belongs(&enclosing)? {
                return None;
            }
            let text = range.get_text((MAX_SELECTION_UNITS + 1) as i32).ok()?;
            if !valid_selection(&text) {
                return None;
            }
            // A different control can gain focus inside the same HWND while a
            // provider is returning text. Reject that obsolete selection.
            let now = a.get_focused_element().ok()?;
            if !a.compare_elements(&element, &now).ok()? || !belongs(&now)? {
                return None;
            }
            let current = now
                .get_pattern::<UITextPattern>()
                .ok()?
                .get_selection()
                .ok()?;
            if current.len() != 1 || !range.compare(current.first()?).ok()? {
                return None;
            }
            let current_range = current.first()?;
            if !belongs(&current_range.get_enclosing_element().ok()?)? {
                return None;
            }
            let after = current_range
                .get_text((MAX_SELECTION_UNITS + 1) as i32)
                .ok()?;
            if !same_selection(&text, &after) {
                return None;
            }
            // Focus may also change during the second provider call.
            let final_focus = a.get_focused_element().ok()?;
            if !a.compare_elements(&now, &final_focus).ok()? || !belongs(&final_focus)? {
                return None;
            }
            Some(after)
        });
        Ok(if current() { text } else { None })
    })
}
#[cfg(not(windows))]
pub fn serve() -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Windows adapter only",
    ))
}
#[cfg(windows)]
#[derive(Default)]
pub struct Reader(crate::worker_ipc::Client<Request, Option<String>>);
#[cfg(windows)]
impl Reader {
    pub fn read(
        &mut self,
        request: Request,
        cancel: impl Fn() -> bool,
    ) -> Result<Option<String>, crate::worker_ipc::TransportError> {
        self.0.request_cancellable(
            "--opensill-selection-worker",
            request,
            REQUEST_LIMIT,
            RESPONSE_LIMIT,
            std::time::Duration::from_millis(1200),
            cancel,
        )
    }
    pub fn reset(&mut self) {
        self.0.reset();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_truncated_utf16_and_nul() {
        assert!(valid_selection(&"😀".repeat(4096)));
        assert!(!valid_selection(&format!("{}a", "😀".repeat(4096))));
        assert!(!valid_selection(&"x".repeat(8193)));
        assert!(!valid_selection("a\0b"));
        assert!(!valid_selection("  "));
    }
    #[test]
    fn equal_range_does_not_authorize_replaced_or_invalid_text() {
        assert!(same_selection("same 😀", "same 😀"));
        assert!(!same_selection("old", "new"));
        assert!(!same_selection("a\0b", "a\0b"));
        assert!(!same_selection(" ", " "));
        assert!(!same_selection(&"x".repeat(8193), &"x".repeat(8193)));
    }
    #[test]
    fn never_capture_host() {
        assert!(!Request {
            target: 1,
            pid: 1,
            parent_pid: 1,
            excluded: vec![]
        }
        .valid());
        assert!(Request {
            target: 1,
            pid: 2,
            parent_pid: 1,
            excluded: vec![]
        }
        .valid());
    }
}
