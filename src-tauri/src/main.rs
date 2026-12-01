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
mod input;
mod panel_context;
mod winrt;
mod winrt_worker;
mod system_clipboard;
mod media_state;
mod desktop;
mod launch;
mod shell_open;
mod diagnostics;
mod utility;
mod local_path;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
use std::sync::{Mutex, atomic::{AtomicBool, Ordering}};
use opensill_core::{safe_http_url, translation_url, transform};
use tauri::Manager;
use tauri_plugin_global_shortcut::{GlobalShortcutExt,Shortcut,ShortcutState};

#[tauri::command]
fn read_context(state: tauri::State<'_, clipboard::ClipboardState>, selected: tauri::State<'_, selection::SelectionState>, prefs:tauri::State<'_,settings::Preferences>, prefer_selection: bool) -> clipboard::Snapshot {
    let policy=prefs.shared().0.capture_policy();
    if prefer_selection {
        if let Some(value) = selected.snapshot(policy) { return value; }
    }
    state.current(policy)
}
#[tauri::command]
fn selection_enabled(state: tauri::State<'_, selection::SelectionState>) -> bool { state.enabled() }
#[tauri::command]
fn set_selection_enabled(state: tauri::State<'_, selection::SelectionState>, enabled: bool) { state.set_enabled(enabled); }

#[tauri::command]
fn refresh_context(state: tauri::State<'_, clipboard::ClipboardState>,selected:tauri::State<'_,selection::SelectionState>) { state.refresh();selected.invalidate(); }
#[tauri::command]
fn clipboard_enabled(state: tauri::State<'_, clipboard::ClipboardState>) -> bool { state.enabled() }
#[tauri::command]
async fn set_clipboard_enabled(state: tauri::State<'_, clipboard::ClipboardState>,history:tauri::State<'_,history::History>, enabled: bool)->Result<(),String> {
    let state=state.inner().clone();let history=history.inner().clone();
    tauri::async_runtime::spawn_blocking(move||history.capture_transition(||{state.set_enabled(enabled);Ok(())})).await.map_err(|e|e.to_string())?
}

/// Native dispatch for built-ins. The webview sends only the reviewed action ID,
/// value and snapshot identity; selected text and paths are resolved in Rust.
#[tauri::command]
async fn run_builtin(app:tauri::AppHandle,window:tauri::WebviewWindow,id:opensill_core::builtins::Id,value:String,expected_context:String,expected_version:Option<clipboard::Version>)->Result<String,String>{
    use opensill_core::builtins::Id;
    let (prefs,revision)=app.state::<settings::Preferences>().shared();
    let mut review=actions::ReviewGuard::builtin(&app,revision);
    let baseline=clipboard::version();
    let context=panel_context::checked_builtin_context(&app,&window,&expected_context,id,&value)?;
    review.bind_snapshot(&context.snapshot);review.check(&app,&window)?;
    let snapshot=context.snapshot;
    let version=expected_version.filter(|v|baseline.as_ref()==Some(v)&&clipboard::version().as_ref()==Some(v)
        &&(snapshot.source!="clipboard"||snapshot.sequence==Some(v.sequence)));
    let monitor=utility::anchor(&app,Some(&window));
    match id{
        Id::Ai=>{
            ai::show_ai_with_instruction(app,monitor,snapshot.text,value,Some((window,review))).await?;
            Ok(String::new())
        }
        Id::Terminal=>{
            let ran=confirm_terminal_reviewed(app,window,snapshot.text,context.target_token,Some(review)).await?;
            Ok(if ran{"PowerShell launched"}else{"Cancelled"}.into())
        }
        Id::Shorten|Id::Explorer|Id::ClipboardFiles|Id::Images|Id::ClipboardImage|Id::SaveImage=>Err("Use the specialized native action handler".into()),
        _=>tauri::async_runtime::spawn_blocking(move||{
            panel_context::checked_builtin_context(&app,&window,&expected_context,id,&value)?;
            review.check(&app,&window)?;
            let position=||launch::position(&app,monitor.clone());
            let text=&snapshot.text;
            match id{
                Id::Copy|Id::CopyPaths=>{
                    let output=if id==Id::Copy{text.clone()}else{snapshot.files.join("\n")};
                    review.check(&app,&window)?;
                    clipboard_write::text(output)?;Ok("Copied".into())
                }
                Id::Translate=>{
                    let url=translation_url(text,&value)?;
                    review.check(&app,&window)?;
                    open_browser(url,&prefs.browser,position())?;Ok("Opened Google Translate".into())
                }
                Id::OpenLink|Id::GitHub=>{
                    let url=safe_http_url(if id==Id::GitHub{&value}else{text})?;
                    review.check(&app,&window)?;
                    open_browser(url,&prefs.browser,position())?;Ok("Opened URL".into())
                }
                Id::Qr=>{show_qr(&app,monitor.clone(),text)?;Ok(String::new())}
                Id::OpenFolder=>{
                    let path=existing_local_path(text)?;let directory=local_directory_for(&path)?;
                    review.check(&app,&window)?;
                    shell_open::folder(directory,position())?;Ok("Opened folder".into())
                }
                Id::Reveal=>{reveal_local(text,position())?;Ok("Revealed path".into())}
                Id::TerminalHere=>{terminal_here_local(text,position())?;Ok("PowerShell launched".into())}
                Id::OpenDocument=>{
                    let path=existing_local_path(text)?;let reviewed=files::checked_document(&path)?;
                    if !confirm_native(&app,"OpenSill — open document",&format!("Open this file in its default application?\n{}\nResolved target: {}",path.display(),reviewed.display()))?{return Ok("Cancelled".into());}
                    review.check(&app,&window)?;
                    shell_open::document(path,reviewed,position())?;Ok("Opened document".into())
                }
                Id::Transform=>{
                    let output=transform(text,&value)?;
                    review.check(&app,&window)?;
                    if value=="json_validate"{return Ok(output);}
                    let _lease=app.state::<ActionResult>().1.acquire()?;
                    let status=match clipboard_write::text_if_unchanged(&output,version){
                        Ok(true)=>return Ok("Result copied to clipboard".to_owned()),
                        Ok(false)=>"Clipboard changed or unavailable; result opened for manual copy",
                        Err(_)=>"Clipboard write failed; check clipboard. Result opened for manual copy",
                    };
                    review.check(&app,&window)?;
                    actions::show_result(&app,monitor.clone(),output)?;Ok(status.into())
                }
                _=>Err("Invalid native action".into()),
            }
        }).await.map_err(|e|e.to_string())?,
    }
}

fn open_browser(url:String,browser:&str,position:Option<(i32,i32)>)->Result<(),String>{
    if browser.trim().is_empty(){return shell_open::url(url,position);}
    let path=std::path::Path::new(browser);
    let cwd=local_path::executable_directory(path)?;
    launch::spawn(path,Some(&cwd),&[&url],false,position)
}
fn existing_local_path(text:&str)->Result<std::path::PathBuf,String>{
    let text=opensill_core::unquote_path(text);
    let path=std::path::PathBuf::from(text);
    if !local_path::existing(&path)||text.chars().any(char::is_control){return Err("Choose an existing local absolute path".into());}
    Ok(path)
}
/// Revalidate the actual directory we will open, not only the selected
/// file: a reparse point can lead from a different parent back to a local file.
fn local_directory_for(path:&std::path::Path)->Result<std::path::PathBuf,String>{
    let directory=if path.is_dir(){path}else if path.is_file(){path.parent().ok_or("No parent directory")?}else{return Err("Path is not a file or directory".into());};
    if !local_path::existing(directory)||!directory.is_dir(){return Err("Directory no longer available locally".into());}
    Ok(directory.to_owned())
}
#[tauri::command]
async fn reveal_path(app:tauri::AppHandle,window:tauri::WebviewWindow,text:String)->Result<(),String>{
    require_utility_label(window.label(),"utility-files")?;
    let monitor=utility::anchor(&app,Some(&window));
    tauri::async_runtime::spawn_blocking(move||reveal_local(&text,launch::position(&app,monitor))).await.map_err(|e|e.to_string())?
}
fn reveal_local(text:&str,position:Option<(i32,i32)>)->Result<(),String>{
    let path=existing_local_path(&text)?;
    let directory=local_directory_for(&path)?;
    if path.is_dir(){return shell_open::folder(directory,position);}
    shell_open::reveal(path,position)
}
fn terminal_here_local(text:&str,position:Option<(i32,i32)>)->Result<(),String>{
    let path=existing_local_path(&text)?;
    let cwd=local_directory_for(&path)?;
    // Start a normal interactive shell, without executing selected content.
    launch::powershell(Some(&cwd),&["-NoLogo","-NoProfile"],position)
}
#[tauri::command]
async fn copy_text(window:tauri::WebviewWindow,text: String) -> Result<(), String> {
    require_utility_label(window.label(),"utility-settings")?;
    tauri::async_runtime::spawn_blocking(move || {
        clipboard_write::text(text)
    }).await.map_err(|e| e.to_string())?
}

fn terminal(text:String,cwd:std::path::PathBuf,position:Option<(i32,i32)>)->Result<(),String>{
    let payload=opensill_core::powershell_payload(&text)?;
    launch::powershell(Some(&cwd),&["-NoLogo","-NoProfile","-NoExit","-EncodedCommand",&payload],position)
}

#[derive(Default)]
struct DialogBusy(AtomicBool);
#[derive(Default)]
struct Lifecycle{tray_ready:AtomicBool,quitting:AtomicBool}
struct DialogGuard<'a>(&'a AtomicBool);
impl Drop for DialogGuard<'_> { fn drop(&mut self) { self.0.store(false, Ordering::Release); } }

/// One explicit native approval at a time across every monitor and utility.
fn validate_native_preview(text:&str)->Result<(),String>{
    if !opensill_core::reviewable_confirmation(text){return Err("Confirmation contains hidden or ambiguous characters; review the original value first".into());}
    // Never truncate an approval. A native message box is not a scrollable
    // document viewer; reject unusually long/multiline values instead.
    if text.encode_utf16().count()>3000||text.lines().count()>32{return Err("Confirmation is too long to review safely; shorten the input or use a shorter local path".into());}
    Ok(())
}
fn ensure_running(app:&tauri::AppHandle)->Result<(),String>{
    if app.state::<Lifecycle>().quitting.load(Ordering::Acquire){Err("OpenSill is shutting down; action cancelled".into())}else{Ok(())}
}
fn confirm_native(app:&tauri::AppHandle,title:&str,text:&str)->Result<bool,String>{
    ensure_running(app)?;
    validate_native_preview(text)?;
    let state=app.state::<DialogBusy>();
    if state.0.swap(true,Ordering::AcqRel){return Err("A confirmation is already open; retry after closing it".into());}
    let _guard=DialogGuard(&state.0);
    let yes=app.dialog().message(text).title(title).buttons(MessageDialogButtons::YesNo).blocking_show();
    if yes{ensure_running(app)?;}Ok(yes)
}

#[tauri::command]
async fn confirm_terminal(app: tauri::AppHandle,window:tauri::WebviewWindow, text: String,target_token:Option<String>) -> Result<bool, String> {
    require_utility_label(window.label(),"utility-desktop")?;
    if target_token.is_some(){return Err("Desktop commands cannot select an external target".into());}
    confirm_terminal_reviewed(app,window,text,target_token,None).await
}
pub(crate) async fn confirm_terminal_reviewed(app:tauri::AppHandle,window:tauri::WebviewWindow,text:String,target_token:Option<String>,review:Option<actions::ReviewGuard>)->Result<bool,String>{
    panel_context::require_desktop_or_widget(&app,&window,|p|p.show_context)?;
    // A real native confirmation is mandatory; webview cannot pass a boolean to bypass it.
    if !opensill_core::reviewable_command(&text) {
        return Err("Command preview supports 1–500 characters, without hidden control characters".into());
    }
    let monitor=utility::anchor(&app,Some(&window));
    let explorer=match target_token.as_deref(){Some(token)=>Some(panel_context::checked_target(&app,&window,Some(token))?),None=>None}.filter(|(hwnd,_)|foreground::window_executable(*hwnd).eq_ignore_ascii_case("explorer.exe"));
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<DialogBusy>();
        if state.0.swap(true, Ordering::AcqRel) { return Err("A confirmation is already open".into()); }
        let _guard = DialogGuard(&state.0);
        ensure_running(&app)?;
        if let Some(review)=&review{review.check(&app,&window)?;}
        let configured=app.state::<settings::Preferences>().get().terminal_directory;
        let cwd=if configured.is_empty(){
            if let Some((hwnd,pid))=explorer{
                if foreground::window_pid(hwnd)!=Some(pid)||panel_context::action_target(&app,&window)!=Some(hwnd){return Err("Explorer context changed; retry".into());}
                let folder=files::explorer_folder(hwnd)?;
                if foreground::window_pid(hwnd)!=Some(pid)||panel_context::action_target(&app,&window)!=Some(hwnd){return Err("Explorer context changed; retry".into());}
                match folder{Some(folder)=>folder,None=>app.path().home_dir().map_err(|e|e.to_string())?}
            }else{app.path().home_dir().map_err(|e|e.to_string())?}
        }else{std::path::PathBuf::from(&configured)};
        let reviewed=local_path::checked_directory(&cwd)?;
        let message = format!("PowerShell will execute this exact command. Only continue if you trust it.\n\nWorking directory: {}\nResolved directory: {}\n\n{}", cwd.display(),reviewed.display(), text);
        validate_native_preview(&message)?;
        let yes = app.dialog().message(message).title("OpenSill — execute PowerShell?").buttons(MessageDialogButtons::YesNo).blocking_show();
        if yes {
            ensure_running(&app)?;
            if let Some(review)=&review{review.check(&app,&window)?;}
            let prefs=app.state::<settings::Preferences>().shared().0;
            if app.get_webview_window(window.label()).is_none()||prefs.terminal_directory!=configured||
                (window.label()!="utility-desktop"&&(!prefs.profile(window.label()).enabled||!prefs.profile(window.label()).show_context)){
                return Err("Terminal settings or source window changed; review again".into());
            }
            if local_path::checked_directory(&cwd)?!=reviewed{return Err("Terminal directory changed; review again".into());}
            terminal(text,cwd,launch::position(&app,monitor))?;
        }
        Ok(yes)
    }).await.map_err(|e| e.to_string())?
}

#[derive(Default)]
struct QrPreview(Mutex<Option<String>>,utility::Busy);
fn show_qr(app:&tauri::AppHandle,monitor:Option<tauri::window::Monitor>,text:&str)->Result<(),String>{
    let svg=opensill_core::qr_svg(text)?;
    let _lease=app.state::<QrPreview>().1.acquire()?;
    *app.state::<QrPreview>().0.lock().map_err(|_|"QR state unavailable")?=Some(svg);
    if let Err(e)=utility::show(app,monitor,"utility-qr","qr.html","OpenSill — QR",300.,330.,true){
        *app.state::<QrPreview>().0.lock().unwrap_or_else(|e|e.into_inner())=None;return Err(e);
    }
    Ok(())
}
#[tauri::command]
fn qr_data(window:tauri::WebviewWindow,state: tauri::State<'_, QrPreview>) -> Result<String,String> {
    require_utility_label(window.label(),"utility-qr")?;
    state.0.lock().map_err(|_| "QR state unavailable".to_string())?.clone().ok_or("QR unavailable".into())
}

/// Every private utility uses the caller's native label, never a label
/// supplied by the webview. This is a local IPC boundary, not a sandbox.
fn require_utility_label(actual:&str,expected:&str)->Result<(),String>{
    if actual!=expected{return Err("This command is only available from its own utility window".into());}Ok(())
}
#[tauri::command]
async fn show_history(app:tauri::AppHandle,window:tauri::WebviewWindow)->Result<(),String>{
    panel_context::require_widget(&app,&window,|p|p.show_clipboard)?;
    utility::show(&app,utility::anchor(&app,Some(&window)),"utility-history","history.html","OpenSill — Clipboard",470.,520.,false)
}
#[tauri::command]
fn history_enabled(window:tauri::WebviewWindow,state: tauri::State<'_, history::History>) -> Result<bool,String> {require_utility_label(window.label(),"utility-history")?;Ok(state.enabled())}
#[tauri::command]
fn history_available(window:tauri::WebviewWindow,state:tauri::State<'_,history::History>)->Result<bool,String>{require_utility_label(window.label(),"utility-history")?;Ok(state.available())}
#[tauri::command]
async fn set_history_enabled(window:tauri::WebviewWindow,state: tauri::State<'_, history::History>, enabled: bool) -> Result<(),String> {
    require_utility_label(window.label(),"utility-history")?;
    let h = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || h.set_enabled(enabled)).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn history_policy(window:tauri::WebviewWindow,state:tauri::State<'_,history::History>)->Result<opensill_core::settings::HistoryPolicy,String>{require_utility_label(window.label(),"utility-history")?;Ok(state.policy())}
#[derive(Default)]
struct HistoryPolicySave(utility::Busy);
#[tauri::command]
async fn save_history_policy(app:tauri::AppHandle,window:tauri::WebviewWindow,policy:opensill_core::settings::HistoryPolicy)->Result<(),String>{
    require_utility_label(window.label(),"utility-history")?;
    policy.validate()?;
    if !app.state::<history::History>().available(){return Err("History storage unavailable; repair settings/data directory and restart".into());}
    let lease=app.state::<HistoryPolicySave>().0.acquire()?;
    tauri::async_runtime::spawn_blocking(move||{
        let _lease=lease;
        app.state::<settings::Preferences>().update(|s|s.history_policy=policy)?;
        app.state::<history::History>().apply_policy(policy).map_err(|e|format!("Retention settings saved, but cleanup failed: {e}. Retry to apply the limits."))
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn history_revision(window:tauri::WebviewWindow,state:tauri::State<'_,history::History>)->Result<String,String>{require_utility_label(window.label(),"utility-history")?;Ok(state.revision().to_string())}
#[tauri::command]
async fn history_entries(window:tauri::WebviewWindow,state: tauri::State<'_, history::History>) -> Result<Vec<history::Entry>,String> {
    require_utility_label(window.label(),"utility-history")?;
    let h=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || h.entries()).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn history_search(window:tauri::WebviewWindow,state:tauri::State<'_,history::History>,query:String)->Result<Vec<history::Entry>,String>{
    require_utility_label(window.label(),"utility-history")?;
    let h=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move||h.search(&query)).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn history_copy(app:tauri::AppHandle,window:tauri::WebviewWindow,state:tauri::State<'_,history::History>,id:i64,mode:Option<clipboard_formats::CopyMode>)->Result<(),String>{
    if window.label()!="utility-history"{return Err("Only the history window can restore stored clipboard items".into());}
    let h=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move||{
        ensure_running(&app)?;
        let bundle=h.get(id)?.copy_variant(mode.unwrap_or_default())?;
        ensure_running(&app)?;
        if !window.is_visible().unwrap_or(false){return Err("History window closed or hidden; select the item again".into());}
        clipboard_write::bundle(bundle)
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn history_detail(window:tauri::WebviewWindow,state:tauri::State<'_,history::History>,id:i64)->Result<clipboard_formats::Detail,String>{
    require_utility_label(window.label(),"utility-history")?;
    let h=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move||Ok(h.get(id)?.detail())).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn history_remove(window:tauri::WebviewWindow,state: tauri::State<'_, history::History>, id:i64) -> Result<(),String> {
    require_utility_label(window.label(),"utility-history")?;
    let h=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || h.remove(id)).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn history_clear(window:tauri::WebviewWindow,state: tauri::State<'_, history::History>) -> Result<(),String> {
    require_utility_label(window.label(),"utility-history")?;
    let h=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || h.clear()).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn system_history()->Result<(),String>{input::send(&[0x5b,0x56])}

#[tauri::command]
async fn microphone(app:tauri::AppHandle,window:tauri::WebviewWindow,muted:Option<bool>,expected_device:Option<String>,state:tauri::State<'_,media_state::MediaState>)->Result<audio::Microphone,String>{
    panel_context::require_widget(&app,&window,|p|p.show_call)?;
    let Some(muted)=muted else{return state.get().microphone.ok_or("Microphone unavailable".into());};
    let state=state.inner().clone();
    let expected=expected_device.filter(|s|audio::valid_device_token(s)).ok_or("Refresh microphone before changing it")?;
    tauri::async_runtime::spawn_blocking(move||{
        panel_context::require_widget(&app,&window,|p|p.show_call)?;
        state.change_mic(muted,expected)
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn speaker_volume(app:tauri::AppHandle,window:tauri::WebviewWindow,state:tauri::State<'_,media_state::MediaState>,volume:Option<u8>,muted:Option<bool>,delta:Option<i8>,expected_device:Option<String>)->Result<audio::Speaker,String>{
    panel_context::require_desktop_or_widget(&app,&window,|p|p.show_media)?;
    if volume.is_none()&&muted.is_none()&&delta.is_none(){return state.get().speaker.ok_or("Speaker unavailable".into());}
    if !audio::valid_speaker_request(volume,muted,delta){return Err("Choose one valid speaker operation".into());}
    let state=state.inner().clone();
    let expected=expected_device.filter(|s|audio::valid_device_token(s)).ok_or("Refresh speaker before changing it")?;
    tauri::async_runtime::spawn_blocking(move||{
        panel_context::require_desktop_or_widget(&app,&window,|p|p.show_media)?;
        state.change_speaker(volume,muted,delta,expected)
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn timer_elapsed(state:tauri::State<'_,timer::CallTimer>)->Option<u64>{state.status().elapsed}
#[tauri::command]
fn timer_set(app:tauri::AppHandle,window:tauri::WebviewWindow,state:tauri::State<'_,timer::CallTimer>,running:bool,expected_token:String)->Result<timer::CallStatus,String>{
    panel_context::require_widget(&app,&window,|p|p.show_call)?;
    state.set(running,&expected_token)
}

#[tauri::command]
async fn media_key(app:tauri::AppHandle,window:tauri::WebviewWindow,action:String,expected_app:Option<String>,state:tauri::State<'_,media_state::MediaState>)->Result<(),String>{
    panel_context::require_widget(&app,&window,|p|p.show_media)?;
    let state=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move||{
        panel_context::require_widget(&app,&window,|p|p.show_media)?;
        if matches!(action.as_str(),"play"|"pause"|"play_pause"|"next"|"previous"){
            match state.control(&action,expected_app.as_deref())?{
                Some(true)=>return Ok(()),
                Some(false)=>return Err("The active media session rejected this action".into()),
                None if expected_app.is_none()&&matches!(action.as_str(),"play_pause"|"next"|"previous")=>{}, // Generic system fallback only.
                None=>return Err("Media session disappeared; refresh before retrying".into()),
            }
        }
        panel_context::require_widget(&app,&window,|p|p.show_media)?;
        media_key_fallback(action)
    }).await.map_err(|e|e.to_string())?
}
fn media_key_fallback(action:String)->Result<(),String>{
    let key=match action.as_str(){
        "play_pause"=>0xb3,"next"=>0xb0,"previous"=>0xb1,
        "mute"=>0xad,"volume_up"=>0xaf,"volume_down"=>0xae,
        _=>return Err("Unknown media action".into())
    };
    input::send(&[key])
}

#[tauri::command]
fn get_settings(state:tauri::State<'_,settings::Preferences>)->opensill_core::settings::Settings{state.get()}
#[derive(serde::Serialize)]
struct SettingsEditor{value:opensill_core::settings::Settings,token:String,persistence_available:bool}
#[derive(Default)]
struct SettingsSave(utility::Busy);
#[tauri::command]
fn get_settings_editor(state:tauri::State<'_,settings::Preferences>)->SettingsEditor{let value=state.get();let token=settings::editor_token(&value);SettingsEditor{value,token,persistence_available:state.persistence_available()}}
#[tauri::command]
async fn save_settings(app:tauri::AppHandle,value:opensill_core::settings::Settings,expected_token:String)->Result<String,String>{
    value.validate()?;
    let lease=app.state::<SettingsSave>().0.acquire()?;
    let clone=app.clone();
    let token=tauri::async_runtime::spawn_blocking(move ||{
        let _lease=lease;
        let prefs=clone.state::<settings::Preferences>();
        let current=prefs.get();
        if settings::editor_token(&current)!=expected_token{return Err("Panel settings changed elsewhere. Reload settings before saving.".to_owned());}
        settings::validate_path_edits(&current,&value)?;
        let capture_changed=current.excluded_apps!=value.excluded_apps;
        let old=current.shortcut;
        let new=value.shortcut.clone();
        let changed=shortcut_changed(&old,&new)?;
        // Startup registration can fail when another program owns the hotkey.
        // Saving the same setting later must be able to retry registration.
        let newly_registered=!clone.global_shortcut().is_registered(new.as_str());
        if newly_registered{register_shortcut(&clone,&new)?;}
        let result=clone.state::<history::History>().capture_transition_if(capture_changed,||{
            let token=prefs.update_editor(&expected_token,|s|{
                s.mode=value.mode;s.default_profile=value.default_profile;s.profiles=value.profiles;
                s.translation_language=value.translation_language;s.browser=value.browser;s.terminal_directory=value.terminal_directory;s.shortener=value.shortener;s.excluded_apps=value.excluded_apps;s.clipboard_on_startup=value.clipboard_on_startup;s.selection_on_startup=value.selection_on_startup;s.disabled_builtin_groups=value.disabled_builtin_groups;s.extra_translation_languages=value.extra_translation_languages;s.shortcut=new.clone();
            })?;
            if capture_changed{
                clone.state::<clipboard::ClipboardState>().refresh();
                clone.state::<selection::SelectionState>().invalidate();
            }
            Ok(token)
        });
        if result.is_err()&&newly_registered{if let Err(e)=clone.global_shortcut().unregister(new.as_str()){eprintln!("Shortcut rollback: {e}");}}
        if result.is_ok()&&changed{if let Err(e)=clone.global_shortcut().unregister(old.as_str()){eprintln!("Old shortcut cleanup: {e}");}}
        result
    }).await.map_err(|e|e.to_string())??;
    let handle=app.clone();
    if let Err(e)=app.run_on_main_thread(move ||{if let Err(e)=displays::reconcile(&handle){eprintln!("Settings display update: {e}");}}){eprintln!("Settings saved; display update scheduling failed: {e}");}
    Ok(token)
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
async fn show_settings(app:tauri::AppHandle,window:tauri::WebviewWindow)->Result<(),String>{
    show_settings_at(app,Some(window)).await
}
async fn show_settings_at(app:tauri::AppHandle,window:Option<tauri::WebviewWindow>)->Result<(),String>{
    utility::show(&app,utility::anchor(&app,window.as_ref()),"utility-settings","settings.html","OpenSill — Settings",560.,660.,false)
}
#[tauri::command]
fn panel_config(window:tauri::WebviewWindow,state:tauri::State<'_,settings::Preferences>,display:tauri::State<'_,displays::DisplayState>)->(opensill_core::settings::Profile,String){
    let s=state.get();let mut p=s.profile(window.label()).clone();if !p.enabled{p.show_context=false;}if matches!(s.mode,opensill_core::settings::Mode::Hybrid)&&!display.focused(window.label()){p.show_context=false;}(p,s.translation_language)
}
#[tauri::command]
fn active_application()->String{foreground::executable()}
#[tauri::command]
async fn show_actions(app:tauri::AppHandle,window:tauri::WebviewWindow)->Result<(),String>{
    utility::show(&app,utility::anchor(&app,Some(&window)),"utility-actions","actions.html","OpenSill — Custom actions",620.,700.,false)
}
#[derive(serde::Serialize)]
struct ExtensionsEditor{
    actions:Vec<opensill_core::actions::Rule>,
    plugins:Vec<opensill_core::actions::Manifest>,
    token:String,
}
#[tauri::command]
fn get_extensions_editor(state:tauri::State<'_,settings::Preferences>)->ExtensionsEditor{
    let value=state.shared().0;
    ExtensionsEditor{actions:value.actions.clone(),plugins:value.plugins.clone(),token:settings::extensions_token(&value)}
}
#[tauri::command]
async fn save_extensions(app:tauri::AppHandle,actions:Vec<opensill_core::actions::Rule>,plugins:Vec<opensill_core::actions::Manifest>,expected_token:String)->Result<String,String>{
    tauri::async_runtime::spawn_blocking(move||{
        app.state::<settings::Preferences>().update_extensions(&expected_token,actions,plugins)
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn media_info(state:tauri::State<'_,media_state::MediaState>)->Result<winrt::MediaInfo,String>{state.get().media.ok_or("No active media session".into())}
#[tauri::command]
fn system_metrics(state:tauri::State<'_,desktop::Desktop>)->Result<desktop::Metrics,String>{state.metrics().ok_or("System metrics not yet available".into())}
#[tauri::command]
async fn quick_launch(app:tauri::AppHandle,window:tauri::WebviewWindow,id:String,expected_pin:Option<String>)->Result<(),String>{
    panel_context::require_desktop_or_widget(&app,&window,|p|p.show_quick_apps)?;
    let monitor=utility::anchor(&app,Some(&window));
    tauri::async_runtime::spawn_blocking(move||{
        panel_context::require_desktop_or_widget(&app,&window,|p|p.show_quick_apps)?;
        desktop::launch_configured(&app,&id,expected_pin.as_deref(),launch::position(&app,monitor))
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn show_desktop(app:tauri::AppHandle,window:tauri::WebviewWindow)->Result<(),String>{
    utility::show(&app,utility::anchor(&app,Some(&window)),"utility-desktop","desktop.html","OpenSill — Desktop",450.,560.,false)
}
fn shortcut_changed(old:&str,new:&str)->Result<bool,String>{
    let new=new.parse::<Shortcut>().map_err(|e|e.to_string())?;
    Ok(old.parse::<Shortcut>().ok().as_ref()!=Some(&new))
}
fn register_shortcut(app:&tauri::AppHandle,key:&str)->Result<(),String>{
    app.global_shortcut().on_shortcut(key,|handle,shortcut,event|{
        if event.state==ShortcutState::Pressed && handle.state::<settings::Preferences>().shared().0.shortcut.parse::<Shortcut>().ok().as_ref()==Some(shortcut){
            let app=handle.clone();let target=app.clone();
            let _=app.run_on_main_thread(move||displays::keyboard_focus(&target));
        }
    }).map_err(|e|e.to_string())
}
#[derive(Default)]
struct ActionResult(Mutex<ResultSlot>,utility::Busy);
#[derive(Default)]
struct ResultSlot{revision:u64,text:Option<String>}
#[derive(serde::Serialize)]
struct ResultView{token:String,text:String}
impl ResultSlot{
    fn replace(&mut self,text:String){self.revision=self.revision.wrapping_add(1);self.text=Some(text);}
    fn clear(&mut self){self.revision=self.revision.wrapping_add(1);self.text=None;}
    fn view(&self)->Option<ResultView>{
        Some(ResultView{token:format!("{:016x}",self.revision),text:self.text.as_ref()?.clone()})
    }
    fn checked_text(&self,token:&str)->Option<String>{
        if token!=format!("{:016x}",self.revision){return None;}
        self.text.as_ref().filter(|s|!s.is_empty()).cloned()
    }
}
#[tauri::command]
fn action_result(window:tauri::WebviewWindow,state:tauri::State<'_,ActionResult>)->Result<Option<ResultView>,String>{
    if window.label()!="utility-result"{return Err("Only the result window can read this result".into());}
    Ok(state.0.lock().map_err(|_|"Result unavailable")?.view())
}
#[tauri::command]
async fn copy_action_result(app:tauri::AppHandle,window:tauri::WebviewWindow,expected_token:String)->Result<bool,String>{
    if window.label()!="utility-result"{return Err("Only the result window can copy this result".into());}
    let lease=app.state::<ActionResult>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move||{
        let _lease=lease;
        let state=app.state::<ActionResult>();
        let text=state.0.lock().map_err(|_|"Result unavailable")?.checked_text(&expected_token);
        let Some(text)=text else{return Ok(false);};
        // Copy the exact native value, not a textarea-normalized or stale
        // webview value. Hold the publication lease until the write finishes.
        clipboard_write::text(text)?;
        Ok(true)
    }).await.map_err(|e|e.to_string())?
}
#[cfg(test)]
mod result_slot_tests{
    use super::*;
    #[test]fn result_token_is_invalidated_by_replacement_and_clear(){
        let mut slot=ResultSlot::default();assert!(slot.view().is_none());
        slot.replace("a\r\nb".into());let old=slot.view().unwrap();
        assert_eq!(slot.checked_text(&old.token).as_deref(),Some("a\r\nb"));
        slot.replace("new".into());let next=slot.view().unwrap();
        assert!(slot.checked_text(&old.token).is_none());
        assert_eq!(slot.checked_text(&next.token).as_deref(),Some("new"));
        slot.clear();assert!(slot.checked_text(&next.token).is_none());
        slot.replace("new".into());assert_ne!(slot.view().unwrap().token,next.token);
    }
    #[test]fn empty_response_remains_visible_but_cannot_replace_clipboard(){
        let mut slot=ResultSlot::default();slot.replace(String::new());
        let view=slot.view().unwrap();assert!(view.text.is_empty());
        assert!(slot.checked_text(&view.token).is_none());
    }
}
#[tauri::command]
async fn native_history_entries(app:tauri::AppHandle,window:tauri::WebviewWindow)->Result<system_clipboard::PreviewView,String>{
    if window.label()!="utility-history"{return Err("Only the history window can load Windows history".into());}
    let revision=app.state::<system_clipboard::PreviewState>().begin()?;
    tauri::async_runtime::spawn_blocking(move||{
        let items=winrt_worker::Worker::default().history()?;
        app.state::<system_clipboard::PreviewState>().publish(revision,items)
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn native_history_hide(window:tauri::WebviewWindow,state:tauri::State<'_,system_clipboard::PreviewState>,token:String)->Result<bool,String>{
    if window.label()!="utility-history"{return Err("Only the history window can hide Windows history".into());}
    Ok(state.revoke(&token))
}
#[tauri::command]
async fn native_history_restore(app:tauri::AppHandle,window:tauri::WebviewWindow,id:String,token:String)->Result<(),String>{
    if window.label()!="utility-history"{return Err("Only the history window can restore Windows history".into());}
    tauri::async_runtime::spawn_blocking(move||{
        ensure_running(&app)?;
        if !window.is_visible().unwrap_or(false){return Err("History window closed or hidden; select the item again".into());}
        let state=app.state::<system_clipboard::PreviewState>();
        state.check(&token,&id)?;
        let result=clipboard_write::native_history(&id);
        if result.is_err(){state.revoke(&token);}
        result
    }).await.map_err(|e|e.to_string())?
}
/// External disclosure keeps the reviewed snapshot across modal focus changes,
/// but must stop when the user explicitly revokes capture or the Links group.
fn shortening_allowed(settings:&opensill_core::settings::Settings,panel:&str,policy:u64,provider:opensill_core::shortener::Provider)->bool{
    let profile=settings.profile(panel);
    profile.enabled&&profile.show_context&&settings.capture_policy()==policy
        &&settings.shortener==provider&&!settings.disabled_builtin_groups.contains(&opensill_core::builtins::Group::Links)
}
#[tauri::command]
async fn shorten_url(app:tauri::AppHandle,window:tauri::WebviewWindow,provider:String,expected_context:String,expected_version:Option<clipboard::Version>)->Result<String,String>{
    use opensill_core::{shortener,builtins::Id};
    let prefs=app.state::<settings::Preferences>().shared().0;
    let selected=prefs.shortener;
    let policy=prefs.capture_policy();
    let host=selected.host().ok_or("URL shortening is disabled in settings")?;
    if provider!=host{return Err("Shortening provider changed; refresh the panel".into());}
    let selection_epoch=app.state::<selection::SelectionState>().generation();
    let clipboard_epoch=app.state::<clipboard::ClipboardState>().generation();
    let baseline=clipboard::version();
    let context=panel_context::checked_builtin_context(&app,&window,&expected_context,Id::Shorten,&provider)?;
    let snapshot=context.snapshot;
    let expected_version=expected_version.filter(|v|baseline.as_ref()==Some(v)&&clipboard::version().as_ref()==Some(v)
        &&(snapshot.source!="clipboard"||snapshot.sequence==Some(v.sequence)));
    let (text,url)=shortener::request(selected,&snapshot.text)?;
    let monitor=utility::anchor(&app,Some(&window));
    let lease=app.state::<ActionResult>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move||{
        use std::{io::Read,time::Duration};
        let _lease=lease;
        let check=||->Result<(),String>{
            ensure_running(&app)?;
            let settings=app.state::<settings::Preferences>().shared().0;
            if app.get_webview_window(window.label()).is_none()||!shortening_allowed(&settings,window.label(),policy,selected){
                return Err("URL action was disabled or changed; choose it again".into());
            }
            let valid=match snapshot.source.as_str(){
                "selection"=>{let s=app.state::<selection::SelectionState>();s.enabled()&&s.generation()==selection_epoch},
                "clipboard"=>{let s=app.state::<clipboard::ClipboardState>();s.enabled()&&s.generation()==clipboard_epoch},
                _=>false,
            };
            if !valid{return Err("Capture was paused or refreshed; choose the action again".into());}Ok(())
        };
        check()?;
        if !confirm_native(&app,"OpenSill — external URL service",&format!("Send this URL to the public {host} shortening service?\n{text}"))?{return Err("Cancelled".into());}
        check()?;
        let client=reqwest::blocking::Client::builder().connect_timeout(Duration::from_secs(5)).timeout(Duration::from_secs(15)).redirect(reqwest::redirect::Policy::none()).build().map_err(|_|"HTTP client unavailable")?;
        check()?;
        let response=client.get(url).send().map_err(|_|"Shortening service unavailable")?;
        if !response.status().is_success(){return Err(format!("Shortening service HTTP {}",response.status().as_u16()));}
        let mut bytes=Vec::new();response.take(4097).read_to_end(&mut bytes).map_err(|_|"Cannot read response")?;
        if bytes.len()>4096{return Err("Response too large".into());}
        let value=String::from_utf8(bytes).map_err(|_|"Invalid service response")?;
        let result=shortener::response(selected,&value)?;
        check()?;
        let status=match clipboard_write::text_if_unchanged(&result,expected_version){
            Ok(true)=>return Ok("Result copied to clipboard".to_owned()),
            Ok(false)=>"Clipboard changed or unavailable; result opened for manual copy",
            Err(_)=>"Clipboard write failed; check clipboard. Result opened for manual copy",
        };
        actions::show_result(&app,monitor,result)?;
        Ok(status.to_owned())
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn end_call(app:tauri::AppHandle,window:tauri::WebviewWindow,executable:String,target_token:String)->Result<bool,String>{
    panel_context::require_widget(&app,&window,|p|p.show_call)?;
    let control=opensill_core::calls::end_control(&executable).ok_or("No verified default shortcut for this application")?;
    let (target,pid)=panel_context::checked_target(&app,&window,Some(&target_token))?;
    if !foreground::window_executable(target).eq_ignore_ascii_case(&executable){return Err("Target application changed".into());}
    tauri::async_runtime::spawn_blocking(move||{
        let state=app.state::<DialogBusy>();
        if state.0.swap(true,Ordering::AcqRel){return Err("A confirmation is already open".into());}
        let _guard=DialogGuard(&state.0);
        let question=format!("Send {} to the active {} window?\nThis uses the application's default shortcut. It may end an active call. If you changed the app's shortcuts, cancel.",control.shortcut,executable);
        if !app.dialog().message(question).title(control.name).buttons(MessageDialogButtons::YesNo).blocking_show(){return Ok(false);}
        let prefs=app.state::<settings::Preferences>().shared().0;
        if !prefs.profile(window.label()).enabled||!prefs.profile(window.label()).show_call||app.state::<Lifecycle>().quitting.load(Ordering::Acquire){return Err("Call controls were disabled; no shortcut sent".into());}
        if foreground::window_pid(target)!=Some(pid)||!foreground::restore_target(target)||!foreground::executable().eq_ignore_ascii_case(&executable){return Err("Target window lost focus; no shortcut sent".into());}
        input::send_to_target(&opensill_core::actions::parse_chord(control.shortcut)?,target,pid)?;
        Ok(true)
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn call_control(executable:String)->Option<String>{opensill_core::calls::end_control(&executable).map(|c|c.name.to_owned())}
#[tauri::command]
fn countdown_start(app:tauri::AppHandle,window:tauri::WebviewWindow,state:tauri::State<'_,timer::Countdown>,minutes:u32,expected_token:String)->Result<timer::CountdownStatus,String>{
    panel_context::require_desktop_or_widget(&app,&window,|p|p.show_countdown)?;
    state.start(minutes,&expected_token)
}
#[tauri::command]
fn countdown_stop(app:tauri::AppHandle,window:tauri::WebviewWindow,state:tauri::State<'_,timer::Countdown>,expected_token:String)->Result<timer::CountdownStatus,String>{
    panel_context::require_desktop_or_widget(&app,&window,|p|p.show_countdown)?;
    state.stop(&expected_token)
}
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
            tauri::async_runtime::spawn(async move{if let Err(e)=show_settings_at(handle,None).await{eprintln!("Second launch: {e}");}});
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(clipboard::ClipboardState::default())
        .manage(selection::SelectionState::default())
        .manage(history::History::default())
        .manage(system_clipboard::PreviewState::default())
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
        .manage(SettingsSave::default())
        .manage(HistoryPolicySave::default())
        .manage(Lifecycle::default())
        .manage(QrPreview::default())
        .manage(ActionResult::default())
        .invoke_handler(tauri::generate_handler![run_builtin, read_context, panel_context::panel_context, panel_context::validate_panel_context, refresh_context, clipboard_enabled, set_clipboard_enabled, selection_enabled, set_selection_enabled, reveal_path, copy_text, qr_data, confirm_terminal, show_history, history_enabled, history_available, set_history_enabled, history_entries, history_revision, history_policy, save_history_policy, history_search, history_copy, history_detail, history_remove, history_clear, system_history, microphone, speaker_volume, timer_elapsed, timer_set, media_key, get_settings, get_settings_editor, save_settings, settings::choose_setting_path, set_panel_source, panel_ids, display_info, show_settings, panel_config, files::show_files, files::choose_images, files::image_files, files::edit_image_batch, files::cancel_image_operation, files::process_images, ai::show_ai_settings, ai::ai_seed, ai::ai_default_endpoint, ai::ai_store_key, ai::ai_delete_key, ai::ai_key_status, ai::ai_run, ai::ai_cancel, ai::ai_copy_result, ai::get_ai_config, ai::save_ai_config, actions::available_actions, actions::run_action, actions::import_manifest, actions::validate_rule, actions::export_manifest, active_application, show_actions, get_extensions_editor, save_extensions, media_info, system_metrics, quick_launch, diagnostics::diagnostics, desktop::quick_apps, desktop::choose_quick_app, desktop::add_quick_app, desktop::remove_quick_app, desktop::move_quick_app, show_desktop, files::ocr_languages, files::recognize_images, files::copy_ocr_text, files::explorer_images, files::explorer_paths, files::clipboard_paths, files::selected_paths, files::selected_path_action, files::context_images, files::save_clipboard_image, files::clipboard_image_tools, action_result, copy_action_result, native_history_entries, native_history_hide, native_history_restore, shorten_url, end_call, call_control, countdown_start, countdown_stop, countdown_status, quit])
        .on_window_event(|window,event|{
            if window.label().starts_with("panel-")&&matches!(event,tauri::WindowEvent::Focused(false)){window.state::<panel_context::KeyboardContext>().clear(window.label());let _=window.set_focusable(false);}
            if matches!(event,tauri::WindowEvent::Destroyed){
                let app=window.app_handle();
                if window.label().starts_with("panel-"){app.state::<panel_context::KeyboardContext>().clear(window.label());}
                match window.label(){
                    "utility-history"=>app.state::<system_clipboard::PreviewState>().clear(),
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
            let settings_result=app.path().app_local_data_dir().map_err(|e|e.to_string())
                .and_then(|dir|app.state::<settings::Preferences>().init(dir));
            if let Err(e)=settings_result{
                eprintln!("Settings load: {e}");
                // Defaults cannot establish the user's previous privacy policy.
                // Keep capture paused until the user explicitly resumes it or
                // repairs settings and restarts. History is already opt-in.
                app.state::<clipboard::ClipboardState>().set_enabled(false);
                app.state::<selection::SelectionState>().set_enabled(false);
            }else{
                // Apply the stored startup choices before either capture
                // worker starts. History remains independently opt-in.
                let prefs=app.state::<settings::Preferences>().shared().0;
                app.state::<clipboard::ClipboardState>().set_enabled(prefs.clipboard_on_startup);
                app.state::<selection::SelectionState>().set_enabled(prefs.selection_on_startup);
            }
            // Never open/migrate/prune a pre-existing history database under
            // guessed retention defaults when the user's settings were unreadable.
            let history=app.state::<history::History>();
            if app.state::<settings::Preferences>().persistence_available(){
                let policy=app.state::<settings::Preferences>().shared().0.history_policy;
                let initialized=history.configure(policy).and_then(|_|app.path().app_local_data_dir().map_err(|e|e.to_string())).and_then(|dir|history.init(dir));
                match initialized{
                    Ok(())=>history.start_maintenance(),
                    Err(e)=>eprintln!("History initialization failed: {e}"),
                }
            }
            let shortcut=app.state::<settings::Preferences>().get().shortcut;
            let shortcut_lease=app.state::<SettingsSave>().0.acquire().map_err(std::io::Error::other)?;
            let handle=app.handle().clone();
            std::thread::spawn(move||{let _lease=shortcut_lease;if let Err(e)=register_shortcut(&handle,&shortcut){eprintln!("Global shortcut: {e}");}});
            match tray::install(app.handle()){Ok(())=>app.state::<Lifecycle>().tray_ready.store(cfg!(windows),Ordering::Release),Err(e)=>eprintln!("Tray unavailable: {e}")};
            // Display enumeration can temporarily fail during startup, docking
            // or resume. Preserve settings/tray access and let the existing
            // reconciler retry, rather than abort the whole application.
            if let Err(e)=displays::reconcile(app.handle()){eprintln!("Initial display reconciliation: {e}");}
            if app.state::<displays::DisplayState>().list().is_empty()&&app.state::<Lifecycle>().tray_ready.load(Ordering::Acquire){
                let handle=app.handle().clone();
                tauri::async_runtime::spawn(async move{let _=show_settings_at(handle,None).await;});
            }
            displays::start(app.handle().clone());
            let history = app.state::<history::History>();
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
            // Last-window closure can also happen without a working tray
            // during docking or after a failed utility creation. Keep the
            // reconciler and recovery settings available until explicit quit.
            if code.is_none()&&!state.quitting.load(Ordering::Acquire){api.prevent_exit();}
        }
    });
}

#[cfg(test)]
mod shortcut_tests {
    use super::shortcut_changed;
    #[test]
    fn equivalent_shortcut_does_not_require_reregistration(){
        assert!(!shortcut_changed("Ctrl+Alt+Space","Alt+Ctrl+Space").unwrap());
        assert!(shortcut_changed("Ctrl+Alt+Space","Ctrl+Shift+Space").unwrap());
        assert!(shortcut_changed("Ctrl+Alt+Space","not-a-shortcut").is_err());
    }
}

#[cfg(test)]
mod local_directory_tests{
    use super::*;
    #[test]fn actual_parent_must_be_an_existing_directory(){
        let dir=tempfile::tempdir().unwrap();let file=dir.path().join("test.txt");
        std::fs::write(&file,b"test").unwrap();
        assert_eq!(local_directory_for(&file).unwrap(),dir.path());
        assert_eq!(local_directory_for(dir.path()).unwrap(),dir.path());
        assert!(local_directory_for(&dir.path().join("missing.txt")).is_err());
    }
}

#[cfg(test)]
mod native_preview_tests{
    use super::*;
    #[test]fn approval_preview_is_bounded_without_truncating_or_mutating_payload(){
        assert!(validate_native_preview("Review:\r\nGet-Date").is_ok());
        assert!(validate_native_preview(&"a".repeat(3000)).is_ok());
        assert!(validate_native_preview(&"a".repeat(3001)).is_err());
        assert!(validate_native_preview(&"😀".repeat(1501)).is_err());
        assert!(validate_native_preview(&("line\n".repeat(33))).is_err());
        assert!(validate_native_preview("hidden\u{202e}").is_err());
    }
}

#[cfg(test)]
mod utility_scope_tests{
    #[test]fn private_utility_labels_are_exact_and_not_interchangeable(){
        use super::require_utility_label;
        assert!(require_utility_label("utility-history","utility-history").is_ok());
        assert!(require_utility_label("utility-qr","utility-qr").is_ok());
        for wrong in ["panel-1","utility-ai","utility-qr","utility-history-extra",""]{
            assert!(require_utility_label(wrong,"utility-history").is_err());
        }
        assert!(require_utility_label("utility-history","utility-qr").is_err());
    }
}
