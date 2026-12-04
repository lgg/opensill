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
mod image_operations;
mod explorer_worker;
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
mod net_response;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
use std::sync::{Mutex, atomic::{AtomicBool, Ordering}};
use opensill_core::{safe_http_url, translation_url, transform};
use tauri::Manager;
use tauri_plugin_global_shortcut::{GlobalShortcutExt,Shortcut,ShortcutState};

#[tauri::command]
fn set_selection_enabled(app:tauri::AppHandle,window:tauri::WebviewWindow,state: tauri::State<'_, selection::SelectionState>, enabled: bool)->Result<(),String>{
    panel_context::require_widget(&app,&window,|_|true)?;state.set_enabled(enabled);
    if !enabled{app.state::<panel_context::KeyboardContext>().discard_selection();}Ok(())
}

#[tauri::command]
async fn refresh_context(app:tauri::AppHandle,window:tauri::WebviewWindow,state: tauri::State<'_, clipboard::ClipboardState>,selected:tauri::State<'_,selection::SelectionState>,history:tauri::State<'_,history::History>)->Result<(),String>{
    require_recovery_panel(&app,&window)?;
    let state=state.inner().clone();let selected=selected.inner().clone();let history=history.inner().clone();
    tauri::async_runtime::spawn_blocking(move||history.capture_transition(||{
        require_recovery_panel(&app,&window)?;
        state.refresh();selected.invalidate();app.state::<panel_context::KeyboardContext>().discard_selection();Ok(())
    })).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn clipboard_enabled(app:tauri::AppHandle,window:tauri::WebviewWindow,state: tauri::State<'_, clipboard::ClipboardState>)->Result<bool,String>{require_utility_label(window.label(),"utility-history")?;require_current_window(&app,&window)?;Ok(state.enabled())}
#[tauri::command]
async fn set_clipboard_enabled(app:tauri::AppHandle,window:tauri::WebviewWindow,state: tauri::State<'_, clipboard::ClipboardState>,history:tauri::State<'_,history::History>, enabled: bool)->Result<(),String> {
    panel_context::require_widget(&app,&window,|_|true)?;
    let state=state.inner().clone();let history=history.inner().clone();
    tauri::async_runtime::spawn_blocking(move||history.capture_transition(||{panel_context::require_widget(&app,&window,|_|true)?;state.set_enabled(enabled);Ok(())})).await.map_err(|e|e.to_string())?
}

/// Native dispatch for built-ins. The webview sends only the reviewed action ID,
/// value and snapshot identity; selected text and paths are resolved in Rust.
#[tauri::command]
async fn run_builtin(app:tauri::AppHandle,window:tauri::WebviewWindow,id:opensill_core::builtins::Id,value:String,expected_context:String,expected_version:Option<clipboard::Version>)->Result<String,String>{
    use opensill_core::builtins::Id;
    let (prefs,revision)=app.state::<settings::Preferences>().shared();
    let mut review=actions::ReviewGuard::builtin(&app,window.label(),revision);
    let baseline=clipboard::version();
    let context=panel_context::checked_builtin_context(&app,&window,&expected_context,id,&value)?;
    review.bind_snapshot(&context.snapshot);review.check(&app,&window)?;
    let snapshot=context.snapshot;
    let version=clipboard::reviewed_output_version(&snapshot,expected_version,baseline.as_ref(),clipboard::version().as_ref());
    let monitor=utility::anchor(&app,Some(&window));
    match id{
        Id::Ai=>{
            let opened=ai::show_ai_with_instruction(app,monitor,snapshot.text,value,Some((window,review))).await?;
            Ok(if opened{"AI editor opened"}else{"Cancelled"}.into())
        }
        Id::Terminal=>{
            let ran=confirm_terminal_reviewed(app,window,snapshot.text,context.target_token,Some(review)).await?;
            Ok(if ran{"PowerShell launched"}else{"Cancelled"}.into())
        }
        Id::Shorten=>shorten_reviewed(app,window,monitor,prefs.shortener,snapshot.text,version,review).await,
        Id::Explorer=>{
            let target=context.target_token.ok_or("Explorer target unavailable")?;
            files::explorer_paths(app,window,target,review).await?;Ok("Explorer selection opened".into())
        }
        Id::ClipboardFiles=>{
            files::clipboard_paths(app,window,snapshot.sequence,review).await?;Ok("Clipboard paths opened".into())
        }
        Id::Images=>{
            let paths=if value=="clipboard"{snapshot.files}else{vec![opensill_core::unquote_path(&snapshot.text).to_owned()]};
            let opened=files::context_images(app,window,paths,snapshot.sequence,review).await?;
            Ok(if opened{"Image tools opened"}else{"Cancelled"}.into())
        }
        Id::ClipboardImage=>{
            let opened=files::clipboard_image_tools(app,window,snapshot.sequence,review).await?;
            Ok(if opened{"Image tools opened"}else{"Cancelled"}.into())
        }
        Id::SaveImage=>{
            let path=files::save_clipboard_image(app,window,snapshot.sequence,review).await?;
            Ok(path.map(|p|format!("Saved: {p}")).unwrap_or_else(||"Cancelled".into()))
        }
        Id::Copy|Id::CopyPaths|Id::Translate|Id::OpenLink|Id::GitHub|Id::Qr|Id::OpenFolder|Id::Reveal|Id::TerminalHere|Id::OpenDocument|Id::Transform=>tauri::async_runtime::spawn_blocking(move||{
            panel_context::checked_builtin_context(&app,&window,&expected_context,id,&value)?;
            review.check(&app,&window)?;
            let position=||launch::position(&app,monitor.clone());
            let text=&snapshot.text;
            match id{
                Id::Copy|Id::CopyPaths=>{
                    let output=if id==Id::Copy{text.to_string()}else{snapshot.files.join("\n")};
                    let _lease=app.state::<ActionResult>().1.acquire()?;
                    actions::publish_reviewed_text(&app,&window,monitor.clone(),output,version,&review)
                }
                Id::Translate=>{
                    let url=translation_url(text,&value)?;
                    review.check(&app,&window)?;
                    open_browser(url,&prefs.browser,position(),move||review.check(&app,&window))?;Ok("Opened Google Translate".into())
                }
                Id::OpenLink|Id::GitHub=>{
                    let url=if id==Id::GitHub{opensill_core::builtins::github_destination(text,&value)?}else{safe_http_url(text)?};
                    review.check(&app,&window)?;
                    open_browser(url,&prefs.browser,position(),move||review.check(&app,&window))?;Ok("Opened URL".into())
                }
                Id::Qr=>{show_qr(&app,monitor.clone(),text,||review.check(&app,&window))?;Ok("QR preview opened".into())}
                Id::OpenFolder=>{
                    let path=existing_local_path(text)?;let directory=local_directory_for(&path)?;
                    review.check(&app,&window)?;
                    shell_open::folder(directory,position(),move||review.check(&app,&window))?;Ok("Opened folder".into())
                }
                Id::Reveal=>{reveal_local(text,position(),move||review.check(&app,&window))?;Ok("Revealed path".into())}
                Id::TerminalHere=>{terminal_here_local(text,position(),||review.check(&app,&window))?;Ok("PowerShell launched".into())}
                Id::OpenDocument=>{
                    let path=existing_local_path(text)?;let reviewed=files::checked_document(&path)?;
                    if !confirm_native(&app,"OpenSill — open document",&format!("Open this file in its default application?\n{}\nResolved target: {}",path.display(),reviewed.display()))?{return Ok("Cancelled".into());}
                    review.check(&app,&window)?;
                    shell_open::document(path,reviewed,position(),move||review.check(&app,&window))?;Ok("Opened document".into())
                }
                Id::Transform=>{
                    let output=transform(text,&value)?;
                    review.check(&app,&window)?;
                    if value=="json_validate"{return Ok(output);}
                    let _lease=app.state::<ActionResult>().1.acquire()?;
                    actions::publish_reviewed_text(&app,&window,monitor.clone(),output,version,&review)
                }
                _=>Err("Invalid native action".into()),
            }
        }).await.map_err(|e|e.to_string())?,
    }
}

fn open_browser(url:String,browser:&str,position:Option<(i32,i32)>,current:impl Fn()->Result<(),String>+Send+'static)->Result<(),String>{
    current()?;
    if browser.trim().is_empty(){return shell_open::url(url,position,current);}
    let path=std::path::Path::new(browser);
    let cwd=local_path::executable_directory(path)?;
    current()?;
    launch::spawn(path,Some(&cwd),&[&url],false,position,current)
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
fn reveal_local(text:&str,position:Option<(i32,i32)>,current:impl Fn()->Result<(),String>+Send+'static)->Result<(),String>{
    current()?;
    let path=existing_local_path(&text)?;
    let directory=local_directory_for(&path)?;
    if path.is_dir(){return shell_open::folder(directory,position,current);}
    shell_open::reveal(path,position,current)
}
fn terminal_here_local(text:&str,position:Option<(i32,i32)>,current:impl Fn()->Result<(),String>)->Result<(),String>{
    current()?;
    let path=existing_local_path(&text)?;
    let cwd=local_directory_for(&path)?;
    // Start a normal interactive shell, without executing selected content.
    launch::powershell(Some(&cwd),&["-NoLogo","-NoProfile"],position,current)
}
#[tauri::command]
async fn copy_text(app:tauri::AppHandle,window:tauri::WebviewWindow,text: String) -> Result<(), String> {
    require_utility(&app,&window,"utility-settings")?;
    tauri::async_runtime::spawn_blocking(move || {
        require_utility(&app,&window,"utility-settings")?;
        clipboard_write::text_checked(text,||require_utility(&app,&window,"utility-settings").is_err())
    }).await.map_err(|e| e.to_string())?
}

fn terminal(text:String,cwd:&std::path::Path,position:Option<(i32,i32)>,current:impl Fn()->Result<(),String>)->Result<(),String>{
    let payload=opensill_core::powershell_payload(&text)?;
    launch::powershell(Some(cwd),&["-NoLogo","-NoProfile","-NoExit","-EncodedCommand",&payload],position,current)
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
            if window.label()=="utility-desktop"{require_utility(&app,&window,"utility-desktop")?;}
            if let Some(review)=&review{review.check(&app,&window)?;}
            let prefs=app.state::<settings::Preferences>().shared().0;
            if app.get_webview_window(window.label()).is_none()||prefs.terminal_directory!=configured||
                (window.label()!="utility-desktop"&&(!prefs.profile(window.label()).enabled||!prefs.profile(window.label()).show_context)){
                return Err("Terminal settings or source window changed; review again".into());
            }
            if local_path::checked_directory(&cwd)?!=reviewed{return Err("Terminal directory changed; review again".into());}
            terminal(text,&cwd,launch::position(&app,monitor),||{
                ensure_running(&app)?;
                if let Some(review)=&review{review.check(&app,&window)?;}else{require_utility(&app,&window,"utility-desktop")?;}
                if app.state::<settings::Preferences>().shared().0.terminal_directory!=configured||local_path::checked_directory(&cwd)?!=reviewed{return Err("Terminal directory changed; review again".into());}
                Ok(())
            })?;
        }
        Ok(yes)
    }).await.map_err(|e| e.to_string())?
}

#[derive(Default)]
struct QrPreview(Mutex<QrStore>,utility::Busy);
#[derive(Default)]
struct QrStore{generation:u64,record:Option<QrRecord>}
struct QrRecord{svg:String,png:Vec<u8>,dib:Vec<u8>,token:String}
#[derive(serde::Serialize)]
struct QrView{svg:String,token:String}
impl QrStore{
    fn publish(&mut self,svg:String,png:Vec<u8>,dib:Vec<u8>){
        self.generation=self.generation.wrapping_add(1);
        self.record=Some(QrRecord{svg,png,dib,token:self.generation.to_string()});
    }
    fn checked(&self,token:&str)->Result<&QrRecord,String>{
        self.record.as_ref().filter(|r|r.token==token).ok_or("QR changed or closed; reload it first".into())
    }
    fn view(&self)->Result<QrView,String>{
        let r=self.record.as_ref().ok_or("QR unavailable")?;
        Ok(QrView{svg:r.svg.clone(),token:r.token.clone()})
    }
}
fn qr_pixels(text:&str)->Result<(Vec<u8>,Vec<u8>),String>{
    let image=opensill_core::qr_bitmap(text)?;
    let png=opensill_core::images::encode(&image,"png",100)?;
    let bmp=opensill_core::images::encode(&image,"bmp",100)?;
    // CF_DIB is a packed bitmap without the 14-byte BITMAPFILEHEADER.
    // The encoder receives RGB8, so no palette or external pixel data.
    if bmp.len()<54||!bmp.starts_with(b"BM"){return Err("Invalid QR bitmap".into());}
    Ok((png,bmp[14..].to_vec()))
}
fn show_qr(app:&tauri::AppHandle,monitor:Option<tauri::window::Monitor>,text:&str,current:impl Fn()->Result<(),String>)->Result<(),String>{
    let _lease=app.state::<QrPreview>().1.acquire()?;
    current()?;
    let svg=opensill_core::qr_svg(text)?;
    let (png,dib)=qr_pixels(text)?;
    current()?;
    app.state::<QrPreview>().0.lock().map_err(|_|"QR state unavailable")?.publish(svg,png,dib);
    if let Err(e)=utility::show(app,monitor,"utility-qr","qr.html","OpenSill — QR",340.,420.,true){
        app.state::<QrPreview>().0.lock().unwrap_or_else(|e|e.into_inner()).record=None;return Err(e);
    }
    Ok(())
}
#[tauri::command]
fn qr_data(app:tauri::AppHandle,window:tauri::WebviewWindow,state:tauri::State<'_,QrPreview>)->Result<QrView,String>{
    require_utility_label(window.label(),"utility-qr")?;require_current_window(&app,&window)?;
    state.0.lock().map_err(|_|"QR state unavailable")?.view()
}
fn require_qr(app:&tauri::AppHandle,window:&tauri::WebviewWindow,token:&str)->Result<(),String>{
    require_utility(app,window,"utility-qr")?;
    app.state::<QrPreview>().0.lock().map_err(|_|"QR state unavailable")?.checked(token)?;
    Ok(())
}
#[tauri::command]
async fn copy_qr(app:tauri::AppHandle,window:tauri::WebviewWindow,expected_token:String)->Result<(),String>{
    require_qr(&app,&window,&expected_token)?;
    let lease=app.state::<QrPreview>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move||{
        let _lease=lease;require_qr(&app,&window,&expected_token)?;
        use clipboard_formats::{Bundle,Part,Format};
        let bundle={
            let state=app.state::<QrPreview>();let store=state.0.lock().map_err(|_|"QR state unavailable")?;
            let r=store.checked(&expected_token)?;
            Bundle{parts:vec![Part{format:Format::Png,bytes:r.png.clone()},Part{format:Format::Dib,bytes:r.dib.clone()}]}
        };
        clipboard_write::bundle_checked(bundle,||require_qr(&app,&window,&expected_token).is_err())
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn save_qr(app:tauri::AppHandle,window:tauri::WebviewWindow,expected_token:String)->Result<Option<String>,String>{
    require_qr(&app,&window,&expected_token)?;
    let lease=app.state::<QrPreview>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move||{
        let _lease=lease;require_qr(&app,&window,&expected_token)?;
        let Some(folder)=app.dialog().file().blocking_pick_folder()else{return Ok(None);};
        let folder=folder.into_path().map_err(|e|e.to_string())?;
        require_qr(&app,&window,&expected_token)?;
        let png={
            let state=app.state::<QrPreview>();let store=state.0.lock().map_err(|_|"QR state unavailable")?;
            store.checked(&expected_token)?.png.clone()
        };
        files::write_new_checked(&folder,"OpenSill-QR","png",&png,||require_qr(&app,&window,&expected_token)).map(Some)
    }).await.map_err(|e|e.to_string())?
}
#[cfg(test)]
mod qr_export_tests{
    use super::*;
    #[test]fn export_bitmap_has_matching_png_and_native_dib_pixels(){
        use clipboard_formats::{Part,Format};
        let (png,dib)=qr_pixels("https://example.org/").unwrap();
        let a=clipboard_formats::decode_image(&Part{format:Format::Png,bytes:png.clone()}).unwrap();
        let b=clipboard_formats::decode_image(&Part{format:Format::Dib,bytes:dib.clone()}).unwrap();
        assert_eq!(a.to_rgb8(),b.to_rgb8());
        let mut state=QrStore::default();
        state.publish("first".into(),png.clone(),dib.clone());let first=state.view().unwrap();
        assert_eq!(state.checked(&first.token).unwrap().png,png);
        state.record=None;assert!(state.checked(&first.token).is_err());
        state.publish("second".into(),png,dib);
        assert!(state.checked(&first.token).is_err());assert_ne!(state.view().unwrap().token,first.token);
    }
}

/// Every private utility uses the caller's native label, never a label
/// supplied by the webview. This is a local IPC boundary, not a sandbox.
pub(crate) fn require_utility_label(actual:&str,expected:&str)->Result<(),String>{
    if actual!=expected{return Err("This command is only available from its own utility window".into());}Ok(())
}
/// Native labels can be reused after a utility or panel closes. An old
/// handle must not authorize work on its replacement. This is a local
/// lifecycle check; it does not promise that Windows never reuses HWNDs.
pub(crate) fn current_window(app:&tauri::AppHandle,window:&tauri::WebviewWindow)->bool{
    let Some(live)=app.get_webview_window(window.label())else{return false;};
    #[cfg(windows)]{
        let source=window.hwnd().ok().map(|h|h.0 as isize);
        let target=live.hwnd().ok().map(|h|h.0 as isize);
        same_native_window(source,target)
    }
    #[cfg(not(windows))]{let _=live;true}
}
#[cfg(any(windows,test))]
fn same_native_window(source:Option<isize>,target:Option<isize>)->bool{
    source.is_some_and(|handle|handle!=0)&&source==target
}
pub(crate) fn require_current_window(app:&tauri::AppHandle,window:&tauri::WebviewWindow)->Result<(),String>{
    ensure_running(app)?;
    if !current_window(app,window){return Err("Source window closed or replaced; reopen and retry".into());}Ok(())
}
pub(crate) fn require_utility(app:&tauri::AppHandle,window:&tauri::WebviewWindow,expected:&str)->Result<(),String>{
    require_utility_label(window.label(),expected)?;require_current_window(app,window)?;
    if !window.is_visible().unwrap_or(false)||window.is_minimized().unwrap_or(true){return Err("Utility window closed, hidden or minimized; reopen it and retry".into());}Ok(())
}
/// Settings and exit must remain reachable even if display reconciliation or
/// a context poll failed. Do not require a published interactive panel here.
fn require_recovery_panel(app:&tauri::AppHandle,window:&tauri::WebviewWindow)->Result<(),String>{
    require_current_window(app,window)?;
    if !window.label().starts_with("panel-")||!window.is_visible().unwrap_or(false){return Err("Only a visible panel can use this control".into());}Ok(())
}
#[tauri::command]
async fn show_history(app:tauri::AppHandle,window:tauri::WebviewWindow)->Result<(),String>{
    panel_context::require_desktop_or_widget(&app,&window,|p|p.show_clipboard)?;
    utility::show(&app,utility::anchor(&app,Some(&window)),"utility-history","history.html","OpenSill — Clipboard",470.,520.,false)
}
#[tauri::command]
fn history_enabled(app:tauri::AppHandle,window:tauri::WebviewWindow,state: tauri::State<'_, history::History>) -> Result<bool,String> {require_utility_label(window.label(),"utility-history")?;require_current_window(&app,&window)?;Ok(state.enabled())}
#[tauri::command]
fn history_available(app:tauri::AppHandle,window:tauri::WebviewWindow,state:tauri::State<'_,history::History>)->Result<bool,String>{require_utility_label(window.label(),"utility-history")?;require_current_window(&app,&window)?;Ok(state.available())}
#[tauri::command]
async fn set_history_enabled(app:tauri::AppHandle,window:tauri::WebviewWindow,state: tauri::State<'_, history::History>, enabled: bool) -> Result<(),String> {
    require_utility_label(window.label(),"utility-history")?;
    let h = state.inner().clone();
    // Opt-out must remain effective even if the user closes the window.
    if enabled{require_utility(&app,&window,"utility-history")?;}
    tauri::async_runtime::spawn_blocking(move || h.set_enabled_checked(enabled,||require_utility(&app,&window,"utility-history"))).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn history_policy(app:tauri::AppHandle,window:tauri::WebviewWindow,state:tauri::State<'_,history::History>)->Result<opensill_core::settings::HistoryPolicy,String>{require_utility_label(window.label(),"utility-history")?;require_current_window(&app,&window)?;Ok(state.policy())}
#[derive(Default)]
struct HistoryPolicySave(utility::Busy);
#[tauri::command]
async fn save_history_policy(app:tauri::AppHandle,window:tauri::WebviewWindow,policy:opensill_core::settings::HistoryPolicy)->Result<(),String>{
    require_utility(&app,&window,"utility-history")?;
    policy.validate()?;
    if !app.state::<history::History>().available(){return Err("History storage unavailable; repair settings/data directory and restart".into());}
    let lease=app.state::<HistoryPolicySave>().0.acquire()?;
    tauri::async_runtime::spawn_blocking(move||{
        let _lease=lease;
        require_utility(&app,&window,"utility-history")?;
        app.state::<settings::Preferences>().try_update_checked(|s|{s.history_policy=policy;Ok(())},||require_utility(&app,&window,"utility-history"))?;
        app.state::<history::History>().apply_policy(policy).map_err(|e|format!("Retention settings saved, but cleanup failed: {e}. Retry to apply the limits."))
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn history_revision(app:tauri::AppHandle,window:tauri::WebviewWindow,state:tauri::State<'_,history::History>)->Result<String,String>{require_utility_label(window.label(),"utility-history")?;require_current_window(&app,&window)?;Ok(state.revision().to_string())}
#[tauri::command]
async fn history_entries(app:tauri::AppHandle,window:tauri::WebviewWindow,state: tauri::State<'_, history::History>) -> Result<Vec<history::Entry>,String> {
    require_utility(&app,&window,"utility-history")?;
    let h=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move||{
        require_utility(&app,&window,"utility-history")?;
        let entries=h.entries()?;require_utility(&app,&window,"utility-history")?;Ok(entries)
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn history_search(app:tauri::AppHandle,window:tauri::WebviewWindow,state:tauri::State<'_,history::History>,query:String)->Result<Vec<history::Entry>,String>{
    require_utility(&app,&window,"utility-history")?;
    let h=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move||{
        require_utility(&app,&window,"utility-history")?;
        let entries=h.search_checked(&query,||require_utility(&app,&window,"utility-history"))?;require_utility(&app,&window,"utility-history")?;Ok(entries)
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn history_copy(app:tauri::AppHandle,window:tauri::WebviewWindow,state:tauri::State<'_,history::History>,id:i64,mode:Option<clipboard_formats::CopyMode>)->Result<(),String>{
    require_utility(&app,&window,"utility-history")?;
    let h=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move||{
        require_utility(&app,&window,"utility-history")?;
        let bundle=h.get(id)?.copy_variant(mode.unwrap_or_default())?;
        h.check_restore(id)?;
        require_utility(&app,&window,"utility-history")?;
        clipboard_write::bundle_checked(bundle,||require_utility(&app,&window,"utility-history").is_err()||h.check_restore(id).is_err())
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn history_detail(app:tauri::AppHandle,window:tauri::WebviewWindow,state:tauri::State<'_,history::History>,id:i64)->Result<clipboard_formats::Detail,String>{
    require_utility(&app,&window,"utility-history")?;
    let h=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move||{
        require_utility(&app,&window,"utility-history")?;
        let detail=h.get(id)?.detail();h.check_restore(id)?;
        require_utility(&app,&window,"utility-history")?;Ok(detail)
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn history_remove(app:tauri::AppHandle,window:tauri::WebviewWindow,state: tauri::State<'_, history::History>, id:i64) -> Result<(),String> {
    require_utility(&app,&window,"utility-history")?;
    let h=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || h.remove_checked(id,||require_utility(&app,&window,"utility-history"))).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn history_clear(app:tauri::AppHandle,window:tauri::WebviewWindow,state: tauri::State<'_, history::History>) -> Result<(),String> {
    require_utility(&app,&window,"utility-history")?;
    let h=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || h.clear_checked(||require_utility(&app,&window,"utility-history"))).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn system_history(app:tauri::AppHandle,window:tauri::WebviewWindow)->Result<(),String>{panel_context::require_widget(&app,&window,|p|p.show_windows_history)?;input::send_checked(&[0x5b,0x56],||panel_context::require_widget(&app,&window,|p|p.show_windows_history).is_ok())}

#[tauri::command]
async fn microphone(app:tauri::AppHandle,window:tauri::WebviewWindow,muted:Option<bool>,expected_device:Option<String>,state:tauri::State<'_,media_state::MediaState>)->Result<audio::Microphone,String>{
    panel_context::require_widget(&app,&window,|p|p.show_call)?;
    let Some(muted)=muted else{return state.get().microphone.ok_or("Microphone unavailable".into());};
    let state=state.inner().clone();
    let expected=expected_device.filter(|s|audio::valid_device_token(s)).ok_or("Refresh microphone before changing it")?;
    tauri::async_runtime::spawn_blocking(move||{
        panel_context::require_widget(&app,&window,|p|p.show_call)?;
        state.change_mic(muted,expected,||panel_context::require_widget(&app,&window,|p|p.show_call).is_err())
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn speaker_volume(app:tauri::AppHandle,window:tauri::WebviewWindow,state:tauri::State<'_,media_state::MediaState>,volume:Option<u8>,muted:Option<bool>,delta:Option<i8>,expected_device:Option<String>)->Result<audio::Speaker,String>{
    panel_context::require_desktop_or_widget(&app,&window,|p|p.show_media||p.show_call)?;
    if volume.is_none()&&muted.is_none()&&delta.is_none(){return state.get().speaker.ok_or("Speaker unavailable".into());}
    if !audio::valid_speaker_request(volume,muted,delta){return Err("Choose one valid speaker operation".into());}
    let state=state.inner().clone();
    let expected=expected_device.filter(|s|audio::valid_device_token(s)).ok_or("Refresh speaker before changing it")?;
    tauri::async_runtime::spawn_blocking(move||{
        panel_context::require_desktop_or_widget(&app,&window,|p|p.show_media||p.show_call)?;
        state.change_speaker(volume,muted,delta,expected,||panel_context::require_desktop_or_widget(&app,&window,|p|p.show_media||p.show_call).is_err())
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn timer_set(app:tauri::AppHandle,window:tauri::WebviewWindow,state:tauri::State<'_,timer::CallTimer>,running:bool,expected_token:String)->Result<timer::CallStatus,String>{
    panel_context::require_widget(&app,&window,|p|p.show_call)?;
    state.set(running,&expected_token)
}

fn media_action_visible(profile:&opensill_core::settings::Profile,action:&str)->bool{
    match action{
        "volume_up"|"volume_down"|"mute"=>profile.show_media||profile.show_call,
        "play"|"pause"|"play_pause"|"next"|"previous"=>profile.show_media,
        _=>false,
    }
}
#[tauri::command]
async fn media_key(app:tauri::AppHandle,window:tauri::WebviewWindow,action:String,expected_app:Option<String>,state:tauri::State<'_,media_state::MediaState>)->Result<(),String>{
    panel_context::require_widget(&app,&window,|p|media_action_visible(p,&action))?;
    let state=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move||{
        panel_context::require_widget(&app,&window,|p|media_action_visible(p,&action))?;
        if matches!(action.as_str(),"play"|"pause"|"play_pause"|"next"|"previous"){
            match state.control(&action,expected_app.as_deref(),||panel_context::require_widget(&app,&window,|p|media_action_visible(p,&action)).is_err())?{
                Some(true)=>return Ok(()),
                Some(false)=>return Err("The active media session rejected this action".into()),
                None if expected_app.is_none()&&matches!(action.as_str(),"play_pause"|"next"|"previous")=>{}, // Generic system fallback only.
                None=>return Err("Media session disappeared; refresh before retrying".into()),
            }
        }
        panel_context::require_widget(&app,&window,|p|media_action_visible(p,&action))?;
        media_key_fallback(&action,||panel_context::require_widget(&app,&window,|p|media_action_visible(p,&action)).is_ok())
    }).await.map_err(|e|e.to_string())?
}
fn media_key_fallback(action:&str,allowed:impl FnOnce()->bool)->Result<(),String>{
    let key=match action{
        "play_pause"=>0xb3,"next"=>0xb0,"previous"=>0xb1,
        "mute"=>0xad,"volume_up"=>0xaf,"volume_down"=>0xae,
        _=>return Err("Unknown media action".into())
    };
    input::send_checked(&[key],allowed)
}

#[derive(serde::Serialize)]
struct SettingsEditor{value:settings::PanelSettings,token:String,persistence_available:bool}
#[derive(Default)]
struct SettingsSave(utility::Busy);
#[tauri::command]
fn get_settings_editor(app:tauri::AppHandle,window:tauri::WebviewWindow,state:tauri::State<'_,settings::Preferences>)->Result<SettingsEditor,String>{require_utility_label(window.label(),"utility-settings")?;require_current_window(&app,&window)?;let live=state.shared().0;let token=settings::editor_token(&live);let value=settings::PanelSettings::from(live.as_ref());Ok(SettingsEditor{value,token,persistence_available:state.persistence_available()})}
#[tauri::command]
async fn save_settings(app:tauri::AppHandle,window:tauri::WebviewWindow,value:settings::PanelSettings,expected_token:String)->Result<String,String>{
    require_utility(&app,&window,"utility-settings")?;
    value.validate()?;
    let lease=app.state::<SettingsSave>().0.acquire()?;
    let clone=app.clone();
    let token=tauri::async_runtime::spawn_blocking(move ||{
        let _lease=lease;
        require_utility(&clone,&window,"utility-settings")?;
        let prefs=clone.state::<settings::Preferences>();
        let current=prefs.get();
        if settings::editor_token(&current)!=expected_token{return Err("Panel settings changed elsewhere. Reload settings before saving.".to_owned());}
        let mut proposed=current.clone();value.clone().apply(&mut proposed);proposed.validate()?;
        settings::validate_path_edits(&current,&proposed)?;
        let capture_changed=current.excluded_apps!=value.excluded_apps;
        let old=current.shortcut;
        let new=value.shortcut.clone();
        let changed=shortcut_changed(&old,&new)?;
        // Startup registration can fail when another program owns the hotkey.
        // Saving the same setting later must be able to retry registration.
        let newly_registered=!clone.global_shortcut().is_registered(new.as_str());
        if newly_registered{register_shortcut(&clone,&new)?;}
        let result=clone.state::<history::History>().capture_transition_if(capture_changed,||{
            require_utility(&clone,&window,"utility-settings")?;
            let token=prefs.update_editor_checked(&expected_token,|s|value.apply(s),||require_utility(&clone,&window,"utility-settings"))?;
            if capture_changed{
                clone.state::<clipboard::ClipboardState>().refresh();
                clone.state::<selection::SelectionState>().invalidate();
                clone.state::<panel_context::KeyboardContext>().discard_selection();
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
    panel_context::require_widget(&app,&window,|_|true)?;
    let id=window.label().to_owned();
    tauri::async_runtime::spawn_blocking(move||{
        panel_context::require_widget(&app,&window,|_|true)?;
        app.state::<settings::Preferences>().try_update_checked(|s|{s.set_panel_source(&id,prefer_selection);Ok(())},||panel_context::require_widget(&app,&window,|_|true))
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn display_info(app:tauri::AppHandle,window:tauri::WebviewWindow,state:tauri::State<'_,displays::DisplayState>)->Result<Vec<displays::DisplayInfo>,String>{require_utility_label(window.label(),"utility-settings")?;require_current_window(&app,&window)?;Ok(state.list())}
#[tauri::command]
async fn show_settings(app:tauri::AppHandle,window:tauri::WebviewWindow)->Result<(),String>{
    require_recovery_panel(&app,&window)?;
    show_settings_at(app,Some(window)).await
}
async fn show_settings_at(app:tauri::AppHandle,window:Option<tauri::WebviewWindow>)->Result<(),String>{
    utility::show(&app,utility::anchor(&app,window.as_ref()),"utility-settings","settings.html","OpenSill — Settings",560.,660.,false)
}
#[tauri::command]
async fn show_actions(app:tauri::AppHandle,window:tauri::WebviewWindow)->Result<(),String>{
    panel_context::require_desktop_or_widget(&app,&window,|_|true)?;
    utility::show(&app,utility::anchor(&app,Some(&window)),"utility-actions","actions.html","OpenSill — Custom actions",620.,700.,false)
}
#[derive(serde::Serialize)]
struct ExtensionsEditor{
    actions:Vec<opensill_core::actions::Rule>,
    plugins:Vec<opensill_core::actions::Manifest>,
    token:String,
    persistence_available:bool,
}
#[tauri::command]
fn get_extensions_editor(app:tauri::AppHandle,window:tauri::WebviewWindow,state:tauri::State<'_,settings::Preferences>)->Result<ExtensionsEditor,String>{
    require_utility_label(window.label(),"utility-actions")?;require_current_window(&app,&window)?;
    let value=state.shared().0;
    Ok(ExtensionsEditor{actions:value.actions.clone(),plugins:value.plugins.clone(),token:settings::extensions_token(&value),persistence_available:state.persistence_available()})
}
#[tauri::command]
async fn save_extensions(app:tauri::AppHandle,window:tauri::WebviewWindow,actions:Vec<opensill_core::actions::Rule>,plugins:Vec<opensill_core::actions::Manifest>,expected_token:String)->Result<String,String>{
    require_utility(&app,&window,"utility-actions")?;
    tauri::async_runtime::spawn_blocking(move||{
        require_utility(&app,&window,"utility-actions")?;
        app.state::<settings::Preferences>().update_extensions_checked(&expected_token,actions,plugins,||require_utility(&app,&window,"utility-actions"))
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn system_metrics(app:tauri::AppHandle,window:tauri::WebviewWindow,state:tauri::State<'_,desktop::Desktop>)->Result<desktop::Metrics,String>{require_utility_label(window.label(),"utility-desktop")?;require_current_window(&app,&window)?;state.metrics().ok_or("System metrics not yet available".into())}
#[tauri::command]
async fn quick_launch(app:tauri::AppHandle,window:tauri::WebviewWindow,id:String,expected_pin:Option<String>)->Result<(),String>{
    panel_context::require_desktop_or_widget(&app,&window,|p|p.show_quick_apps)?;
    let topology=app.state::<displays::DisplayState>().topology_generation();
    let monitor=utility::anchor(&app,Some(&window));
    tauri::async_runtime::spawn_blocking(move||{
        let current=||{
            panel_context::require_desktop_or_widget(&app,&window,|p|p.show_quick_apps)?;
            if app.state::<displays::DisplayState>().topology_generation()!=topology{return Err("Monitor configuration changed; choose the application again".into());}Ok(())
        };
        current()?;
        desktop::launch_configured(&app,&id,expected_pin.as_deref(),launch::position(&app,monitor),current)
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn show_desktop(app:tauri::AppHandle,window:tauri::WebviewWindow)->Result<(),String>{
    panel_context::require_widget(&app,&window,|p|p.show_desktop||p.show_countdown)?;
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
pub(crate) fn validate_result_text(text:&str)->Result<(),String>{
    if text.len()>opensill_core::MAX_COPY_TEXT||text.contains('\0'){return Err("Result contains embedded NUL or exceeds the clipboard text limit".into());}
    Ok(())
}
impl ResultSlot{
    fn replace(&mut self,text:String)->Result<(),String>{
        validate_result_text(&text)?;
        self.revision=self.revision.wrapping_add(1);self.text=Some(text);Ok(())
    }
    fn clear(&mut self){self.revision=self.revision.wrapping_add(1);self.text=None;}
    fn view(&self)->Option<ResultView>{
        Some(ResultView{token:format!("{:016x}",self.revision),text:self.text.as_ref()?.clone()})
    }
    fn copyable(&self,token:&str)->bool{token==format!("{:016x}",self.revision)&&self.text.as_ref().is_some_and(|s|!s.is_empty())}
    fn checked_text(&self,token:&str)->Option<String>{
        if !self.copyable(token){return None;}
        self.text.clone()
    }
}
#[tauri::command]
fn action_result(app:tauri::AppHandle,window:tauri::WebviewWindow,state:tauri::State<'_,ActionResult>)->Result<Option<ResultView>,String>{
    require_utility_label(window.label(),"utility-result")?;require_current_window(&app,&window)?;
    Ok(state.0.lock().map_err(|_|"Result unavailable")?.view())
}
#[tauri::command]
async fn copy_action_result(app:tauri::AppHandle,window:tauri::WebviewWindow,expected_token:String)->Result<bool,String>{
    require_utility(&app,&window,"utility-result")?;
    let lease=app.state::<ActionResult>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move||{
        let _lease=lease;
        require_utility(&app,&window,"utility-result")?;
        let state=app.state::<ActionResult>();
        let text=state.0.lock().map_err(|_|"Result unavailable")?.checked_text(&expected_token);
        let Some(text)=text else{return Ok(false);};
        // Copy the exact native value, not a textarea-normalized or stale
        // webview value. Hold the publication lease until the write finishes.
        require_utility(&app,&window,"utility-result")?;
        if state.0.lock().map_err(|_|"Result unavailable")?.checked_text(&expected_token).as_deref()!=Some(text.as_str()){return Ok(false);}
        clipboard_write::text_checked(text,||require_utility(&app,&window,"utility-result").is_err()||!state.0.lock().is_ok_and(|slot|slot.copyable(&expected_token)))?;
        Ok(true)
    }).await.map_err(|e|e.to_string())?
}
#[cfg(test)]
mod result_slot_tests{
    use super::*;
    #[test]fn result_token_is_invalidated_by_replacement_and_clear(){
        let mut slot=ResultSlot::default();assert!(slot.view().is_none());
        slot.replace("a\r\nb".into()).unwrap();let old=slot.view().unwrap();
        assert_eq!(slot.checked_text(&old.token).as_deref(),Some("a\r\nb"));
        slot.replace("new".into()).unwrap();let next=slot.view().unwrap();
        assert!(slot.checked_text(&old.token).is_none());
        assert_eq!(slot.checked_text(&next.token).as_deref(),Some("new"));
        slot.clear();assert!(slot.checked_text(&next.token).is_none());assert!(!slot.copyable(&next.token));
        slot.replace("new".into()).unwrap();assert_ne!(slot.view().unwrap().token,next.token);
    }
    #[test]fn invalid_result_does_not_replace_reviewed_text(){
        let mut slot=ResultSlot::default();slot.replace("reviewed".into()).unwrap();
        let token=slot.view().unwrap().token;
        assert!(slot.replace("a\0b".into()).is_err());
        assert!(slot.replace("я".repeat(opensill_core::MAX_COPY_TEXT/2+1)).is_err());
        assert_eq!(slot.checked_text(&token).as_deref(),Some("reviewed"));
        assert!(validate_result_text(&"x".repeat(opensill_core::MAX_COPY_TEXT)).is_ok());
    }
    #[test]fn empty_response_remains_visible_but_cannot_replace_clipboard(){
        let mut slot=ResultSlot::default();slot.replace(String::new()).unwrap();
        let view=slot.view().unwrap();assert!(view.text.is_empty());
        assert!(slot.checked_text(&view.token).is_none());
    }
}
#[tauri::command]
async fn native_history_entries(app:tauri::AppHandle,window:tauri::WebviewWindow)->Result<system_clipboard::PreviewView,String>{
    require_utility(&app,&window,"utility-history")?;
    let revision=app.state::<system_clipboard::PreviewState>().begin()?;
    tauri::async_runtime::spawn_blocking(move||{
        require_utility(&app,&window,"utility-history")?;
        let items=winrt_worker::Worker::default().history()?;
        require_utility(&app,&window,"utility-history")?;
        app.state::<system_clipboard::PreviewState>().publish(revision,items)
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn native_history_hide(app:tauri::AppHandle,window:tauri::WebviewWindow,state:tauri::State<'_,system_clipboard::PreviewState>,token:String)->Result<bool,String>{
    require_utility_label(window.label(),"utility-history")?;require_current_window(&app,&window)?;
    Ok(state.revoke(&token))
}
#[tauri::command]
async fn native_history_restore(app:tauri::AppHandle,window:tauri::WebviewWindow,id:String,token:String)->Result<(),String>{
    require_utility(&app,&window,"utility-history")?;
    tauri::async_runtime::spawn_blocking(move||{
        require_utility(&app,&window,"utility-history")?;
        let state=app.state::<system_clipboard::PreviewState>();
        state.check(&token,&id)?;
        require_utility(&app,&window,"utility-history")?;
        let result=clipboard_write::native_history_checked(&id,||require_utility(&app,&window,"utility-history").is_err()||state.check(&token,&id).is_err());
        if result.is_err(){state.revoke(&token);}
        result
    }).await.map_err(|e|e.to_string())?
}
/// Keep consent, the external request and result publication in one native review.
async fn shorten_reviewed(app:tauri::AppHandle,window:tauri::WebviewWindow,monitor:Option<tauri::window::Monitor>,selected:opensill_core::shortener::Provider,input:String,expected_version:Option<clipboard::Version>,review:actions::ReviewGuard)->Result<String,String>{
    use opensill_core::shortener;
    let host=selected.host().ok_or("URL shortening is disabled in settings")?;
    let (text,url)=shortener::request(selected,&input)?;
    let lease=app.state::<ActionResult>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move||{
        use std::time::Duration;
        let _lease=lease;
        let check=||review.check(&app,&window);
        check()?;
        if !confirm_native(&app,"OpenSill — external URL service",&format!("Send this URL to the public {host} shortening service?\n{text}"))?{return Err("Cancelled".into());}
        check()?;
        let client=reqwest::blocking::Client::builder().connect_timeout(Duration::from_secs(5)).timeout(Duration::from_secs(15)).redirect(reqwest::redirect::Policy::none()).build().map_err(|_|"HTTP client unavailable")?;
        check()?;
        let response=client.get(url).send().map_err(|_|"Shortening service unavailable")?;
        if !response.status().is_success(){return Err(format!("Shortening service HTTP {}",response.status().as_u16()));}
        let bytes=net_response::read_checked(response,4096,&check)?;
        let value=String::from_utf8(bytes).map_err(|_|"Invalid service response")?;
        let result=shortener::response(selected,&value)?;
        check()?;
        actions::publish_reviewed_text(&app,&window,monitor,result,expected_version,&review)
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn end_call(app:tauri::AppHandle,window:tauri::WebviewWindow,executable:String,target_token:String)->Result<bool,String>{
    panel_context::require_widget(&app,&window,|p|p.show_call)?;
    let control=opensill_core::calls::end_control(&executable).ok_or("No verified default shortcut for this application")?;
    let (target,pid)=panel_context::checked_target(&app,&window,Some(&target_token))?;
    if !foreground::window_executable(target).eq_ignore_ascii_case(&executable){return Err("Target application changed".into());}
    let topology=app.state::<displays::DisplayState>().topology_generation();
    tauri::async_runtime::spawn_blocking(move||{
        panel_context::require_widget(&app,&window,|p|p.show_call)?;
        if app.state::<displays::DisplayState>().topology_generation()!=topology||panel_context::checked_target(&app,&window,Some(&target_token))? != (target,pid){
            return Err("Call target or monitor changed; choose the action again".into());
        }
        let question=format!("Send {} to the active {} window?\nThis uses the application's default shortcut. It may end an active call. If you changed the app's shortcuts, cancel.",control.shortcut,executable);
        if !confirm_native(&app,control.name,&question)?{return Ok(false);}
        let allowed=||{
            let prefs=app.state::<settings::Preferences>().shared().0;
            app.state::<displays::DisplayState>().topology_generation()==topology&&current_window(&app,&window)&&prefs.profile(window.label()).enabled&&prefs.profile(window.label()).show_call&&ensure_running(&app).is_ok()
        };
        if !allowed(){return Err("Call controls or display changed; no shortcut sent".into());}
        if foreground::window_pid(target)!=Some(pid)||!foreground::restore_target(target)||!foreground::executable().eq_ignore_ascii_case(&executable){return Err("Target window lost focus; no shortcut sent".into());}
        input::send_to_target_checked(&opensill_core::actions::parse_chord(control.shortcut)?,target,pid,||allowed()&&foreground::window_executable(target).eq_ignore_ascii_case(&executable))?;
        Ok(true)
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn countdown_start(app:tauri::AppHandle,window:tauri::WebviewWindow,state:tauri::State<'_,timer::Countdown>,minutes:u32,expected_token:String)->Result<timer::CountdownStatus,String>{
    panel_context::require_desktop_or_widget(&app,&window,|p|p.show_countdown)?;
    state.start(minutes,&expected_token)
}
#[tauri::command]
fn countdown_set_paused(app:tauri::AppHandle,window:tauri::WebviewWindow,state:tauri::State<'_,timer::Countdown>,paused:bool,expected_token:String)->Result<timer::CountdownStatus,String>{
    panel_context::require_desktop_or_widget(&app,&window,|p|p.show_countdown)?;
    state.set_paused(paused,&expected_token)
}
#[tauri::command]
fn countdown_stop(app:tauri::AppHandle,window:tauri::WebviewWindow,state:tauri::State<'_,timer::Countdown>,expected_token:String)->Result<timer::CountdownStatus,String>{
    panel_context::require_desktop_or_widget(&app,&window,|p|p.show_countdown)?;
    state.stop(&expected_token)
}
#[tauri::command]
fn countdown_status(app:tauri::AppHandle,window:tauri::WebviewWindow,state:tauri::State<'_,timer::Countdown>)->Result<timer::CountdownStatus,String>{require_utility_label(window.label(),"utility-desktop")?;require_current_window(&app,&window)?;Ok(state.status())}
#[tauri::command]
fn quit(app:tauri::AppHandle,window:tauri::WebviewWindow)->Result<(),String>{require_recovery_panel(&app,&window)?;quit_at(app);Ok(())}
pub(crate) fn quit_at(app: tauri::AppHandle) {app.state::<Lifecycle>().quitting.store(true,Ordering::Release);let handle=app.clone();let _=app.run_on_main_thread(move||{appbar::remove_all();handle.exit(0);});}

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
    if std::env::args_os().nth(1).is_some_and(|v|v=="--opensill-explorer-worker"){
        std::process::exit(if explorer_worker::serve().is_ok(){0}else{1});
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
        .invoke_handler(tauri::generate_handler![run_builtin, panel_context::panel_context, panel_context::validate_panel_context, refresh_context, clipboard_enabled, set_clipboard_enabled, set_selection_enabled, files::image_output_available, files::reveal_output, files::output_file_action, files::copy_output_paths, copy_text, qr_data, copy_qr, save_qr, confirm_terminal, show_history, history_enabled, history_available, set_history_enabled, history_entries, history_revision, history_policy, save_history_policy, history_search, history_copy, history_detail, history_remove, history_clear, system_history, microphone, speaker_volume, timer_set, media_key, get_settings_editor, save_settings, settings::choose_setting_path, set_panel_source, display_info, show_settings, files::show_files, files::choose_images, files::append_images, files::image_files, files::edit_image_batch, files::preview_image_file, files::cancel_image_operation, files::image_operation_progress, files::process_images, ai::show_ai_settings, ai::ai_seed, ai::ai_store_key, ai::ai_delete_key, ai::ai_key_status, ai::ai_run, ai::ai_cancel, ai::ai_copy_result, ai::get_ai_config, ai::save_ai_config, actions::run_action, actions::import_manifest, actions::validate_rule, actions::preview_custom_rule, actions::choose_action_executable, actions::export_manifest, show_actions, get_extensions_editor, save_extensions, system_metrics, quick_launch, diagnostics::diagnostics, desktop::quick_apps, desktop::choose_quick_app, desktop::add_quick_app, desktop::edit_quick_app, desktop::remove_quick_app, desktop::move_quick_app, show_desktop, files::ocr_languages, files::recognize_images, files::copy_ocr_text, files::save_ocr_text, files::selected_paths, files::selected_path_action, files::selected_subset_action, action_result, copy_action_result, native_history_entries, native_history_hide, native_history_restore, end_call, countdown_start, countdown_set_paused, countdown_stop, countdown_status, quit])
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
                    "utility-qr"=>app.state::<QrPreview>().0.lock().unwrap_or_else(|e|e.into_inner()).record=None,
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
            app.state::<desktop::Desktop>().start(app.handle().clone());
            timer::Countdown::worker(app.handle().clone());
            app.state::<media_state::MediaState>().start(app.handle().clone());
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

#[cfg(test)]
mod media_scope_tests{
    use super::*;
    #[test]fn call_only_profiles_can_control_speaker_without_enabling_playback(){
        let mut p=opensill_core::settings::Profile::default();p.show_media=false;p.show_call=true;
        for action in ["volume_up","volume_down","mute"]{assert!(media_action_visible(&p,action));}
        for action in ["play","pause","play_pause","next","previous","invalid"]{assert!(!media_action_visible(&p,action));}
        p.show_call=false;assert!(!media_action_visible(&p,"volume_up"));
        p.show_media=true;assert!(media_action_visible(&p,"volume_up"));assert!(media_action_visible(&p,"play"));assert!(!media_action_visible(&p,"invalid"));
    }
}

#[cfg(test)]
mod native_window_identity_tests{
    use super::*;
    #[test]fn native_window_identity_rejects_missing_replaced_and_null_handles(){
        assert!(same_native_window(Some(10),Some(10)));
        assert!(!same_native_window(Some(10),Some(11)));
        assert!(!same_native_window(None,None));
        assert!(!same_native_window(Some(0),Some(0)));
        assert!(!same_native_window(Some(10),None));
        assert!(!same_native_window(None,Some(10)));
    }
}
