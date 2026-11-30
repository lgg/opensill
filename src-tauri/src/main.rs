#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use opensill_core::{classify, panel_rect, safe_http_url, translation_url, transform, ContextKind, Rect};
use serde::Serialize;
use tauri::{Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

#[derive(Serialize)]
struct Snapshot { text: String, kind: ContextKind }

#[tauri::command]
async fn read_context() -> Result<Snapshot, String> {
    // On-demand read, not a history engine. No clipboard write during capture.
    tauri::async_runtime::spawn_blocking(|| {
        let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
        let text = clipboard.get_text().map_err(|e| e.to_string())?;
        if text.len() > 256 * 1024 { return Err("Clipboard text too large".into()); }
        Ok(Snapshot { kind: classify(&text), text })
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn open_link(text: String) -> Result<(), String> {
    open::that_detached(safe_http_url(&text)?).map_err(|e| e.to_string())
}
#[tauri::command]
fn translate(text: String, target: String) -> Result<(), String> {
    open::that_detached(translation_url(&text, &target)?).map_err(|e| e.to_string())
}
#[tauri::command]
fn open_folder(text: String) -> Result<(), String> {
    let p = std::path::Path::new(text.trim());
    if !p.is_absolute() || text.trim().starts_with("\\\\") { return Err("Only local absolute paths are supported in this prototype".into()); }
    // Open a directory or its containing directory, never execute a selected file.
    let dir = if p.is_dir() { p } else if p.is_file() { p.parent().ok_or("No parent directory")? } else { return Err("Path not found".into()); };
    open::that_detached(dir).map_err(|e| e.to_string())
}
#[tauri::command]
fn transform_text(text: String, action: String) -> Result<String, String> {
    transform(&text, &action)
}
#[tauri::command]
async fn copy_text(text: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).map_err(|e| e.to_string())
    }).await.map_err(|e| e.to_string())?
}
#[tauri::command]
fn quit(app: tauri::AppHandle) { app.exit(0); }

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![read_context, open_link, translate, open_folder, transform_text, copy_text, quit])
        .setup(|app| {
            for (i, monitor) in app.available_monitors()?.iter().enumerate() {
                let area = monitor.work_area();
                let Some(r) = panel_rect(Rect{x:area.position.x,y:area.position.y,width:area.size.width,height:area.size.height},monitor.scale_factor(),92) else { continue; };
                let panel = WebviewWindowBuilder::new(app, format!("panel-{i}"), WebviewUrl::App("index.html".into()))
                    .title("OpenSill").decorations(false).resizable(false).skip_taskbar(true)
                    .always_on_top(true).focused(false).visible(false).transparent(true).build()?;
                panel.set_position(PhysicalPosition::new(r.x,r.y))?;
                panel.set_size(PhysicalSize::new(r.width,r.height))?;
                panel.show()?;
            }
            Ok(())
        }).run(tauri::generate_context!()).expect("OpenSill startup failed");
}
