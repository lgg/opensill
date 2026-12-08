//! Single panel context IPC. Keyboard focus can retain the exact external target and
//! selection until the panel loses focus. No retained target is reused by another panel.
use crate::{
    actions::{self, Available},
    clipboard::{ClipboardState, Snapshot},
    selection::SelectionState,
    settings::Preferences,
};
use serde::Serialize;
use std::sync::Mutex;
use tauri::{AppHandle, Manager, WebviewWindow};

#[derive(Clone, PartialEq, Eq)]
struct Frozen {
    panel: String,
    target: isize,
    pid: u32,
    selection_epoch: u64,
    policy: u64,
    selection: Option<Snapshot>,
}
#[derive(Default)]
pub struct KeyboardContext(Mutex<Option<Frozen>>);
impl KeyboardContext {
    pub fn capture(&self, app: &AppHandle, panel: &str) {
        let data = crate::foreground::target().and_then(|target| {
            let pid = crate::foreground::window_pid(target)?;
            let state = app.state::<SelectionState>();
            let selection_epoch = state.generation();
            let prefs = app.state::<Preferences>().shared().0;
            let policy = prefs.capture_policy();
            let profile = prefs.profile(panel);
            let selection = if profile.show_context && profile.prefer_selection {
                state.for_target(Some(target), policy)
            } else {
                None
            };
            let selection =
                selection.filter(|_| state.enabled() && state.generation() == selection_epoch);
            Some(Frozen {
                panel: panel.to_owned(),
                target,
                pid,
                selection_epoch,
                policy,
                selection,
            })
        });
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        // Repeated hotkey presses on the same panel must not erase the only
        // external target. Never transfer a frozen selection to another panel.
        if !(data.is_none()
            && slot.as_ref().is_some_and(|s| {
                s.panel == panel && crate::foreground::window_pid(s.target) == Some(s.pid)
            }))
        {
            *slot = data;
        }
        // A pause/refresh may race with capture between reading the state and
        // acquiring this slot. Preserve the target for call controls, not text.
        let state = app.state::<SelectionState>();
        let prefs = app.state::<Preferences>().shared().0;
        let policy = prefs.capture_policy();
        let profile = prefs.profile(panel);
        if let Some(s) = slot.as_mut() {
            if !profile.enabled
                || !profile.show_context
                || !profile.prefer_selection
                || !state.enabled()
                || s.selection_epoch != state.generation()
                || s.policy != policy
            {
                s.selection = None;
            }
        }
    }
    pub(crate) fn discard_selection(&self) {
        if let Some(s) = self.0.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            s.selection = None;
        }
    }
    pub fn clear(&self, panel: &str) {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if s.as_ref().is_some_and(|v| v.panel == panel) {
            *s = None;
        }
    }
    fn for_panel(&self, window: &WebviewWindow) -> Option<Frozen> {
        if !window.is_focused().unwrap_or(false) {
            return None;
        }
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .filter(|s| {
                s.panel == window.label() && crate::foreground::window_pid(s.target) == Some(s.pid)
            })
            .cloned()
    }
    fn still_current(&self, window: &WebviewWindow, expected: &Frozen) -> bool {
        let focused = window.is_focused().unwrap_or(false);
        let slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        frozen_matches(focused, window.label(), slot.as_ref(), expected)
            && crate::foreground::window_pid(expected.target) == Some(expected.pid)
    }
}
fn frozen_matches(focused: bool, label: &str, current: Option<&Frozen>, expected: &Frozen) -> bool {
    focused && expected.panel == label && current == Some(expected)
}
pub(crate) fn usable_panel(app: &AppHandle, window: &WebviewWindow) -> bool {
    !app.state::<crate::Lifecycle>()
        .quitting
        .load(std::sync::atomic::Ordering::Acquire)
        && window.label().starts_with("panel-")
        && crate::current_window(app, window)
        && app
            .state::<Preferences>()
            .shared()
            .0
            .profile(window.label())
            .enabled
        && app
            .state::<crate::displays::DisplayState>()
            .usable(window.label())
        && window.is_visible().unwrap_or(false)
}
/// Feature visibility is checked at the native dispatch boundary as well as
/// in the UI. A stale button from a collapsed or reconfigured panel must not
/// mutate a shared device or another panel's timer.
pub(crate) fn require_widget(
    app: &AppHandle,
    window: &WebviewWindow,
    enabled: impl FnOnce(&opensill_core::settings::Profile) -> bool,
) -> Result<(), String> {
    if !usable_panel(app, window)
        || !enabled(
            app.state::<Preferences>()
                .shared()
                .0
                .profile(window.label()),
        )
    {
        return Err("This panel or widget is unavailable; reveal it and refresh".into());
    }
    Ok(())
}
pub(crate) fn require_desktop_or_widget(
    app: &AppHandle,
    window: &WebviewWindow,
    enabled: impl FnOnce(&opensill_core::settings::Profile) -> bool,
) -> Result<(), String> {
    if window.label() == "utility-desktop" {
        return crate::require_utility(app, window, "utility-desktop");
    }
    require_widget(app, window, enabled)
}
/// Target-sensitive actions may use a retained HWND only from the actual focused panel.
pub fn action_target(app: &AppHandle, caller: &WebviewWindow) -> Option<isize> {
    if !usable_panel(app, caller) {
        return None;
    }
    if let Some(target) = crate::foreground::target() {
        return Some(target);
    }
    // The calling webview, not an arbitrary focused panel, owns its frozen
    // target. A click on a different no-activate panel must not borrow it.
    app.state::<KeyboardContext>()
        .for_panel(caller)
        .map(|s| s.target)
}

fn identity_token(hwnd: isize, pid: u32) -> String {
    format!("{hwnd:x}:{pid:x}")
}
fn token(hwnd: isize) -> Option<String> {
    Some(identity_token(hwnd, crate::foreground::window_pid(hwnd)?))
}
pub fn checked_target(
    app: &AppHandle,
    caller: &WebviewWindow,
    expected: Option<&str>,
) -> Result<(isize, u32), String> {
    let hwnd = action_target(app, caller).ok_or("No active target window for this panel")?;
    let pid = crate::foreground::window_pid(hwnd).ok_or("Target window closed")?;
    let actual = identity_token(hwnd, pid);
    if expected != Some(actual.as_str()) {
        return Err("Target changed. Refresh the panel and try again.".into());
    }
    Ok((hwnd, pid))
}
/// Only bounded, opt-in preview data crosses the panel IPC boundary.
#[derive(Serialize)]
struct SnapshotView {
    kind: opensill_core::ContextKind,
    status: String,
    source: opensill_core::actions::InputSource,
    sequence: Option<u32>,
    has_files: bool,
    image_available: bool,
    preview: Option<String>,
}
impl SnapshotView {
    fn new(snapshot: &Snapshot, show_preview: bool) -> Self {
        let preview = if show_preview {
            if !snapshot.files.is_empty() {
                Some(format!("{} file(s)", snapshot.files.len()))
            } else {
                let text = bounded_preview(&snapshot.text);
                if !text.is_empty() {
                    Some(text)
                } else if snapshot.image_available {
                    Some("Clipboard image".into())
                } else {
                    None
                }
            }
        } else {
            None
        };
        Self {
            kind: snapshot.kind,
            status: snapshot.status.label().into(),
            source: snapshot.source,
            sequence: snapshot.sequence,
            has_files: !snapshot.files.is_empty(),
            image_available: snapshot.image_available,
            preview,
        }
    }
}
fn bounded_preview(text: &str) -> String {
    let mut out = String::new();
    let mut count = 0;
    let mut space = false;
    for c in text.chars() {
        if c.is_whitespace() {
            space = count > 0;
            continue;
        }
        if c.is_control() || opensill_core::hidden_review_char(c) {
            continue;
        }
        if space && count < 100 {
            out.push(' ');
            count += 1;
            space = false;
        }
        if count == 100 {
            if out.ends_with(' ') {
                out.pop();
            }
            out.push('…');
            break;
        }
        out.push(c);
        count += 1;
    }
    out
}
#[derive(Serialize)]
pub struct ContextData {
    #[serde(skip_serializing)]
    pub snapshot: Snapshot,
    #[serde(rename = "snapshot")]
    view: SnapshotView,
    pub executable: String,
    pub target_token: Option<String>,
    pub actions: Vec<Available>,
    pub builtins: Vec<opensill_core::builtins::Item>,
    pub call_control: Option<String>,
    pub quick_apps: Vec<crate::desktop::LaunchLabel>,
}
#[derive(Serialize)]
pub struct PanelContext {
    pub context_stamp: String,
    pub interactive: bool,
    pub context: Option<ContextData>,
    pub profile: opensill_core::settings::Profile,
    pub clipboard_enabled: bool,
    pub selection_enabled: bool,
    pub selection_status: &'static str,
    pub history_enabled: bool,
    pub prefer_selection: bool,
    pub media: crate::media_state::Status,
    pub call_timer: Option<crate::timer::CallStatus>,
    pub metrics: Option<crate::desktop::Metrics>,
    pub countdown: Option<crate::timer::CountdownStatus>,
}
fn stamp(
    snapshot: &Snapshot,
    executable: &str,
    target: Option<&str>,
    revision: u64,
    show_context: bool,
    interactive: bool,
    panel: &str,
    epochs: (u64, u64, u64),
) -> String {
    use std::{
        collections::hash_map::RandomState,
        hash::{BuildHasher, Hash, Hasher},
        sync::OnceLock,
    };
    // Keep the equality fingerprint stable for this process only. Avoid
    // publishing a deterministic digest of a hidden clipboard/selection.
    static HASHER: OnceLock<RandomState> = OnceLock::new();
    let mut h = HASHER.get_or_init(RandomState::new).build_hasher();
    snapshot.hash(&mut h);
    executable.hash(&mut h);
    target.hash(&mut h);
    revision.hash(&mut h);
    show_context.hash(&mut h);
    interactive.hash(&mut h);
    panel.hash(&mut h);
    epochs.hash(&mut h);
    // Local redraw optimization only; this fingerprint is not an authorization token.
    format!("{:016x}", h.finish())
}
impl PanelContext {
    fn revoke(&mut self) {
        self.interactive = false;
        self.context = None;
        self.profile.show_context = false;
        self.context_stamp.clear();
        self.media = Default::default();
        self.call_timer = None;
        self.metrics = None;
        self.countdown = None;
    }
}
fn context_on_display(mode: opensill_core::settings::Mode, focused: bool, frozen: bool) -> bool {
    !matches!(mode, opensill_core::settings::Mode::Hybrid) || focused || frozen
}
fn publication_current(
    expected: (u64, u64, u64, u64),
    actual: (u64, u64, u64, u64),
    usable: bool,
    target_current: bool,
) -> bool {
    usable && target_current && expected == actual
}

// Epochs invalidate policy changes, not ordinary copies or a changed
// selection within the same window. Compare the effective snapshot again
// after building the action catalog, including the unchanged-stamp path.
fn snapshot_still_current(
    show_context: bool,
    expected: &Snapshot,
    read_current: impl FnOnce() -> Snapshot,
) -> bool {
    !show_context || expected == &read_current()
}
#[tauri::command]
pub fn panel_context(
    app: AppHandle,
    window: WebviewWindow,
    known_context: Option<String>,
) -> PanelContext {
    let clipboard = app.state::<ClipboardState>();
    let selected = app.state::<SelectionState>();
    let displays = app.state::<crate::displays::DisplayState>();
    let display_epoch = displays.topology_generation();
    let clipboard_epoch = clipboard.generation();
    let selection_epoch = selected.generation();
    let usable = usable_panel(&app, &window);
    let live = if usable {
        crate::foreground::target()
    } else {
        None
    };
    let frozen = if usable && live.is_none() {
        app.state::<KeyboardContext>().for_panel(&window)
    } else {
        None
    };
    let target = live.or_else(|| frozen.as_ref().map(|s| s.target));
    let identity = target.and_then(token);
    let mut executable = target
        .map(crate::foreground::window_executable)
        .unwrap_or_default();
    let (prefs, revision) = app.state::<Preferences>().shared();
    let policy = prefs.capture_policy();
    let mut profile = prefs.profile(window.label()).clone();
    if !profile.enabled || !usable {
        profile.show_context = false;
    }
    if !context_on_display(
        prefs.mode,
        displays.focused(window.label()),
        frozen.is_some(),
    ) {
        profile.show_context = false;
    }
    let prefer_selection = profile.prefer_selection;
    let selection_eligible = profile.show_context
        && prefer_selection
        && identity.is_some()
        && !executable.is_empty()
        && !prefs.excludes(&executable);
    let read_selection = || {
        if !selection_eligible || !selected.enabled() || selected.generation() != selection_epoch {
            return None;
        }
        let value = match &frozen {
            Some(s) if s.selection_epoch == selection_epoch && s.policy == policy => {
                s.selection.clone()
            }
            Some(_) => None,
            None => selected.for_target(target, policy),
        };
        value.filter(|_| selected.enabled() && selected.generation() == selection_epoch)
    };
    let selection = read_selection();
    // Focus can move to another OpenSill utility while the external HWND
    // remains alive and foreground::target() still returns None.
    let still_usable = usable && profile.enabled && usable_panel(&app, &window);
    let same = still_usable
        && live == crate::foreground::target()
        && target.and_then(token) == identity
        && frozen
            .as_ref()
            .is_none_or(|s| app.state::<KeyboardContext>().still_current(&window, s));
    if !still_usable
        || (!same
            && frozen.is_some()
            && matches!(prefs.mode, opensill_core::settings::Mode::Hybrid)
            && !app
                .state::<crate::displays::DisplayState>()
                .focused(window.label()))
    {
        profile.show_context = false;
    }
    let target_token = if same {
        identity.clone()
    } else {
        executable.clear();
        None
    };
    let snapshot = if !profile.show_context {
        Snapshot::empty(crate::clipboard::CaptureStatus::Hidden)
    } else if same {
        selection.unwrap_or_else(|| clipboard.current(policy))
    } else {
        clipboard.current(policy)
    };
    let current_epochs = (
        clipboard.generation(),
        selected.generation(),
        displays.topology_generation(),
    );
    let epochs = (clipboard_epoch, selection_epoch, display_epoch);
    // Never publish an actionable snapshot assembled across a capture reset or monitor change.
    let still_usable = still_usable && current_epochs.2 == display_epoch;
    if current_epochs != epochs || app.state::<Preferences>().shared().1 != revision {
        profile.show_context = false;
    }
    let snapshot = if !profile.show_context {
        Snapshot::empty(crate::clipboard::CaptureStatus::Changed)
    } else {
        snapshot
    };
    let context_stamp = stamp(
        &snapshot,
        &executable,
        target_token.as_deref(),
        revision,
        profile.show_context,
        still_usable,
        window.label(),
        epochs,
    );
    let (context, retained_snapshot) = if known_context.as_deref() == Some(context_stamp.as_str()) {
        (None, Some(snapshot))
    } else {
        let actions = if profile.show_context {
            actions::matching_snapshot(&app, &prefs, revision, &snapshot, &executable)
        } else {
            Vec::new()
        };
        let call_control =
            if still_usable && profile.enabled && profile.show_call && target_token.is_some() {
                opensill_core::calls::end_control(&executable).map(|c| c.name.to_owned())
            } else {
                None
            };
        let mut languages = vec![prefs.translation_language.clone()];
        languages.extend(prefs.extra_translation_languages.iter().cloned());
        let builtins = if profile.show_context {
            opensill_core::builtins::plan_with_shortener(
                opensill_core::builtins::Input {
                    text: &snapshot.text,
                    kind: snapshot.kind,
                    files: &snapshot.files,
                    image: snapshot.image_available,
                    executable: &executable,
                    languages: &languages,
                    disabled: &prefs.disabled_builtin_groups,
                },
                prefs.shortener,
            )
        } else {
            Vec::new()
        };
        let view = SnapshotView::new(&snapshot, profile.show_context && profile.show_preview);
        (
            Some(ContextData {
                snapshot,
                view,
                executable,
                target_token,
                actions,
                builtins,
                call_control,
                quick_apps: if still_usable && profile.show_quick_apps {
                    crate::desktop::labels(&prefs)
                } else {
                    Vec::new()
                },
            }),
            None,
        )
    };
    let metrics = (still_usable && profile.show_metrics)
        .then(|| app.state::<crate::desktop::Desktop>().metrics())
        .flatten();
    let countdown = (still_usable && profile.show_countdown)
        .then(|| app.state::<crate::timer::Countdown>().status());
    let call_timer = (still_usable && profile.show_call)
        .then(|| app.state::<crate::timer::CallTimer>().status());
    let media = if still_usable {
        app.state::<crate::media_state::MediaState>()
            .get()
            .for_widgets(profile.show_media, profile.show_call)
    } else {
        Default::default()
    };
    let mut result = PanelContext {
        context_stamp,
        interactive: still_usable,
        context,
        profile,
        clipboard_enabled: clipboard.enabled(),
        selection_enabled: selected.enabled(),
        selection_status: selected.status(),
        history_enabled: app.state::<crate::history::History>().enabled(),
        prefer_selection,
        media,
        call_timer,
        metrics,
        countdown,
    };
    // Rule compilation, native focus queries and widget reads can take
    // time. Revalidate at publication, not just before assembling actions.
    // The snapshot is owned by either the returned context or the
    // unchanged-stamp branch, never copied just for the final check.
    let reviewed = result
        .context
        .as_ref()
        .map(|data| &data.snapshot)
        .or(retained_snapshot.as_ref());
    let snapshot_current = reviewed.is_some_and(|reviewed| {
        snapshot_still_current(result.profile.show_context, reviewed, || {
            if same {
                read_selection().unwrap_or_else(|| clipboard.current(policy))
            } else {
                clipboard.current(policy)
            }
        })
    });
    let target_current = !same
        || (live == crate::foreground::target()
            && target.and_then(token) == identity
            && frozen
                .as_ref()
                .is_none_or(|s| app.state::<KeyboardContext>().still_current(&window, s)));
    let usable_now = still_usable && usable_panel(&app, &window);
    let context_still_visible = !result.profile.show_context
        || context_on_display(
            prefs.mode,
            displays.focused(window.label()),
            frozen
                .as_ref()
                .is_some_and(|s| app.state::<KeyboardContext>().still_current(&window, s)),
        );
    let current = (
        clipboard.generation(),
        selected.generation(),
        displays.topology_generation(),
        app.state::<Preferences>().shared().1,
    );
    let expected = (clipboard_epoch, selection_epoch, display_epoch, revision);
    if !publication_current(expected, current, usable_now, target_current)
        || !context_still_visible
        || !snapshot_current
    {
        result.revoke();
    }
    result
}
// Custom action inputs are obtained from the native snapshot, never from
// editable IPC arguments. The stamp is a freshness check, not a secret.
fn take_action_context(
    current: PanelContext,
    expected: &str,
    key: &str,
) -> Result<ContextData, String> {
    if !current.interactive || !current.profile.show_context || current.context_stamp != expected {
        return Err("Context changed; refresh the panel and choose the action again.".into());
    }
    let data = current.context.ok_or("Context unavailable")?;
    if !data.actions.iter().any(|a| a.key == key) {
        return Err("Action is no longer available for this context".into());
    }
    Ok(data)
}
pub(crate) fn checked_action_context(
    app: &AppHandle,
    window: &WebviewWindow,
    expected: &str,
    key: &str,
) -> Result<ContextData, String> {
    if !window.label().starts_with("panel-") || expected.len() != 16 {
        return Err("Invalid panel context".into());
    }
    take_action_context(
        panel_context(app.clone(), window.clone(), None),
        expected,
        key,
    )
}

/// Read the exact native snapshot represented by a built-in action.
pub(crate) fn checked_builtin_context(
    app: &AppHandle,
    window: &WebviewWindow,
    expected: &str,
    id: opensill_core::builtins::Id,
    value: &str,
) -> Result<ContextData, String> {
    if !window.label().starts_with("panel-") || expected.len() != 16 {
        return Err("Invalid panel context".into());
    }
    take_builtin_context(
        panel_context(app.clone(), window.clone(), None),
        expected,
        id,
        value,
    )
}
fn take_builtin_context(
    current: PanelContext,
    expected: &str,
    id: opensill_core::builtins::Id,
    value: &str,
) -> Result<ContextData, String> {
    if !current.interactive || !current.profile.show_context || current.context_stamp != expected {
        return Err("Context changed; refresh the panel and choose the action again.".into());
    }
    let data = current.context.ok_or("Context unavailable")?;
    if !data.builtins.iter().any(|a| a.id == id && a.value == value) {
        return Err("Built-in action is no longer available for this context".into());
    }
    Ok(data)
}

/// Reject a displayed action if its content, target, source or policy changed
/// while the user was moving the pointer or while the webview was suspended.
#[tauri::command]
pub fn validate_panel_context(
    app: AppHandle,
    window: WebviewWindow,
    expected: String,
) -> Result<Option<crate::clipboard::Version>, String> {
    if !window.label().starts_with("panel-") || expected.len() != 16 {
        return Err("Invalid panel context".into());
    }
    let before = crate::clipboard::version();
    let current = panel_context(app, window, Some(expected.clone()));
    if current.interactive
        && current.profile.show_context
        && current.context_stamp == expected
        && current.context.is_none()
    {
        // This is a conservative output baseline, not a permission token.
        // If the clipboard changes during validation, do not auto-copy a later result.
        Ok(before.filter(|v| crate::clipboard::version().as_ref() == Some(v)))
    } else {
        Err("Context changed; refresh the panel and choose the action again.".into())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn publication_rejects_changed_copy_or_selection_without_epoch_change() {
        let mut reviewed = Snapshot::empty(crate::clipboard::CaptureStatus::Ready);
        reviewed.text = "reviewed".into();
        reviewed.sequence = Some(42);
        assert!(snapshot_still_current(true, &reviewed, || reviewed.clone()));
        let mut changed = reviewed.clone();
        changed.sequence = Some(43);
        assert!(!snapshot_still_current(true, &reviewed, || changed));
        let mut selection = reviewed.clone();
        selection.source = opensill_core::actions::InputSource::Selection;
        selection.sequence = None;
        let mut changed = selection.clone();
        changed.text = "new selection".into();
        assert!(!snapshot_still_current(true, &selection, || changed));
        assert!(snapshot_still_current(false, &reviewed, || panic!(
            "hidden context must not read capture"
        )));
    }

    #[test]
    fn custom_action_requires_current_visible_context_and_matching_key() {
        fn context(show: bool) -> PanelContext {
            PanelContext {
                context_stamp: "1234567890abcdef".into(),
                interactive: true,
                context: Some(ContextData {
                    snapshot: Snapshot::empty(crate::clipboard::CaptureStatus::Waiting),
                    view: SnapshotView::new(
                        &Snapshot::empty(crate::clipboard::CaptureStatus::Waiting),
                        false,
                    ),
                    executable: String::new(),
                    target_token: None,
                    actions: vec![Available {
                        key: "custom:one".into(),
                        name: "One".into(),
                    }],
                    builtins: vec![],
                    call_control: None,
                    quick_apps: vec![],
                }),
                profile: opensill_core::settings::Profile {
                    show_context: show,
                    ..Default::default()
                },
                clipboard_enabled: true,
                selection_enabled: true,
                selection_status: "waiting",
                history_enabled: false,
                prefer_selection: true,
                media: Default::default(),
                call_timer: None,
                metrics: None,
                countdown: None,
            }
        }
        let stamp = "1234567890abcdef";
        assert!(take_action_context(context(true), stamp, "custom:one").is_ok());
        assert!(take_action_context(context(false), stamp, "custom:one").is_err());
        let mut collapsed = context(true);
        collapsed.interactive = false;
        assert!(take_action_context(collapsed, stamp, "custom:one").is_err());
        assert!(take_action_context(context(true), "0000000000000000", "custom:one").is_err());
        assert!(take_action_context(context(true), stamp, "custom:other").is_err());
    }
    #[test]
    fn builtin_action_requires_current_exact_plan() {
        use opensill_core::builtins::{Group, Id, Item};
        fn context() -> PanelContext {
            PanelContext {
                context_stamp: "1234567890abcdef".into(),
                interactive: true,
                context: Some(ContextData {
                    snapshot: Snapshot::empty(crate::clipboard::CaptureStatus::Waiting),
                    view: SnapshotView::new(
                        &Snapshot::empty(crate::clipboard::CaptureStatus::Waiting),
                        false,
                    ),
                    executable: String::new(),
                    target_token: None,
                    actions: vec![],
                    builtins: vec![Item {
                        id: Id::Shorten,
                        group: Group::Links,
                        label: "Shorten".into(),
                        value: "v.gd".into(),
                    }],
                    call_control: None,
                    quick_apps: vec![],
                }),
                profile: opensill_core::settings::Profile {
                    show_context: true,
                    ..Default::default()
                },
                clipboard_enabled: true,
                selection_enabled: true,
                selection_status: "waiting",
                history_enabled: false,
                prefer_selection: true,
                media: Default::default(),
                call_timer: None,
                metrics: None,
                countdown: None,
            }
        }
        let stamp = "1234567890abcdef";
        assert!(take_builtin_context(context(), stamp, Id::Shorten, "v.gd").is_ok());
        assert!(take_builtin_context(context(), stamp, Id::Shorten, "is.gd").is_err());
        assert!(take_builtin_context(context(), stamp, Id::Copy, "v.gd").is_err());
        assert!(take_builtin_context(context(), "0000000000000000", Id::Shorten, "v.gd").is_err());
        let mut hidden = context();
        hidden.profile.show_context = false;
        assert!(take_builtin_context(hidden, stamp, Id::Shorten, "v.gd").is_err());
        let mut revoked = context();
        revoked.revoke();
        assert!(
            !revoked.interactive
                && revoked.context.is_none()
                && !revoked.profile.show_context
                && revoked.context_stamp.is_empty()
        );
        assert!(take_builtin_context(revoked, stamp, Id::Shorten, "v.gd").is_err());
    }
    #[test]
    fn panel_serialization_never_contains_full_text_or_paths() {
        let snapshot = Snapshot {
            text: "private selection with full secret".into(),
            kind: opensill_core::ContextKind::Text,
            status: crate::clipboard::CaptureStatus::Ready,
            source: opensill_core::actions::InputSource::Selection,
            files: vec!["C:/private.txt".into()],
            image_available: false,
            sequence: None,
            capture_owner: None,
        };
        let view = SnapshotView::new(&snapshot, false);
        let mut data = ContextData {
            snapshot,
            view,
            executable: String::new(),
            target_token: None,
            actions: vec![],
            builtins: vec![],
            call_control: None,
            quick_apps: vec![],
        };
        let hidden = serde_json::to_value(&data).unwrap();
        assert_eq!(
            hidden.pointer("/snapshot/preview"),
            Some(&serde_json::Value::Null)
        );
        assert!(hidden.pointer("/snapshot/text").is_none());
        assert!(hidden.pointer("/snapshot/files").is_none());
        assert_eq!(
            hidden
                .pointer("/snapshot/has_files")
                .and_then(serde_json::Value::as_bool),
            Some(true)
        );
        assert!(!hidden.to_string().contains("private"));
        data.view = SnapshotView::new(&data.snapshot, true);
        let files = serde_json::to_value(&data).unwrap();
        assert_eq!(
            files
                .pointer("/snapshot/preview")
                .and_then(serde_json::Value::as_str),
            Some("1 file(s)")
        );
        assert!(!files.to_string().contains("private"));
        data.snapshot.files.clear();
        data.snapshot.text = format!("{} secret tail", "漢".repeat(100));
        data.view = SnapshotView::new(&data.snapshot, true);
        let visible = serde_json::to_value(&data).unwrap();
        assert_eq!(
            visible
                .pointer("/snapshot/preview")
                .unwrap()
                .as_str()
                .unwrap(),
            format!("{}…", "漢".repeat(100))
        );
        assert!(!visible.to_string().contains("secret tail"));
        assert!(!visible.to_string().contains("private.txt"));
    }
    #[test]
    fn preview_is_bounded_sanitized_and_uses_generic_file_and_image_labels() {
        assert_eq!(
            bounded_preview("  hello\r\n  world\t! \u{202e}\0"),
            "hello world !"
        );
        assert_eq!(bounded_preview(&"x".repeat(100)), "x".repeat(100));
        assert_eq!(
            bounded_preview(&format!("{}  y", "x".repeat(99))),
            format!("{}…", "x".repeat(99))
        );
        let mut snapshot = Snapshot::empty(crate::clipboard::CaptureStatus::Ready);
        snapshot.files = vec!["C:/secret.txt".into()];
        snapshot.text = "C:/secret.txt".into();
        assert_eq!(
            SnapshotView::new(&snapshot, true).preview.as_deref(),
            Some("1 file(s)")
        );
        snapshot.files.clear();
        snapshot.text.clear();
        snapshot.image_available = true;
        assert_eq!(
            SnapshotView::new(&snapshot, true).preview.as_deref(),
            Some("Clipboard image")
        );
        assert!(SnapshotView::new(&snapshot, false).preview.is_none());
    }
    #[test]
    fn frozen_selection_requires_same_focused_panel_and_current_slot() {
        let old = Frozen {
            panel: "panel-a".into(),
            target: 1,
            pid: 2,
            selection_epoch: 3,
            policy: 4,
            selection: None,
        };
        assert!(frozen_matches(true, "panel-a", Some(&old), &old));
        assert!(!frozen_matches(false, "panel-a", Some(&old), &old));
        assert!(!frozen_matches(true, "panel-b", Some(&old), &old));
        assert!(!frozen_matches(true, "panel-a", None, &old));
        let next = Frozen {
            selection_epoch: 5,
            ..old.clone()
        };
        assert!(!frozen_matches(true, "panel-a", Some(&next), &old));
    }
    #[test]
    fn identity_token_includes_the_validated_process() {
        assert_eq!(identity_token(16, 32), "10:20");
        assert_ne!(identity_token(16, 32), identity_token(16, 33));
        assert_ne!(identity_token(16, 32), identity_token(17, 32));
    }
    #[test]
    fn hybrid_context_requires_focused_display_or_its_own_frozen_target() {
        use opensill_core::settings::Mode;
        assert!(!context_on_display(Mode::Hybrid, false, false));
        assert!(context_on_display(Mode::Hybrid, true, false));
        assert!(context_on_display(Mode::Hybrid, false, true));
        for mode in [Mode::Mirrored, Mode::Independent, Mode::FollowFocus] {
            assert!(context_on_display(mode, false, false));
        }
    }
    #[test]
    fn publication_requires_consistent_settings_capture_topology_and_target() {
        let expected = (1, 2, 3, 4);
        assert!(publication_current(expected, expected, true, true));
        for actual in [(2, 2, 3, 4), (1, 3, 3, 4), (1, 2, 4, 4), (1, 2, 3, 5)] {
            assert!(!publication_current(expected, actual, true, true));
        }
        assert!(!publication_current(expected, expected, false, true));
        assert!(!publication_current(expected, expected, true, false));
    }
    #[test]
    fn stamp_changes_with_target_and_settings() {
        let s = Snapshot::empty(crate::clipboard::CaptureStatus::Waiting);
        let a = stamp(
            &s,
            "notepad.exe",
            Some("1:2"),
            1,
            true,
            true,
            "panel-a",
            (1, 2, 3),
        );
        assert_eq!(
            a,
            stamp(
                &s,
                "notepad.exe",
                Some("1:2"),
                1,
                true,
                true,
                "panel-a",
                (1, 2, 3)
            )
        );
        assert_ne!(
            a,
            stamp(
                &s,
                "notepad.exe",
                Some("2:2"),
                1,
                true,
                true,
                "panel-a",
                (1, 2, 3)
            )
        );
        assert_ne!(
            a,
            stamp(
                &s,
                "notepad.exe",
                Some("1:2"),
                2,
                true,
                true,
                "panel-a",
                (1, 2, 3)
            )
        );
        assert_ne!(
            a,
            stamp(
                &s,
                "notepad.exe",
                Some("1:2"),
                1,
                false,
                true,
                "panel-a",
                (1, 2, 3)
            )
        );
        assert_ne!(
            a,
            stamp(
                &s,
                "notepad.exe",
                Some("1:2"),
                1,
                true,
                false,
                "panel-a",
                (1, 2, 3)
            )
        );
        assert_ne!(
            a,
            stamp(
                &s,
                "notepad.exe",
                Some("1:2"),
                1,
                true,
                true,
                "panel-b",
                (1, 2, 3)
            )
        );
        for epochs in [(2, 2, 3), (1, 3, 3), (1, 2, 4)] {
            assert_ne!(
                a,
                stamp(
                    &s,
                    "notepad.exe",
                    Some("1:2"),
                    1,
                    true,
                    true,
                    "panel-a",
                    epochs
                )
            );
        }
    }
}

#[cfg(test)]
mod frozen_privacy_tests {
    use super::*;
    #[test]
    fn discarding_frozen_selection_retains_target_identity_only() {
        let snapshot = Snapshot {
            text: "private".into(),
            kind: opensill_core::ContextKind::Text,
            status: crate::clipboard::CaptureStatus::Ready,
            source: opensill_core::actions::InputSource::Selection,
            files: vec![],
            image_available: false,
            sequence: None,
            capture_owner: None,
        };
        let state = KeyboardContext(Mutex::new(Some(Frozen {
            panel: "panel-a".into(),
            target: 1,
            pid: 2,
            selection_epoch: 3,
            policy: 4,
            selection: Some(snapshot),
        })));
        state.discard_selection();
        state.discard_selection();
        let guard = state.0.lock().unwrap();
        let value = guard.as_ref().unwrap();
        assert!(value.selection.is_none());
        assert_eq!((value.target, value.pid), (1, 2));
        assert_eq!(value.panel, "panel-a");
    }
}
