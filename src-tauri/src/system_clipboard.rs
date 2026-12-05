//! Explicit Windows history access. Does not enable history or import records.
use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub preview: String,
}
#[derive(Default)]
pub struct PreviewState(std::sync::Mutex<Preview>);
#[derive(Default)]
enum PreviewPhase {
    #[default]
    Idle,
    Loading,
    Published(std::collections::HashSet<String>),
}
#[derive(Default)]
struct Preview {
    revision: u64,
    phase: PreviewPhase,
}
#[derive(Serialize)]
pub struct PreviewView {
    pub token: String,
    pub items: Vec<Item>,
}
impl Preview {
    fn token(&self) -> String {
        self.revision.to_string()
    }
    fn clear(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.phase = PreviewPhase::Idle;
    }

    fn begin(&mut self) -> u64 {
        self.clear();
        self.phase = PreviewPhase::Loading;
        self.revision
    }

    fn publish(&mut self, revision: u64, items: Vec<Item>) -> Result<PreviewView, String> {
        if self.revision != revision || !matches!(self.phase, PreviewPhase::Loading) {
            return Err("Windows history preview closed or changed".into());
        }
        let mut ids = std::collections::HashSet::new();
        let items: Vec<_> = items
            .into_iter()
            .filter(|item| valid_id(&item.id) && ids.insert(item.id.clone()))
            .take(100)
            .map(|mut item| {
                item.preview = preview_text(&item.preview);
                item
            })
            .collect();
        // Keep only identifiers for the actual displayed rows, not their content.
        self.phase = PreviewPhase::Published(items.iter().map(|item| item.id.clone()).collect());
        Ok(PreviewView {
            token: self.token(),
            items,
        })
    }
    fn permits(&self, token: &str, id: &str) -> bool {
        token == self.token()
            && matches!(&self.phase, PreviewPhase::Published(ids) if ids.contains(id))
    }
}
impl PreviewState {
    pub fn clear(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
    pub fn begin(&self) -> Result<u64, String> {
        let mut p = self
            .0
            .lock()
            .map_err(|_| "Windows history preview unavailable")?;
        Ok(p.begin())
    }
    pub fn publish(&self, revision: u64, items: Vec<Item>) -> Result<PreviewView, String> {
        self.0
            .lock()
            .map_err(|_| "Windows history preview unavailable")?
            .publish(revision, items)
    }
    pub fn revoke(&self, token: &str) -> bool {
        let mut p = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if p.token() != token {
            return false;
        }
        p.clear();
        true
    }
    pub fn check(&self, token: &str, id: &str) -> Result<(), String> {
        if self
            .0
            .lock()
            .map_err(|_| "Windows history preview unavailable")?
            .permits(token, id)
        {
            Ok(())
        } else {
            Err("Windows history preview changed; load it again".into())
        }
    }
}
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 1024
        && !id
            .chars()
            .any(|c| c.is_control() || opensill_core::hidden_review_char(c))
}
use crate::clipboard_formats::display_preview as preview_text;
#[cfg(windows)]
pub fn list() -> Result<Vec<Item>, String> {
    use windows::ApplicationModel::DataTransfer::{
        Clipboard, ClipboardHistoryItemsResultStatus as Status, StandardDataFormats,
    };
    let _com = crate::winrt::Com::init()?;
    if !Clipboard::IsHistoryEnabled().map_err(|e| e.to_string())? {
        return Err("Windows history is disabled; OpenSill history works independently".into());
    }
    let result = Clipboard::GetHistoryItemsAsync()
        .and_then(|v| v.join())
        .map_err(|e| e.to_string())?;
    if result.Status().map_err(|e| e.to_string())? != Status::Success {
        return Err("Windows did not grant history access; use Win+V instead".into());
    }
    let items = result.Items().map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let text_format = StandardDataFormats::Text().map_err(|e| e.to_string())?;
    for i in 0..items.Size().map_err(|e| e.to_string())?.min(100) {
        let item = items.GetAt(i).map_err(|e| e.to_string())?;
        let id = item.Id().map_err(|e| e.to_string())?.to_string_lossy();
        if !valid_id(&id) {
            continue;
        }
        let content = item.Content().map_err(|e| e.to_string())?;
        let preview = if content.Contains(&text_format).unwrap_or(false) {
            content
                .GetTextAsync()
                .and_then(|v| v.join())
                .map(|v| preview_text(&v.to_string_lossy()))
                .unwrap_or_else(|_| "Text unavailable".into())
        } else {
            "Non-text item".into()
        };
        out.push(Item { id, preview });
    }
    Ok(out)
}
#[cfg(windows)]
pub fn restore(id: &str) -> Result<(), String> {
    use windows::ApplicationModel::DataTransfer::{
        Clipboard, ClipboardHistoryItemsResultStatus as Status, SetHistoryItemAsContentStatus,
    };
    if !valid_id(id) {
        return Err("Invalid Windows history item".into());
    }
    let _com = crate::winrt::Com::init()?;
    if !Clipboard::IsHistoryEnabled().map_err(|e| e.to_string())? {
        return Err("Windows history is disabled".into());
    }
    let result = Clipboard::GetHistoryItemsAsync()
        .and_then(|v| v.join())
        .map_err(|e| e.to_string())?;
    if result.Status().map_err(|e| e.to_string())? != Status::Success {
        return Err("Windows history unavailable".into());
    }
    let items = result.Items().map_err(|e| e.to_string())?;
    for i in 0..items.Size().map_err(|e| e.to_string())?.min(100) {
        let item = items.GetAt(i).map_err(|e| e.to_string())?;
        if item.Id().map_err(|e| e.to_string())?.to_string_lossy() == id {
            if !Clipboard::IsHistoryEnabled().map_err(|e| e.to_string())? {
                return Err("Windows history was disabled".into());
            }
            let result = Clipboard::SetHistoryItemAsContent(&item).map_err(|e| e.to_string())?;
            return if result == SetHistoryItemAsContentStatus::Success {
                Ok(())
            } else {
                Err("Windows rejected the clipboard item".into())
            };
        }
    }
    Err("Item no longer in Windows history".into())
}
#[cfg(not(windows))]
pub fn list() -> Result<Vec<Item>, String> {
    Err("Windows adapter only".into())
}
#[cfg(not(windows))]
pub fn restore(_: &str) -> Result<(), String> {
    Err("Windows adapter only".into())
}

#[cfg(test)]
mod preview_tests {
    use super::*;
    fn item(id: &str) -> Item {
        Item {
            id: id.into(),
            preview: "private preview".into(),
        }
    }
    #[test]
    fn preview_text_is_bounded_and_cannot_reorder_visible_controls() {
        assert_eq!(preview_text("a\n\u{202e}b\0c"), "a bc");
        assert_eq!(preview_text(&"😀".repeat(181)).chars().count(), 181);
        assert!(!valid_id("id\u{202e}"));
        let state = PreviewState::default();
        let v = state
            .publish(
                state.begin().unwrap(),
                vec![Item {
                    id: "safe".into(),
                    preview: "a\u{202e}b".into(),
                }],
            )
            .unwrap();
        assert_eq!(v.items[0].preview, "ab");
        assert!(state.check(&v.token, "safe").is_ok());
    }
    #[test]
    fn preview_only_authorizes_current_displayed_ids() {
        let state = PreviewState::default();
        let revision = state.begin().unwrap();
        let view = state
            .publish(
                revision,
                vec![item("a"), item("a"), item(""), item("bad\nid"), item("b")],
            )
            .unwrap();
        assert_eq!(view.items.len(), 2);
        assert!(state.check(&view.token, "a").is_ok());
        assert!(state.check(&view.token, "missing").is_err());
        assert!(state.revoke(&view.token));
        assert!(state.check(&view.token, "a").is_err());
        assert!(state.publish(revision, vec![item("a")]).is_err());
    }
    #[test]
    fn history_revision_can_publish_only_once_even_when_empty() {
        let state = PreviewState::default();
        assert!(state.publish(0, vec![item("unreviewed")]).is_err());
        let revision = state.begin().unwrap();
        assert!(state.check(&revision.to_string(), "unreviewed").is_err());
        let empty = state.publish(revision, vec![]).unwrap();
        assert!(empty.items.is_empty());
        assert!(state.publish(revision, vec![item("unreviewed")]).is_err());
        assert!(state.check(&empty.token, "unreviewed").is_err());
        let next = state.begin().unwrap();
        let view = state.publish(next, vec![item("approved")]).unwrap();
        assert!(state.publish(next, vec![item("replacement")]).is_err());
        assert!(state.check(&view.token, "approved").is_ok());
        assert!(state.check(&view.token, "replacement").is_err());
    }

    #[test]
    fn old_revoke_cannot_invalidate_new_preview_and_close_invalidates_pending_load() {
        let state = PreviewState::default();
        let first = state
            .publish(state.begin().unwrap(), vec![item("a")])
            .unwrap();
        let second = state
            .publish(state.begin().unwrap(), vec![item("a")])
            .unwrap();
        assert_ne!(first.token, second.token);
        assert!(!state.revoke(&first.token));
        assert!(state.check(&second.token, "a").is_ok());
        let pending = state.begin().unwrap();
        state.clear();
        assert!(state.publish(pending, vec![item("a")]).is_err());
    }
}
