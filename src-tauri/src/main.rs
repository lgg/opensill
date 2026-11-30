#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod clipboard;
mod displays;
use opensill_core::{safe_http_url, translation_url, transform};
use tauri::Manager;

#[tauri::command]
fn read_context(state: tauri::State<'_, clipboard::ClipboardState>) -> clipboard::Snapshot {
    state.snapshot()
}
#[tauri::command]
fn refresh_context(state: tauri::State<'_, clipboard::ClipboardState>) { state.refresh(); }
#[tauri::command]
fn clipboard_enabled(state: tauri::State<'_, clipboard::ClipboardState>) -> bool { state.enabled() }
#[tauri::command]
fn set_clipboard_enabled(state: tauri::State<'_, clipboard::ClipboardState>, enabled: bool) {
    state.set_enabled(enabled);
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
fn make_qr(text: String) -> Result<String, String> {
    opensill_core::qr_svg(&text)
}

#[allow(dead_code)]
fn terminal(text: String, confirmed: bool) -> Result<(), String> {
    if !confirmed { return Err("Explicit confirmation required".into()); }
    let payload = opensill_core::powershell_payload(&text)?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let root = std::env::var_os("SystemRoot").ok_or("SystemRoot unavailable")?;
        let exe = std::path::PathBuf::from(root).join("System32/WindowsPowerShell/v1.0/powershell.exe");
        std::process::Command::new(exe)
            .args(["-NoLogo", "-NoProfile", "-NoExit", "-EncodedCommand", &payload])
            .creation_flags(0x00000010) // CREATE_NEW_CONSOLE
            .spawn().map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(not(windows))]
    { let _ = payload; Err("Windows adapter only".into()) }
}

#[tauri::command]
fn media_key(action: String) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP, KEYEVENTF_EXTENDEDKEY, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PREV_TRACK, VK_VOLUME_MUTE, VK_VOLUME_UP, VK_VOLUME_DOWN};
        let key = match action.as_str() {
            "play_pause" => VK_MEDIA_PLAY_PAUSE, "next" => VK_MEDIA_NEXT_TRACK, "previous" => VK_MEDIA_PREV_TRACK,
            "mute" => VK_VOLUME_MUTE, "volume_up" => VK_VOLUME_UP, "volume_down" => VK_VOLUME_DOWN,
            _ => return Err("Unknown media action".into())
        };
        // Only fixed media/volume keys; no arbitrary keyboard injection.
        unsafe {
            keybd_event(key as u8, 0, KEYEVENTF_EXTENDEDKEY, 0);
            keybd_event(key as u8, 0, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP, 0);
        }
        Ok(())
    }
    #[cfg(not(windows))]
    { let _ = action; Err("Windows adapter only".into()) }
}

#[tauri::command]
fn quit(app: tauri::AppHandle) { app.exit(0); }

fn main() {
    tauri::Builder::default()
        .manage(clipboard::ClipboardState::default())
        .invoke_handler(tauri::generate_handler![read_context, refresh_context, clipboard_enabled, set_clipboard_enabled, open_link, translate, open_folder, transform_text, copy_text, make_qr, media_key, quit])
        .setup(|app| {
            displays::reconcile(app.handle())?;
            displays::start(app.handle().clone());
            app.state::<clipboard::ClipboardState>().start();
            Ok(())
        }).run(tauri::generate_context!()).expect("OpenSill startup failed");
}
