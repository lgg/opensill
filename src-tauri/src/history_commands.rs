//! IPC boundary for the local and Windows clipboard history utilities.
use crate::{
    clipboard_formats, clipboard_write, history, input, panel_context, require_current_window,
    require_utility, require_utility_label, settings, system_clipboard, utility, winrt_worker,
};
use tauri::Manager;

#[tauri::command]
pub async fn show_history(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    panel_context::require_desktop_or_widget(&app, &window, |p| p.show_clipboard)?;
    utility::show(
        &app,
        utility::anchor(&app, Some(&window)),
        "utility-history",
        "history.html",
        "OpenSill — Clipboard",
        470.,
        520.,
        false,
    )
}
#[tauri::command]
pub fn history_enabled(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, history::History>,
) -> Result<bool, String> {
    require_utility_label(window.label(), "utility-history")?;
    require_current_window(&app, &window)?;
    Ok(state.enabled())
}
#[tauri::command]
pub fn history_available(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, history::History>,
) -> Result<bool, String> {
    require_utility_label(window.label(), "utility-history")?;
    require_current_window(&app, &window)?;
    Ok(state.available())
}
#[tauri::command]
pub async fn set_history_enabled(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, history::History>,
    enabled: bool,
) -> Result<(), String> {
    require_utility_label(window.label(), "utility-history")?;
    let h = state.inner().clone();
    // Opt-out must remain effective even if the user closes the window.
    if enabled {
        require_utility(&app, &window, "utility-history")?;
    }
    tauri::async_runtime::spawn_blocking(move || {
        h.set_enabled_checked(enabled, || {
            require_utility(&app, &window, "utility-history")
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub fn history_policy(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, history::History>,
) -> Result<opensill_core::settings::HistoryPolicy, String> {
    require_utility_label(window.label(), "utility-history")?;
    require_current_window(&app, &window)?;
    Ok(state.policy())
}
#[derive(Default)]
pub(crate) struct HistoryPolicySave(utility::Busy);
#[tauri::command]
pub async fn save_history_policy(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    policy: opensill_core::settings::HistoryPolicy,
) -> Result<(), String> {
    require_utility(&app, &window, "utility-history")?;
    policy.validate()?;
    if !app.state::<history::History>().available() {
        return Err(
            "History storage unavailable; repair settings/data directory and restart".into(),
        );
    }
    let lease = app.state::<HistoryPolicySave>().0.acquire()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        require_utility(&app, &window, "utility-history")?;
        app.state::<settings::Preferences>().try_update_checked(
            |s| {
                s.history_policy = policy;
                Ok(())
            },
            || require_utility(&app, &window, "utility-history"),
        )?;
        app.state::<history::History>()
            .apply_policy(policy)
            .map_err(|e| {
                format!(
                    "Retention settings saved, but cleanup failed: {e}. Retry to apply the limits."
                )
            })
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub fn history_revision(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, history::History>,
) -> Result<String, String> {
    require_utility_label(window.label(), "utility-history")?;
    require_current_window(&app, &window)?;
    Ok(state.revision().to_string())
}
#[tauri::command]
pub async fn history_entries(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, history::History>,
) -> Result<Vec<history::Entry>, String> {
    require_utility(&app, &window, "utility-history")?;
    let h = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_utility(&app, &window, "utility-history")?;
        let entries = h.entries()?;
        require_utility(&app, &window, "utility-history")?;
        Ok(entries)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn history_search(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, history::History>,
    query: String,
) -> Result<Vec<history::Entry>, String> {
    require_utility(&app, &window, "utility-history")?;
    let h = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_utility(&app, &window, "utility-history")?;
        let entries =
            h.search_checked(&query, || require_utility(&app, &window, "utility-history"))?;
        require_utility(&app, &window, "utility-history")?;
        Ok(entries)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn history_copy(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, history::History>,
    id: i64,
    mode: Option<clipboard_formats::CopyMode>,
) -> Result<(), String> {
    require_utility(&app, &window, "utility-history")?;
    let h = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_utility(&app, &window, "utility-history")?;
        let bundle = h.get(id)?.copy_variant(mode.unwrap_or_default())?;
        h.check_restore(id)?;
        require_utility(&app, &window, "utility-history")?;
        clipboard_write::bundle_checked(bundle, || {
            require_utility(&app, &window, "utility-history").is_err()
                || h.check_restore(id).is_err()
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn history_detail(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, history::History>,
    id: i64,
) -> Result<clipboard_formats::Detail, String> {
    require_utility(&app, &window, "utility-history")?;
    let h = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_utility(&app, &window, "utility-history")?;
        let detail = h.get(id)?.detail();
        h.check_restore(id)?;
        require_utility(&app, &window, "utility-history")?;
        Ok(detail)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn history_remove(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, history::History>,
    id: i64,
) -> Result<(), String> {
    require_utility(&app, &window, "utility-history")?;
    let h = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        h.remove_checked(id, || require_utility(&app, &window, "utility-history"))
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn history_clear(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, history::History>,
) -> Result<(), String> {
    require_utility(&app, &window, "utility-history")?;
    let h = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        h.clear_checked(|| require_utility(&app, &window, "utility-history"))
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub fn system_history(app: tauri::AppHandle, window: tauri::WebviewWindow) -> Result<(), String> {
    panel_context::require_widget(&app, &window, |p| p.show_windows_history)?;
    input::send_checked(&[0x5b, 0x56], || {
        panel_context::require_widget(&app, &window, |p| p.show_windows_history).is_ok()
    })
}

#[tauri::command]
pub async fn native_history_entries(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<system_clipboard::PreviewView, String> {
    require_utility(&app, &window, "utility-history")?;
    let revision = app.state::<system_clipboard::PreviewState>().begin()?;
    tauri::async_runtime::spawn_blocking(move || {
        require_utility(&app, &window, "utility-history")?;
        let items = winrt_worker::Worker::default().history()?;
        require_utility(&app, &window, "utility-history")?;
        app.state::<system_clipboard::PreviewState>()
            .publish(revision, items)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub fn native_history_hide(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, system_clipboard::PreviewState>,
    token: String,
) -> Result<bool, String> {
    require_utility_label(window.label(), "utility-history")?;
    require_current_window(&app, &window)?;
    Ok(state.revoke(&token))
}
#[tauri::command]
pub async fn native_history_restore(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    id: String,
    token: String,
) -> Result<(), String> {
    require_utility(&app, &window, "utility-history")?;
    tauri::async_runtime::spawn_blocking(move || {
        require_utility(&app, &window, "utility-history")?;
        let state = app.state::<system_clipboard::PreviewState>();
        state.check(&token, &id)?;
        require_utility(&app, &window, "utility-history")?;
        let result = clipboard_write::native_history_checked(&id, || {
            require_utility(&app, &window, "utility-history").is_err()
                || state.check(&token, &id).is_err()
        });
        if result.is_err() {
            state.revoke(&token);
        }
        result
    })
    .await
    .map_err(|e| e.to_string())?
}
