//! Local troubleshooting report. Never include captured content, paths, credentials,
//! monitor identifiers, or raw native errors (which may contain identifying information).
use serde::Serialize;
use tauri::{AppHandle, Manager};
#[derive(Serialize)]
pub struct Monitor {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    work_x: i32,
    work_y: i32,
    work_width: u32,
    work_height: u32,
    scale: f64,
    focused: bool,
    status: String,
}
#[derive(Serialize)]
pub struct Report {
    version: &'static str,
    platform: &'static str,
    monitors: Vec<Monitor>,
    settings_available: bool,
    clipboard: crate::clipboard::CaptureDiagnostics,
    selection_enabled: bool,
    selection_status: &'static str,
    history_enabled: bool,
    history_available: bool,
    metrics: Option<crate::desktop::Metrics>,
}
#[tauri::command]
pub fn diagnostics(app: AppHandle, window: tauri::WebviewWindow) -> Result<Report, String> {
    crate::require_utility_label(window.label(), "utility-settings")?;
    crate::require_current_window(&app, &window)?;
    let selection = app.state::<crate::selection::SelectionState>();
    let monitors = app
        .state::<crate::displays::DisplayState>()
        .list()
        .into_iter()
        .map(|d| Monitor {
            x: d.x,
            y: d.y,
            width: d.width,
            height: d.height,
            work_x: d.work_x,
            work_y: d.work_y,
            work_width: d.work_width,
            work_height: d.work_height,
            scale: d.scale,
            focused: d.focused,
            status: d.panel_status.diagnostic_label().into(),
        })
        .collect();
    Ok(Report {
        version: env!("CARGO_PKG_VERSION"),
        platform: std::env::consts::OS,
        monitors,
        settings_available: app
            .state::<crate::settings::Preferences>()
            .persistence_available(),
        clipboard: app.state::<crate::clipboard::ClipboardState>().diagnostics(
            app.state::<crate::settings::Preferences>()
                .shared()
                .0
                .capture_policy(),
        ),
        selection_enabled: selection.enabled(),
        selection_status: selection.status(),
        history_enabled: app.state::<crate::history::History>().enabled(),
        history_available: app.state::<crate::history::History>().available(),
        metrics: app.state::<crate::desktop::Desktop>().metrics(),
    })
}
