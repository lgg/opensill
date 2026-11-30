#![recursion_limit = "512"]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod clipboard;
mod clipboard_worker;
mod worker_ipc;
mod selection_worker;
mod clipboard_formats;
mod clipboard_write;
mod clipboard_listener;
mod displays;
mod display_listener;
mod appbar;
mod tray;
mod selection;
mod history;
mod audio;
mod timer;
mod settings;
mod files;
mod ai;
mod actions;
mod plugin_rpc;
mod plugin_job;
mod foreground;
mod panel_context;
mod winrt;
mod winrt_worker;
mod system_clipboard;
mod media_state;
mod desktop;
mod diagnostics;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
use std::sync::{Mutex, atomic::{AtomicBool, Ordering}};
use opensill_core::{safe_http_url, translation_url, transform};
use tauri::Manager;
use tauri_plugin_global_shortcut::{GlobalShortcutExt,ShortcutState};

#[tauri::command]
fn read_context(state: tauri::State<'_, clipboard::ClipboardState>, selected: tauri::State<'_, selection::SelectionState>, prefer_selection: bool) -> clipboard::Snapshot {
    if prefer_selection {
        if let Some(value) = selected.snapshot() { return value; }
    }
    state.current()
}
#[tauri::command]
fn selection_enabled(state: tauri::State<'_, selection::SelectionState>) -> bool { state.enabled() }
#[tauri::command]
fn set_selection_enabled(state: tauri::State<'_, selection::SelectionState>, enabled: bool) { state.set_enabled(enabled); }

#[tauri::command]
fn refresh_context(state: tauri::State<'_, clipboard::ClipboardState>) { state.refresh(); }
#[tauri::command]
fn clipboard_enabled(state: tauri::State<'_, clipboard::ClipboardState>) -> bool { state.enabled() }
#[tauri::command]
fn set_clipboard_enabled(state: tauri::State<'_, clipboard::ClipboardState>,history:tauri::State<'_,history::History>, enabled: bool) {
    if !enabled{history.cancel_pending();}
    state.set_enabled(enabled);
}

#[tauri::command]
fn open_link(text: String, prefs:tauri::State<'_,settings::Preferences>) -> Result<(), String> {
    open_browser(safe_http_url(&text)?, &prefs.get().browser)
}
fn open_browser(url:String,browser:&str)->Result<(),String>{
    if browser.trim().is_empty(){return open::that_detached(url).map_err(|e|e.to_string());}
    let path=std::path::Path::new(browser);
    if !path.is_absolute() || !path.is_file() || !path.extension().is_some_and(|e|e.eq_ignore_ascii_case("exe")){return Err("Browser must be an existing absolute .exe path".into());}
    std::process::Command::new(path).arg(url).spawn().map(|_|()).map_err(|e|e.to_string())
}
#[tauri::command]
fn translate(text: String, target: String,prefs:tauri::State<'_,settings::Preferences>) -> Result<(), String> {
    open_browser(translation_url(&text,&target)?,&prefs.get().browser)
}
#[tauri::command]
fn open_folder(text: String) -> Result<(), String> {
    let text=opensill_core::unquote_path(&text);
    let p = std::path::Path::new(text);
    if !p.is_absolute() || text.starts_with("\\\\") { return Err("Only local absolute paths are supported in this prototype".into()); }
    // Open a directory or its containing directory, never execute a selected file.
    let dir = if p.is_dir() { p } else if p.is_file() { p.parent().ok_or("No parent directory")? } else { return Err("Path not found".into()); };
    open::that_detached(dir).map_err(|e| e.to_string())
}
fn existing_local_path(text:&str)->Result<std::path::PathBuf,String>{
    let text=opensill_core::unquote_path(text);
    let path=std::path::PathBuf::from(text);
    if !path.is_absolute()||text.starts_with("\\\\")||!path.exists(){return Err("Choose an existing local absolute path".into());}
    Ok(path)
}
#[tauri::command]
fn reveal_path(text:String)->Result<(),String>{
    let path=existing_local_path(&text)?;
    if path.is_dir(){return open::that_detached(path).map_err(|e|e.to_string());}
    #[cfg(windows)]{
        let root=std::env::var_os("SystemRoot").ok_or("SystemRoot unavailable")?;
        std::process::Command::new(std::path::PathBuf::from(root).join("explorer.exe")).arg("/select,").arg(path).spawn().map(|_|()).map_err(|e|e.to_string())
    }
    #[cfg(not(windows))]{open::that_detached(path.parent().ok_or("No parent directory")?).map_err(|e|e.to_string())}
}
#[tauri::command]
async fn open_document(app:tauri::AppHandle,text:String)->Result<(),String>{
    tauri::async_runtime::spawn_blocking(move||{
        let path=existing_local_path(&text)?;
        if !path.is_file(){return Err("Not a file".into());}
        // Never use the shell to launch unknown types, executables, scripts or shortcuts.
        let allowed=["txt","md","log","json","csv","pdf","png","jpg","jpeg","webp","bmp","gif","tif","tiff","mp3","wav","flac","mp4","mkv","docx","xlsx","pptx"];
        if !path.extension().is_some_and(|v|allowed.iter().any(|e|v.eq_ignore_ascii_case(e))){return Err("Use Reveal in Explorer for this file type".into());}
        if !app.dialog().message(format!("Open this file in its default application?\n{}",path.display())).title("OpenSill — open document").buttons(MessageDialogButtons::YesNo).blocking_show(){return Ok(());}
        open::that_detached(path).map_err(|e|e.to_string())
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn terminal_here(text:String)->Result<(),String>{
    let path=existing_local_path(&text)?;
    let cwd=if path.is_dir(){path}else{path.parent().ok_or("No parent directory")?.to_owned()};
    // Start a normal interactive shell, without executing selected content.
    #[cfg(windows)]{
        use std::os::windows::process::CommandExt;
        let root=std::env::var_os("SystemRoot").ok_or("SystemRoot unavailable")?;
        std::process::Command::new(std::path::PathBuf::from(root).join("System32/WindowsPowerShell/v1.0/powershell.exe")).current_dir(cwd).args(["-NoLogo","-NoProfile"]).creation_flags(0x00000010).spawn().map(|_|()).map_err(|e|e.to_string())
    }
    #[cfg(not(windows))]{let _=cwd;Err("Windows adapter only".into())}
}
#[tauri::command]
fn transform_text(text: String, action: String) -> Result<String, String> {
    transform(&text, &action)
}
#[tauri::command]
async fn copy_text(text: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        clipboard_write::text(text)
    }).await.map_err(|e| e.to_string())?
}
#[tauri::command]
fn make_qr(text: String) -> Result<String, String> {
    opensill_core::qr_svg(&text)
}

fn terminal(text: String, cwd: std::path::PathBuf) -> Result<(), String> {
    let payload = opensill_core::powershell_payload(&text)?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let root = std::env::var_os("SystemRoot").ok_or("SystemRoot unavailable")?;
        let exe = std::path::PathBuf::from(root).join("System32/WindowsPowerShell/v1.0/powershell.exe");
        std::process::Command::new(exe)
            .current_dir(cwd)
            .args(["-NoLogo", "-NoProfile", "-NoExit", "-EncodedCommand", &payload])
            .creation_flags(0x00000010) // CREATE_NEW_CONSOLE
            .spawn().map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(not(windows))]
    { let _ = (payload, cwd); Err("Windows adapter only".into()) }
}

#[derive(Default)]
struct DialogBusy(AtomicBool);
#[derive(Default)]
struct Lifecycle{tray_ready:AtomicBool,quitting:AtomicBool}
struct DialogGuard<'a>(&'a AtomicBool);
impl Drop for DialogGuard<'_> { fn drop(&mut self) { self.0.store(false, Ordering::Release); } }

#[tauri::command]
async fn confirm_terminal(app: tauri::AppHandle, text: String,target_token:Option<String>) -> Result<bool, String> {
    // A real native confirmation is mandatory; webview cannot pass a boolean to bypass it.
    if text.trim().is_empty() || text.chars().count() > 500 || text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) {
        return Err("Command preview supports 1–500 characters, without hidden control characters".into());
    }
    let explorer=target_token.as_deref().and_then(|token|panel_context::checked_target(&app,Some(token)).ok()).filter(|h|foreground::window_executable(*h).eq_ignore_ascii_case("explorer.exe"));
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<DialogBusy>();
        if state.0.swap(true, Ordering::AcqRel) { return Err("A confirmation is already open".into()); }
        let _guard = DialogGuard(&state.0);
        let configured=app.state::<settings::Preferences>().get().terminal_directory;
        let cwd=if configured.is_empty(){
            if let Some(hwnd)=explorer{
                let pid=foreground::window_pid(hwnd).ok_or("Explorer window closed")?;
                let folder=files::explorer_folder(hwnd)?;
                if foreground::window_pid(hwnd)!=Some(pid)||panel_context::action_target(&app)!=Some(hwnd){return Err("Explorer context changed; retry".into());}
                match folder{Some(folder)=>folder,None=>app.path().home_dir().map_err(|e|e.to_string())?}
            }else{app.path().home_dir().map_err(|e|e.to_string())?}
        }else{std::path::PathBuf::from(configured)};
        if !cwd.is_absolute() || !cwd.is_dir(){return Err("Terminal directory does not exist".into());}
        let message = format!("PowerShell will execute this exact command. Only continue if you trust it.\n\nWorking directory: {}\n\n{}", cwd.display(), text);
        let yes = app.dialog().message(message).title("OpenSill — execute PowerShell?").buttons(MessageDialogButtons::YesNo).blocking_show();
        if yes { terminal(text,cwd)?; }
        Ok(yes)
    }).await.map_err(|e| e.to_string())?
}

#[derive(Default)]
struct QrPreview(Mutex<Option<String>>);
#[tauri::command]
async fn show_qr(app: tauri::AppHandle, window: tauri::WebviewWindow, text: String) -> Result<(), String> {
    let svg = opensill_core::qr_svg(&text)?;
    let current = window.current_monitor().map_err(|e|e.to_string())?;
    let store = app.state::<QrPreview>();
    *store.0.lock().map_err(|_| "QR state unavailable")? = Some(svg);
    if let Some(w) = app.get_webview_window("utility-qr") {
        w.eval("window.location.reload()").map_err(|e|e.to_string())?;
        w.set_focus().map_err(|e|e.to_string())?;
        return Ok(());
    }
    let w = tauri::WebviewWindowBuilder::new(&app,"utility-qr",tauri::WebviewUrl::App("qr.html".into()))
        .title("OpenSill — QR").inner_size(300.,330.).resizable(true).visible(false).build().map_err(|e|e.to_string())?;
    if let Some(m) = current {
        let area = m.work_area();
        let size = w.outer_size().map_err(|e|e.to_string())?;
        let x = area.position.x.saturating_add((area.size.width.saturating_sub(size.width)/2) as i32);
        let y = area.position.y.saturating_add((area.size.height.saturating_sub(size.height)/2) as i32);
        w.set_position(tauri::PhysicalPosition::new(x,y)).map_err(|e|e.to_string())?;
    }
    w.show().map_err(|e|e.to_string())?;
    w.set_focus().map_err(|e|e.to_string())
}
#[tauri::command]
fn qr_data(state: tauri::State<'_, QrPreview>) -> Result<String,String> {
    state.0.lock().map_err(|_| "QR state unavailable".to_string())?.clone().ok_or("QR unavailable".into())
}

#[tauri::command]
async fn show_history(app: tauri::AppHandle, window: tauri::WebviewWindow) -> Result<(),String> {
    if let Some(w) = app.get_webview_window("utility-history") { return w.set_focus().map_err(|e|e.to_string()); }
    let monitor = window.current_monitor().map_err(|e|e.to_string())?;
    let w = tauri::WebviewWindowBuilder::new(&app,"utility-history",tauri::WebviewUrl::App("history.html".into()))
        .title("OpenSill — Clipboard").inner_size(470.,520.).resizable(true).visible(false).build().map_err(|e|e.to_string())?;
    if let Some(m) = monitor {
        let area=m.work_area();
        let size=w.outer_size().map_err(|e|e.to_string())?;
        w.set_position(tauri::PhysicalPosition::new(
            area.position.x.saturating_add((area.size.width.saturating_sub(size.width)/2) as i32),
            area.position.y.saturating_add((area.size.height.saturating_sub(size.height)/2) as i32)
        )).map_err(|e|e.to_string())?;
    }
    w.show().map_err(|e|e.to_string())?;
    w.set_focus().map_err(|e|e.to_string())
}
#[tauri::command]
fn history_enabled(state: tauri::State<'_, history::History>) -> bool { state.enabled() }
#[tauri::command]
async fn set_history_enabled(state: tauri::State<'_, history::History>, enabled: bool) -> Result<(),String> {
    let h = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || h.set_enabled(enabled)).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn history_entries(state: tauri::State<'_, history::History>) -> Result<Vec<history::Entry>,String> {
    let h=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || h.entries()).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn history_copy(state:tauri::State<'_,history::History>,id:i64)->Result<(),String>{
    let h=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move||clipboard_write::bundle(h.get(id)?)).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn history_detail(state:tauri::State<'_,history::History>,id:i64)->Result<clipboard_formats::Detail,String>{
    let h=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move||Ok(h.get(id)?.detail())).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn history_remove(state: tauri::State<'_, history::History>, id:i64) -> Result<(),String> {
    let h=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || h.remove(id)).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn history_clear(state: tauri::State<'_, history::History>) -> Result<(),String> {
    let h=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || h.clear()).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn system_history() -> Result<(),String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP, VK_LWIN, VK_V};
        unsafe {
            keybd_event(VK_LWIN as u8, 0, 0, 0);
            keybd_event(VK_V as u8, 0, 0, 0);
            keybd_event(VK_V as u8, 0, KEYEVENTF_KEYUP, 0);
            keybd_event(VK_LWIN as u8, 0, KEYEVENTF_KEYUP, 0);
        }
        Ok(())
    }
    #[cfg(not(windows))]
    { Err("Windows adapter only".into()) }
}

#[tauri::command]
async fn microphone(toggle: bool,state:tauri::State<'_,media_state::MediaState>) -> Result<bool,String> {
    if !toggle{return state.get().microphone.ok_or("Microphone unavailable".into());}
    let state=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move ||state.change_mic()).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn speaker_volume(state:tauri::State<'_,media_state::MediaState>,volume:Option<u8>,toggle:Option<bool>)->Result<audio::Speaker,String>{
    if volume.is_none()&&!toggle.unwrap_or(false){return state.get().speaker.ok_or("Speaker unavailable".into());}
    let state=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move||state.change_speaker(volume,toggle.unwrap_or(false))).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn timer_elapsed(state: tauri::State<'_, timer::CallTimer>) -> Option<u64> { state.elapsed() }
#[tauri::command]
fn timer_toggle(state: tauri::State<'_, timer::CallTimer>) -> Option<u64> { state.toggle() }

#[tauri::command]
async fn media_key(action: String,state:tauri::State<'_,media_state::MediaState>) -> Result<(), String> {
    let state=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move||{
        if matches!(action.as_str(),"play_pause"|"next"|"previous"){
            match state.control(&action)?{
                Some(true)=>return Ok(()),
                Some(false)=>return Err("The active media session rejected this action".into()),
                None=>{} // No native session: retain the fixed media-key fallback.
            }
        }
        media_key_fallback(action)
    }).await.map_err(|e|e.to_string())?
}
fn media_key_fallback(action: String) -> Result<(), String> {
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
fn get_settings(state:tauri::State<'_,settings::Preferences>)->opensill_core::settings::Settings{state.get()}
#[tauri::command]
async fn save_settings(app:tauri::AppHandle,value:opensill_core::settings::Settings)->Result<(),String>{
    value.validate()?;
    let clone=app.clone();
    tauri::async_runtime::spawn_blocking(move ||{
        let prefs=clone.state::<settings::Preferences>();
        let old=prefs.get().shortcut;
        let new=value.shortcut.clone();
        if new!=old{register_shortcut(&clone,&new)?;}
        let result=prefs.update(|s|{
            s.mode=value.mode;s.default_profile=value.default_profile;s.profiles=value.profiles;
            s.translation_language=value.translation_language;s.browser=value.browser;s.terminal_directory=value.terminal_directory;s.excluded_apps=value.excluded_apps;s.disabled_builtin_groups=value.disabled_builtin_groups;s.extra_translation_languages=value.extra_translation_languages;s.shortcut=new.clone();
        });
        if result.is_err()&&new!=old{let _=clone.global_shortcut().unregister(new.as_str());}
        if result.is_ok()&&new!=old{let _=clone.global_shortcut().unregister(old.as_str());}
        result
    }).await.map_err(|e|e.to_string())??;
    app.state::<history::History>().cancel_pending();
    app.state::<clipboard::ClipboardState>().refresh();
    app.state::<selection::SelectionState>().invalidate();
    let handle=app.clone();
    app.run_on_main_thread(move ||{if let Err(e)=displays::reconcile(&handle){eprintln!("Settings display update: {e}");}}).map_err(|e|e.to_string())
}
#[tauri::command]
async fn set_panel_source(app:tauri::AppHandle,window:tauri::WebviewWindow,prefer_selection:bool)->Result<(),String>{
    let id=window.label().to_owned();
    if !id.starts_with("panel-"){return Err("Only a panel can change its source".into());}
    tauri::async_runtime::spawn_blocking(move||app.state::<settings::Preferences>().update(|s|s.set_panel_source(&id,prefer_selection))).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn panel_ids(app:tauri::AppHandle)->Vec<String>{app.state::<displays::DisplayState>().list().into_iter().map(|d|d.id).collect()}
#[tauri::command]
fn display_info(state:tauri::State<'_,displays::DisplayState>)->Vec<displays::DisplayInfo>{state.list()}
#[tauri::command]
async fn show_settings(app:tauri::AppHandle)->Result<(),String>{
    if let Some(w)=app.get_webview_window("utility-settings"){w.show().map_err(|e|e.to_string())?;return w.set_focus().map_err(|e|e.to_string());}
    tauri::WebviewWindowBuilder::new(&app,"utility-settings",tauri::WebviewUrl::App("settings.html".into())).title("OpenSill — Settings").inner_size(560.,660.).build().map(|_|()).map_err(|e|e.to_string())
}
#[tauri::command]
fn panel_config(window:tauri::WebviewWindow,state:tauri::State<'_,settings::Preferences>,display:tauri::State<'_,displays::DisplayState>)->(opensill_core::settings::Profile,String){
    let s=state.get();let mut p=s.profile(window.label()).clone();if matches!(s.mode,opensill_core::settings::Mode::Hybrid)&&!display.focused(window.label()){p.show_context=false;}(p,s.translation_language)
}
#[tauri::command]
fn active_application()->String{foreground::executable()}
#[tauri::command]
async fn show_actions(app:tauri::AppHandle)->Result<(),String>{
    if let Some(w)=app.get_webview_window("utility-actions"){return w.set_focus().map_err(|e|e.to_string());}
    tauri::WebviewWindowBuilder::new(&app,"utility-actions",tauri::WebviewUrl::App("actions.html".into())).title("OpenSill — Custom actions").inner_size(620.,700.).build().map(|_|()).map_err(|e|e.to_string())
}
#[tauri::command]
async fn save_extensions(app:tauri::AppHandle,actions:Vec<opensill_core::actions::Rule>,plugins:Vec<opensill_core::actions::Manifest>)->Result<(),String>{
    tauri::async_runtime::spawn_blocking(move||{
        let prefs=app.state::<settings::Preferences>();prefs.update(|s|{s.actions=actions;s.plugins=plugins;})
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn media_info(state:tauri::State<'_,media_state::MediaState>)->Result<winrt::MediaInfo,String>{state.get().media.ok_or("No active media session".into())}
#[tauri::command]
fn system_metrics(state:tauri::State<'_,desktop::Desktop>)->desktop::Metrics{state.metrics()}
#[tauri::command]
async fn quick_launch(app:tauri::AppHandle,id:String)->Result<(),String>{tauri::async_runtime::spawn_blocking(move||desktop::launch_configured(&app,&id)).await.map_err(|e|e.to_string())?}
#[tauri::command]
async fn show_desktop(app:tauri::AppHandle)->Result<(),String>{
    if let Some(w)=app.get_webview_window("utility-desktop"){return w.set_focus().map_err(|e|e.to_string());}
    tauri::WebviewWindowBuilder::new(&app,"utility-desktop",tauri::WebviewUrl::App("desktop.html".into())).title("OpenSill — Desktop").inner_size(450.,560.).build().map(|_|()).map_err(|e|e.to_string())
}
fn register_shortcut(app:&tauri::AppHandle,key:&str)->Result<(),String>{
    app.global_shortcut().on_shortcut(key,|handle,_,event|{
        if event.state==ShortcutState::Pressed{
            let app=handle.clone();let target=app.clone();
            let _=app.run_on_main_thread(move||displays::keyboard_focus(&target));
        }
    }).map_err(|e|e.to_string())
}
#[derive(Default)]
struct ActionResult(Mutex<String>);
#[tauri::command]
fn action_result(state:tauri::State<'_,ActionResult>)->String{state.0.lock().unwrap_or_else(|e|e.into_inner()).clone()}
async fn show_result_window(app:tauri::AppHandle)->Result<(),String>{
    if let Some(w)=app.get_webview_window("utility-result"){w.eval("window.location.reload()").map_err(|e|e.to_string())?;w.show().map_err(|e|e.to_string())?;return w.set_focus().map_err(|e|e.to_string());}
    tauri::WebviewWindowBuilder::new(&app,"utility-result",tauri::WebviewUrl::App("result.html".into())).title("OpenSill — Action result").inner_size(560.,420.).build().map(|_|()).map_err(|e|e.to_string())
}
#[tauri::command]
async fn native_history_entries()->Result<Vec<system_clipboard::Item>,String>{
    tauri::async_runtime::spawn_blocking(||winrt_worker::Worker::default().history()).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn native_history_restore(id:String)->Result<(),String>{
    tauri::async_runtime::spawn_blocking(move||clipboard_write::native_history(&id)).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn shorten_url(app:tauri::AppHandle,text:String)->Result<String,String>{
    let text=safe_http_url(&text)?;
    if text.len()>2000{return Err("URL too long".into());}
    tauri::async_runtime::spawn_blocking(move||{
        use std::{io::Read,time::Duration};
        if !app.dialog().message(format!("Send this URL to the public is.gd shortening service?\n{text}")).title("OpenSill — external URL service").buttons(MessageDialogButtons::YesNo).blocking_show(){return Err("Cancelled".into());}
        let mut url=url::Url::parse("https://is.gd/create.php").map_err(|e|e.to_string())?;
        url.query_pairs_mut().append_pair("format","simple").append_pair("url",&text);
        let client=reqwest::blocking::Client::builder().timeout(Duration::from_secs(15)).redirect(reqwest::redirect::Policy::none()).build().map_err(|_|"HTTP client unavailable")?;
        let response=client.get(url).send().map_err(|_|"Shortening service unavailable")?;
        if !response.status().is_success(){return Err(format!("Shortening service HTTP {}",response.status().as_u16()));}
        let mut bytes=Vec::new();response.take(4097).read_to_end(&mut bytes).map_err(|_|"Cannot read response")?;
        if bytes.len()>4096{return Err("Response too large".into());}
        let value=String::from_utf8(bytes).map_err(|_|"Invalid service response")?;
        let url=safe_http_url(value.trim())?;
        if url::Url::parse(&url).ok().and_then(|u|u.host_str().map(str::to_owned)).as_deref()!=Some("is.gd"){return Err("Unexpected shortener response".into());}
        Ok(url)
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn end_call(app:tauri::AppHandle,executable:String,target_token:String)->Result<bool,String>{
    let control=opensill_core::calls::end_control(&executable).ok_or("No verified default shortcut for this application")?;
    let target=panel_context::checked_target(&app,Some(&target_token))?;
    let pid=foreground::window_pid(target).ok_or("Target window closed")?;
    if !foreground::window_executable(target).eq_ignore_ascii_case(&executable){return Err("Target application changed".into());}
    tauri::async_runtime::spawn_blocking(move||{
        let state=app.state::<DialogBusy>();
        if state.0.swap(true,Ordering::AcqRel){return Err("A confirmation is already open".into());}
        let _guard=DialogGuard(&state.0);
        let question=format!("Send {} to the active {} window?\nThis uses the application's default shortcut. It may end an active call. If you changed the app's shortcuts, cancel.",control.shortcut,executable);
        if !app.dialog().message(question).title(control.name).buttons(MessageDialogButtons::YesNo).blocking_show(){return Ok(false);}
        if foreground::window_pid(target)!=Some(pid)||!foreground::restore_target(target)||!foreground::executable().eq_ignore_ascii_case(&executable){return Err("Target window lost focus; no shortcut sent".into());}
        actions::send_chord(&opensill_core::actions::parse_chord(control.shortcut)?)?;
        Ok(true)
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn call_control(executable:String)->Option<String>{opensill_core::calls::end_control(&executable).map(|c|c.name.to_owned())}
#[tauri::command]
fn countdown_start(state:tauri::State<'_,timer::Countdown>,minutes:u32)->Result<(),String>{state.start(minutes)}
#[tauri::command]
fn countdown_stop(state:tauri::State<'_,timer::Countdown>){state.stop();}
#[tauri::command]
fn countdown_status(state:tauri::State<'_,timer::Countdown>)->timer::CountdownStatus{state.status()}
#[tauri::command]
fn quit(app: tauri::AppHandle) {app.state::<Lifecycle>().quitting.store(true,Ordering::Release);let handle=app.clone();let _=app.run_on_main_thread(move||{appbar::remove_all();handle.exit(0);});}

fn main() {
    // Internal clipboard helper starts before Tauri/WebView2, tray, history or settings.
    if std::env::args_os().nth(1).is_some_and(|v|v=="--opensill-clipboard-worker"){
        std::process::exit(if clipboard_worker::serve().is_ok(){0}else{1});
    }
    if std::env::args_os().nth(1).is_some_and(|v|v=="--opensill-selection-worker"){
        std::process::exit(if selection_worker::serve().is_ok(){0}else{1});
    }
    if std::env::args_os().nth(1).is_some_and(|v|v=="--opensill-clipboard-writer"){
        std::process::exit(if clipboard_write::serve().is_ok(){0}else{1});
    }
    if std::env::args_os().nth(1).is_some_and(|v|v=="--opensill-winrt-worker"){
        std::process::exit(if winrt_worker::serve().is_ok(){0}else{1});
    }
    let app=tauri::Builder::default()
        // Internal native workers have already branched out above.
        // A second interactive launch focuses settings, never executes forwarded arguments.
        .plugin(tauri_plugin_single_instance::init(|app,_args,_cwd|{
            let handle=app.clone();
            tauri::async_runtime::spawn(async move{if let Err(e)=show_settings(handle).await{eprintln!("Second launch: {e}");}});
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(clipboard::ClipboardState::default())
        .manage(selection::SelectionState::default())
        .manage(history::History::default())
        .manage(timer::CallTimer::default())
        .manage(timer::Countdown::default())
        .manage(settings::Preferences::default())
        .manage(files::Files::default())
        .manage(files::SelectedPaths::default())
        .manage(actions::ActionCatalog::default())
        .manage(ai::AiState::default())
        .manage(desktop::Desktop::default())
        .manage(displays::DisplayState::default())
        .manage(panel_context::KeyboardContext::default())
        .manage(media_state::MediaState::default())
        .manage(DialogBusy::default())
        .manage(Lifecycle::default())
        .manage(QrPreview::default())
        .manage(ActionResult::default())
        .invoke_handler(tauri::generate_handler![read_context, panel_context::panel_context, refresh_context, clipboard_enabled, set_clipboard_enabled, selection_enabled, set_selection_enabled, open_link, translate, open_folder, reveal_path, open_document, terminal_here, transform_text, copy_text, make_qr, show_qr, qr_data, confirm_terminal, show_history, history_enabled, set_history_enabled, history_entries, history_copy, history_detail, history_remove, history_clear, system_history, microphone, speaker_volume, timer_elapsed, timer_toggle, media_key, get_settings, save_settings, set_panel_source, panel_ids, display_info, show_settings, panel_config, files::show_files, files::choose_images, files::image_files, files::process_images, ai::show_ai, ai::ai_seed, ai::ai_default_endpoint, ai::ai_store_key, ai::ai_delete_key, ai::ai_run, ai::get_ai_config, ai::save_ai_config, actions::available_actions, actions::run_action, actions::import_manifest, actions::validate_rule, actions::export_manifest, active_application, show_actions, save_extensions, media_info, system_metrics, quick_launch, diagnostics::diagnostics, desktop::quick_apps, desktop::choose_quick_app, desktop::add_quick_app, desktop::remove_quick_app, desktop::move_quick_app, show_desktop, files::recognize_images, files::explorer_images, files::explorer_paths, files::clipboard_paths, files::selected_paths, files::selected_folder, files::context_images, files::save_clipboard_image, files::clipboard_image_tools, action_result, native_history_entries, native_history_restore, shorten_url, end_call, call_control, countdown_start, countdown_stop, countdown_status, quit])
        .on_window_event(|window,event|{
            if window.label().starts_with("panel-")&&matches!(event,tauri::WindowEvent::Focused(false)){window.state::<panel_context::KeyboardContext>().clear(window.label());let _=window.set_focusable(false);}
            if matches!(event,tauri::WindowEvent::Destroyed){
                let app=window.app_handle();
                match window.label(){
                    "utility-ai"=>app.state::<ai::AiState>().clear(),
                    "utility-files"=>app.state::<files::Files>().clear(),
                    "utility-paths"=>app.state::<files::SelectedPaths>().clear(),
                    "utility-qr"=>*app.state::<QrPreview>().0.lock().unwrap_or_else(|e|e.into_inner())=None,
                    "utility-result"=>app.state::<ActionResult>().0.lock().unwrap_or_else(|e|e.into_inner()).clear(),
                    _=>{}
                }
            }
        })
        .setup(|app| {
            if let Ok(dir)=app.path().app_local_data_dir(){if let Err(e)=app.state::<settings::Preferences>().init(dir){eprintln!("Settings load: {e}");}}
            let shortcut=app.state::<settings::Preferences>().get().shortcut;
            let handle=app.handle().clone();
            std::thread::spawn(move||{if let Err(e)=register_shortcut(&handle,&shortcut){eprintln!("Global shortcut: {e}");}});
            match tray::install(app.handle()){Ok(())=>app.state::<Lifecycle>().tray_ready.store(cfg!(windows),Ordering::Release),Err(e)=>eprintln!("Tray unavailable: {e}")};
            displays::reconcile(app.handle())?;
            if app.state::<displays::DisplayState>().list().is_empty(){
                let handle=app.handle().clone();
                tauri::async_runtime::spawn(async move{let _=show_settings(handle).await;});
            }
            displays::start(app.handle().clone());
            let history = app.state::<history::History>();
            if let Ok(dir) = app.path().app_local_data_dir() {
                if let Err(e) = history.init(dir) { eprintln!("History initialization failed: {e}"); }
            }
            history.start_maintenance();
            app.state::<clipboard::ClipboardState>().start(history.inner().clone(),app.handle().clone());
            app.state::<selection::SelectionState>().start(app.handle().clone());
            app.state::<desktop::Desktop>().start();
            timer::Countdown::worker(app.handle().clone());
            app.state::<media_state::MediaState>().start();
            Ok(())
        }).build(tauri::generate_context!()).expect("OpenSill startup failed");
    app.run(|handle,event|{
        if let tauri::RunEvent::ExitRequested{api,code,..}=event{
            let state=handle.state::<Lifecycle>();
            // A normal last-window close is not an explicit application exit.
            if code.is_none()&&state.tray_ready.load(Ordering::Acquire)&&!state.quitting.load(Ordering::Acquire){api.prevent_exit();}
        }
    });
}
