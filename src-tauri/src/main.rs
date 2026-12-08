#![recursion_limit = "512"]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod actions;
mod ai;
mod appbar;
mod audio;
mod clipboard;
mod clipboard_formats;
mod clipboard_listener;
mod clipboard_worker;
mod clipboard_write;
mod desktop;
mod diagnostics;
mod display_listener;
mod displays;
mod explorer_worker;
mod files;
mod foreground;
mod history;
mod history_commands;
mod image_operations;
mod input;
mod launch;
mod local_path;
mod media_state;
mod net_response;
mod panel_context;
mod plugin_job;
mod plugin_rpc;
mod qr;
mod selected_paths;
mod selection;
mod selection_worker;
mod settings;
mod shell_open;
mod system_clipboard;
mod timer;
mod tray;
mod utility;
mod widget_commands;
mod winrt;
mod winrt_worker;
mod worker_ipc;
use opensill_core::{safe_http_url, transform, translation_url};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use tauri::Manager;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

#[tauri::command]
fn set_selection_enabled(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, selection::SelectionState>,
    enabled: bool,
) -> Result<(), String> {
    panel_context::require_widget(&app, &window, |_| true)?;
    state.set_enabled(enabled);
    if !enabled {
        app.state::<panel_context::KeyboardContext>()
            .discard_selection();
    }
    Ok(())
}

#[tauri::command]
async fn refresh_context(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, clipboard::ClipboardState>,
    selected: tauri::State<'_, selection::SelectionState>,
    history: tauri::State<'_, history::History>,
) -> Result<(), String> {
    require_recovery_panel(&app, &window)?;
    let state = state.inner().clone();
    let selected = selected.inner().clone();
    let history = history.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        history.capture_transition(|| {
            require_recovery_panel(&app, &window)?;
            state.refresh();
            selected.invalidate();
            app.state::<panel_context::KeyboardContext>()
                .discard_selection();
            Ok(())
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
fn clipboard_enabled(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, clipboard::ClipboardState>,
) -> Result<bool, String> {
    require_utility_label(window.label(), "utility-history")?;
    require_current_window(&app, &window)?;
    Ok(state.enabled())
}
#[tauri::command]
async fn set_clipboard_enabled(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, clipboard::ClipboardState>,
    history: tauri::State<'_, history::History>,
    enabled: bool,
) -> Result<(), String> {
    panel_context::require_widget(&app, &window, |_| true)?;
    let state = state.inner().clone();
    let history = history.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        history.capture_transition(|| {
            panel_context::require_widget(&app, &window, |_| true)?;
            state.set_enabled(enabled);
            Ok(())
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Native dispatch for built-ins. The webview sends only the reviewed action ID,
/// value and snapshot identity; selected text and paths are resolved in Rust.
#[tauri::command]
async fn run_builtin(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    id: opensill_core::builtins::Id,
    value: String,
    expected_context: String,
    expected_version: Option<clipboard::Version>,
) -> Result<String, String> {
    use opensill_core::builtins::Id;
    let (prefs, revision) = app.state::<settings::Preferences>().shared();
    let mut review = actions::ReviewGuard::builtin(&app, window.label(), revision);
    let baseline = clipboard::version();
    let context =
        panel_context::checked_builtin_context(&app, &window, &expected_context, id, &value)?;
    review.bind_snapshot(&context.snapshot);
    review.check(&app, &window)?;
    let snapshot = context.snapshot;
    let version = clipboard::reviewed_output_version(
        &snapshot,
        expected_version,
        baseline.as_ref(),
        clipboard::version().as_ref(),
    );
    let monitor = utility::anchor(&app, Some(&window));
    match id {
        Id::Ai => {
            let opened = ai::show_ai_with_instruction(
                app,
                monitor,
                snapshot.text,
                value,
                Some((window, review)),
            )
            .await?;
            Ok(if opened {
                "AI editor opened"
            } else {
                "Cancelled"
            }
            .into())
        }
        Id::Terminal => {
            let ran = confirm_terminal_reviewed(
                app,
                window,
                snapshot.text,
                context.target_token,
                Some(review),
            )
            .await?;
            Ok(if ran {
                "PowerShell launched"
            } else {
                "Cancelled"
            }
            .into())
        }
        Id::Shorten => {
            shorten_reviewed(
                app,
                window,
                monitor,
                prefs.shortener,
                snapshot.text,
                version,
                review,
            )
            .await
        }
        Id::Explorer => {
            let target = context.target_token.ok_or("Explorer target unavailable")?;
            selected_paths::explorer_paths(app, window, target, review).await?;
            Ok("Explorer selection opened".into())
        }
        Id::ClipboardFiles => {
            selected_paths::clipboard_paths(app, window, snapshot, review).await?;
            Ok("Clipboard paths opened".into())
        }
        Id::Images => {
            let paths = if value == "clipboard" {
                snapshot.files.clone()
            } else {
                vec![opensill_core::unquote_path(&snapshot.text).to_owned()]
            };
            let opened = files::context_images(app, window, paths, snapshot, review).await?;
            Ok(if opened {
                "Image tools opened"
            } else {
                "Cancelled"
            }
            .into())
        }
        Id::ClipboardImage => {
            let opened = files::clipboard_image_tools(app, window, snapshot, review).await?;
            Ok(if opened {
                "Image tools opened"
            } else {
                "Cancelled"
            }
            .into())
        }
        Id::SaveImage => {
            let path = files::save_clipboard_image(app, window, snapshot, review).await?;
            Ok(path
                .map(|p| format!("Saved: {p}"))
                .unwrap_or_else(|| "Cancelled".into()))
        }
        Id::Copy
        | Id::CopyPaths
        | Id::Translate
        | Id::OpenLink
        | Id::GitHub
        | Id::Qr
        | Id::OpenFolder
        | Id::Reveal
        | Id::TerminalHere
        | Id::OpenDocument
        | Id::Transform => tauri::async_runtime::spawn_blocking(move || {
            panel_context::checked_builtin_context(&app, &window, &expected_context, id, &value)?;
            review.check(&app, &window)?;
            let position = || launch::position(&app, monitor.clone());
            let text = &snapshot.text;
            match id {
                Id::Copy | Id::CopyPaths => {
                    let output = if id == Id::Copy {
                        text.to_string()
                    } else {
                        snapshot.files.join("\n")
                    };
                    let _lease = app.state::<ActionResult>().1.acquire()?;
                    actions::publish_reviewed_text(
                        &app,
                        &window,
                        monitor.clone(),
                        output,
                        version,
                        &review,
                    )
                }
                Id::Translate => {
                    let url = translation_url(text, &value)?;
                    review.check(&app, &window)?;
                    open_browser(url, &prefs.browser, position(), move || {
                        review.check(&app, &window)
                    })?;
                    Ok("Opened Google Translate".into())
                }
                Id::OpenLink | Id::GitHub => {
                    let url = if id == Id::GitHub {
                        opensill_core::builtins::github_destination(text, &value)?
                    } else {
                        safe_http_url(text)?
                    };
                    review.check(&app, &window)?;
                    open_browser(url, &prefs.browser, position(), move || {
                        review.check(&app, &window)
                    })?;
                    Ok("Opened URL".into())
                }
                Id::Qr => {
                    qr::show_qr(&app, monitor.clone(), text, || review.check(&app, &window))?;
                    Ok("QR preview opened".into())
                }
                Id::OpenFolder => {
                    let path = existing_local_path(text)?;
                    let directory = local_directory_for(&path)?;
                    review.check(&app, &window)?;
                    shell_open::folder(directory, position(), move || review.check(&app, &window))?;
                    Ok("Opened folder".into())
                }
                Id::Reveal => {
                    reveal_local(text, position(), move || review.check(&app, &window))?;
                    Ok("Revealed path".into())
                }
                Id::TerminalHere => {
                    terminal_here_local(text, position(), || review.check(&app, &window))?;
                    Ok("PowerShell launched".into())
                }
                Id::OpenDocument => {
                    let path = existing_local_path(text)?;
                    let reviewed = local_path::checked_document(&path)?;
                    if !confirm_native(
                        &app,
                        "OpenSill — open document",
                        &format!(
                            "Open this file in its default application?\n{}\nResolved target: {}",
                            path.display(),
                            reviewed.display()
                        ),
                    )? {
                        return Ok("Cancelled".into());
                    }
                    review.check(&app, &window)?;
                    shell_open::document(path, reviewed, position(), move || {
                        review.check(&app, &window)
                    })?;
                    Ok("Opened document".into())
                }
                Id::Transform => {
                    let output = transform(text, &value)?;
                    review.check(&app, &window)?;
                    if value == "json_validate" {
                        return Ok(output);
                    }
                    let _lease = app.state::<ActionResult>().1.acquire()?;
                    actions::publish_reviewed_text(
                        &app,
                        &window,
                        monitor.clone(),
                        output,
                        version,
                        &review,
                    )
                }
                _ => Err("Invalid native action".into()),
            }
        })
        .await
        .map_err(|e| e.to_string())?,
    }
}

fn open_browser(
    url: String,
    browser: &str,
    position: Option<(i32, i32)>,
    current: impl Fn() -> Result<(), String> + Send + 'static,
) -> Result<(), String> {
    current()?;
    if browser.trim().is_empty() {
        return shell_open::url(url, position, current);
    }
    let path = std::path::Path::new(browser);
    let cwd = local_path::executable_directory(path)?;
    current()?;
    launch::spawn(path, Some(&cwd), &[&url], false, position, current)
}
fn existing_local_path(text: &str) -> Result<std::path::PathBuf, String> {
    let text = opensill_core::unquote_path(text);
    let path = std::path::PathBuf::from(text);
    if !local_path::existing(&path) || text.chars().any(char::is_control) {
        return Err("Choose an existing local absolute path".into());
    }
    Ok(path)
}
/// Revalidate the actual directory we will open, not only the selected
/// file: a reparse point can lead from a different parent back to a local file.
fn local_directory_for(path: &std::path::Path) -> Result<std::path::PathBuf, String> {
    let directory = if path.is_dir() {
        path
    } else if path.is_file() {
        path.parent().ok_or("No parent directory")?
    } else {
        return Err("Path is not a file or directory".into());
    };
    if !local_path::existing(directory) || !directory.is_dir() {
        return Err("Directory no longer available locally".into());
    }
    Ok(directory.to_owned())
}
fn reveal_local(
    text: &str,
    position: Option<(i32, i32)>,
    current: impl Fn() -> Result<(), String> + Send + 'static,
) -> Result<(), String> {
    current()?;
    let path = existing_local_path(&text)?;
    let directory = local_directory_for(&path)?;
    if path.is_dir() {
        return shell_open::folder(directory, position, current);
    }
    shell_open::reveal(path, position, current)
}
fn terminal_here_local(
    text: &str,
    position: Option<(i32, i32)>,
    current: impl Fn() -> Result<(), String>,
) -> Result<(), String> {
    current()?;
    let path = existing_local_path(&text)?;
    let cwd = local_directory_for(&path)?;
    // Start a normal interactive shell, without executing selected content.
    launch::powershell(Some(&cwd), &["-NoLogo", "-NoProfile"], position, current)
}
#[tauri::command]
async fn copy_text(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    text: String,
) -> Result<(), String> {
    require_utility(&app, &window, "utility-settings")?;
    tauri::async_runtime::spawn_blocking(move || {
        require_utility(&app, &window, "utility-settings")?;
        clipboard_write::text_checked(text, || {
            require_utility(&app, &window, "utility-settings").is_err()
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

fn terminal(
    text: String,
    cwd: &std::path::Path,
    position: Option<(i32, i32)>,
    current: impl Fn() -> Result<(), String>,
) -> Result<(), String> {
    let payload = opensill_core::powershell_payload(&text)?;
    launch::powershell(
        Some(cwd),
        &[
            "-NoLogo",
            "-NoProfile",
            "-NoExit",
            "-EncodedCommand",
            &payload,
        ],
        position,
        current,
    )
}

#[derive(Default)]
struct DialogBusy(AtomicBool);
#[derive(Default)]
struct Lifecycle {
    tray_ready: AtomicBool,
    quitting: AtomicBool,
}
struct DialogGuard<'a>(&'a AtomicBool);
impl Drop for DialogGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// One explicit native approval at a time across every monitor and utility.
fn validate_native_preview(text: &str) -> Result<(), String> {
    if !opensill_core::reviewable_confirmation(text) {
        return Err(
            "Confirmation contains hidden or ambiguous characters; review the original value first"
                .into(),
        );
    }
    // Never truncate an approval. A native message box is not a scrollable
    // document viewer; reject unusually long/multiline values instead.
    if text.encode_utf16().count() > 3000 || text.lines().count() > 32 {
        return Err("Confirmation is too long to review safely; shorten the input or use a shorter local path".into());
    }
    Ok(())
}
fn ensure_running(app: &tauri::AppHandle) -> Result<(), String> {
    if app.state::<Lifecycle>().quitting.load(Ordering::Acquire) {
        Err("OpenSill is shutting down; action cancelled".into())
    } else {
        Ok(())
    }
}
fn confirm_native(app: &tauri::AppHandle, title: &str, text: &str) -> Result<bool, String> {
    ensure_running(app)?;
    validate_native_preview(text)?;
    let state = app.state::<DialogBusy>();
    if state.0.swap(true, Ordering::AcqRel) {
        return Err("A confirmation is already open; retry after closing it".into());
    }
    let _guard = DialogGuard(&state.0);
    let yes = app
        .dialog()
        .message(text)
        .title(title)
        .buttons(MessageDialogButtons::YesNo)
        .blocking_show();
    if yes {
        ensure_running(app)?;
    }
    Ok(yes)
}

#[tauri::command]
async fn confirm_terminal(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    text: String,
    target_token: Option<String>,
) -> Result<bool, String> {
    require_utility_label(window.label(), "utility-desktop")?;
    if target_token.is_some() {
        return Err("Desktop commands cannot select an external target".into());
    }
    confirm_terminal_reviewed(app, window, text, target_token, None).await
}
pub(crate) async fn confirm_terminal_reviewed(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    text: String,
    target_token: Option<String>,
    review: Option<actions::ReviewGuard>,
) -> Result<bool, String> {
    panel_context::require_desktop_or_widget(&app, &window, |p| p.show_context)?;
    // A real native confirmation is mandatory; webview cannot pass a boolean to bypass it.
    if !opensill_core::reviewable_command(&text) {
        return Err(
            "Command preview supports 1–500 characters, without hidden control characters".into(),
        );
    }
    let monitor = utility::anchor(&app, Some(&window));
    let explorer = match target_token.as_deref() {
        Some(token) => Some(panel_context::checked_target(&app, &window, Some(token))?),
        None => None,
    }
    .filter(|(hwnd, _)| foreground::window_executable(*hwnd).eq_ignore_ascii_case("explorer.exe"));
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
                let folder = selected_paths::explorer_folder(hwnd, pid)?;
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

/// Every private utility uses the caller's native label, never a label
/// supplied by the webview. This is a local IPC boundary, not a sandbox.
pub(crate) fn require_utility_label(actual: &str, expected: &str) -> Result<(), String> {
    if actual != expected {
        return Err("This command is only available from its own utility window".into());
    }
    Ok(())
}
/// Native labels can be reused after a utility or panel closes. An old
/// handle must not authorize work on its replacement. This is a local
/// lifecycle check; it does not promise that Windows never reuses HWNDs.
pub(crate) fn current_window(app: &tauri::AppHandle, window: &tauri::WebviewWindow) -> bool {
    let Some(live) = app.get_webview_window(window.label()) else {
        return false;
    };
    #[cfg(windows)]
    {
        let source = window.hwnd().ok().map(|h| h.0 as isize);
        let target = live.hwnd().ok().map(|h| h.0 as isize);
        same_native_window(source, target)
    }
    #[cfg(not(windows))]
    {
        let _ = live;
        true
    }
}
#[cfg(any(windows, test))]
fn same_native_window(source: Option<isize>, target: Option<isize>) -> bool {
    source.is_some_and(|handle| handle != 0) && source == target
}
pub(crate) fn require_current_window(
    app: &tauri::AppHandle,
    window: &tauri::WebviewWindow,
) -> Result<(), String> {
    ensure_running(app)?;
    if !current_window(app, window) {
        return Err("Source window closed or replaced; reopen and retry".into());
    }
    Ok(())
}
pub(crate) fn require_utility(
    app: &tauri::AppHandle,
    window: &tauri::WebviewWindow,
    expected: &str,
) -> Result<(), String> {
    require_utility_label(window.label(), expected)?;
    require_current_window(app, window)?;
    if !window.is_visible().unwrap_or(false) || window.is_minimized().unwrap_or(true) {
        return Err("Utility window closed, hidden or minimized; reopen it and retry".into());
    }
    Ok(())
}
/// Settings and exit must remain reachable even if display reconciliation or
/// a context poll failed. Do not require a published interactive panel here.
fn require_recovery_panel(
    app: &tauri::AppHandle,
    window: &tauri::WebviewWindow,
) -> Result<(), String> {
    require_current_window(app, window)?;
    if !window.label().starts_with("panel-") || !window.is_visible().unwrap_or(false) {
        return Err("Only a visible panel can use this control".into());
    }
    Ok(())
}
#[derive(serde::Serialize)]
struct SettingsEditor {
    value: settings::PanelSettings,
    token: String,
    persistence_available: bool,
}
#[derive(Default)]
struct SettingsSave(utility::Busy);
#[tauri::command]
fn get_settings_editor(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, settings::Preferences>,
) -> Result<SettingsEditor, String> {
    require_utility_label(window.label(), "utility-settings")?;
    require_current_window(&app, &window)?;
    let live = state.shared().0;
    let token = settings::editor_token(&live);
    let value = settings::PanelSettings::from(live.as_ref());
    Ok(SettingsEditor {
        value,
        token,
        persistence_available: state.persistence_available(),
    })
}
#[tauri::command]
async fn save_settings(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    value: settings::PanelSettings,
    expected_token: String,
) -> Result<String, String> {
    require_utility(&app, &window, "utility-settings")?;
    value.validate()?;
    let lease = app.state::<SettingsSave>().0.acquire()?;
    let clone = app.clone();
    let token = tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        require_utility(&clone, &window, "utility-settings")?;
        let prefs = clone.state::<settings::Preferences>();
        let current = prefs.get();
        if settings::editor_token(&current) != expected_token {
            return Err(
                "Panel settings changed elsewhere. Reload settings before saving.".to_owned(),
            );
        }
        let mut proposed = current.clone();
        value.clone().apply(&mut proposed);
        proposed.validate()?;
        settings::validate_path_edits(&current, &proposed)?;
        let capture_changed = current.excluded_apps != value.excluded_apps;
        let old = current.shortcut;
        let new = value.shortcut.clone();
        let changed = shortcut_changed(&old, &new)?;
        // Startup registration can fail when another program owns the hotkey.
        // Saving the same setting later must be able to retry registration.
        let newly_registered = !clone.global_shortcut().is_registered(new.as_str());
        if newly_registered {
            register_shortcut(&clone, &new)?;
        }
        let result =
            clone
                .state::<history::History>()
                .capture_transition_if(capture_changed, || {
                    require_utility(&clone, &window, "utility-settings")?;
                    let token = prefs.update_editor_checked(
                        &expected_token,
                        |s| value.apply(s),
                        || require_utility(&clone, &window, "utility-settings"),
                    )?;
                    if capture_changed {
                        clone.state::<clipboard::ClipboardState>().refresh();
                        clone.state::<selection::SelectionState>().invalidate();
                        clone
                            .state::<panel_context::KeyboardContext>()
                            .discard_selection();
                    }
                    Ok(token)
                });
        if result.is_err() && newly_registered {
            if let Err(e) = clone.global_shortcut().unregister(new.as_str()) {
                eprintln!("Shortcut rollback: {e}");
            }
        }
        if result.is_ok() && changed {
            if let Err(e) = clone.global_shortcut().unregister(old.as_str()) {
                eprintln!("Old shortcut cleanup: {e}");
            }
        }
        result
    })
    .await
    .map_err(|e| e.to_string())??;
    let handle = app.clone();
    if let Err(e) = app.run_on_main_thread(move || {
        if let Err(e) = displays::reconcile(&handle) {
            eprintln!("Settings display update: {e}");
        }
    }) {
        eprintln!("Settings saved; display update scheduling failed: {e}");
    }
    Ok(token)
}
#[tauri::command]
async fn set_panel_source(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    prefer_selection: bool,
) -> Result<(), String> {
    panel_context::require_widget(&app, &window, |_| true)?;
    let id = window.label().to_owned();
    tauri::async_runtime::spawn_blocking(move || {
        panel_context::require_widget(&app, &window, |_| true)?;
        app.state::<settings::Preferences>().try_update_checked(
            |s| {
                s.set_panel_source(&id, prefer_selection);
                Ok(())
            },
            || panel_context::require_widget(&app, &window, |_| true),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
fn display_info(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, displays::DisplayState>,
) -> Result<Vec<displays::DisplayInfo>, String> {
    require_utility_label(window.label(), "utility-settings")?;
    require_current_window(&app, &window)?;
    Ok(state.list())
}
#[tauri::command]
async fn show_settings(app: tauri::AppHandle, window: tauri::WebviewWindow) -> Result<(), String> {
    require_recovery_panel(&app, &window)?;
    show_settings_at(app, Some(window)).await
}
async fn show_settings_at(
    app: tauri::AppHandle,
    window: Option<tauri::WebviewWindow>,
) -> Result<(), String> {
    utility::show(
        &app,
        utility::anchor(&app, window.as_ref()),
        "utility-settings",
        "settings.html",
        "OpenSill — Settings",
        900.,
        720.,
        false,
    )
}
#[tauri::command]
async fn show_actions(app: tauri::AppHandle, window: tauri::WebviewWindow) -> Result<(), String> {
    if window.label() == "utility-settings" {
        require_utility(&app, &window, "utility-settings")?;
    } else {
        panel_context::require_desktop_or_widget(&app, &window, |_| true)?;
    }
    utility::show(
        &app,
        utility::anchor(&app, Some(&window)),
        "utility-actions",
        "actions.html",
        "OpenSill — Custom actions",
        620.,
        700.,
        false,
    )
}
#[derive(serde::Serialize)]
struct ExtensionsEditor {
    actions: Vec<opensill_core::actions::Rule>,
    plugins: Vec<opensill_core::actions::Manifest>,
    token: String,
    persistence_available: bool,
}
#[tauri::command]
fn get_extensions_editor(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, settings::Preferences>,
) -> Result<ExtensionsEditor, String> {
    require_utility_label(window.label(), "utility-actions")?;
    require_current_window(&app, &window)?;
    let value = state.shared().0;
    Ok(ExtensionsEditor {
        actions: value.actions.clone(),
        plugins: value.plugins.clone(),
        token: settings::extensions_token(&value),
        persistence_available: state.persistence_available(),
    })
}
#[tauri::command]
async fn save_extensions(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    actions: Vec<opensill_core::actions::Rule>,
    plugins: Vec<opensill_core::actions::Manifest>,
    expected_token: String,
) -> Result<String, String> {
    require_utility(&app, &window, "utility-actions")?;
    tauri::async_runtime::spawn_blocking(move || {
        require_utility(&app, &window, "utility-actions")?;
        app.state::<settings::Preferences>()
            .update_extensions_checked(&expected_token, actions, plugins, || {
                require_utility(&app, &window, "utility-actions")
            })
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
fn system_metrics(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, desktop::Desktop>,
) -> Result<desktop::Metrics, String> {
    require_utility_label(window.label(), "utility-desktop")?;
    require_current_window(&app, &window)?;
    state
        .metrics()
        .ok_or("System metrics not yet available".into())
}
#[tauri::command]
async fn quick_launch(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    id: String,
    expected_pin: Option<String>,
) -> Result<(), String> {
    panel_context::require_desktop_or_widget(&app, &window, |p| p.show_quick_apps)?;
    let topology = app.state::<displays::DisplayState>().topology_generation();
    let monitor = utility::anchor(&app, Some(&window));
    tauri::async_runtime::spawn_blocking(move || {
        let current = || {
            panel_context::require_desktop_or_widget(&app, &window, |p| p.show_quick_apps)?;
            if app.state::<displays::DisplayState>().topology_generation() != topology {
                return Err("Monitor configuration changed; choose the application again".into());
            }
            Ok(())
        };
        current()?;
        desktop::launch_configured(
            &app,
            &id,
            expected_pin.as_deref(),
            launch::position(&app, monitor),
            current,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn show_desktop(app: tauri::AppHandle, window: tauri::WebviewWindow) -> Result<(), String> {
    panel_context::require_widget(&app, &window, |p| p.show_desktop || p.show_countdown)?;
    utility::show(
        &app,
        utility::anchor(&app, Some(&window)),
        "utility-desktop",
        "desktop.html",
        "OpenSill — Desktop",
        450.,
        560.,
        false,
    )
}
fn shortcut_changed(old: &str, new: &str) -> Result<bool, String> {
    let new = new.parse::<Shortcut>().map_err(|e| e.to_string())?;
    Ok(old.parse::<Shortcut>().ok().as_ref() != Some(&new))
}
fn register_shortcut(app: &tauri::AppHandle, key: &str) -> Result<(), String> {
    app.global_shortcut()
        .on_shortcut(key, |handle, shortcut, event| {
            if event.state == ShortcutState::Pressed
                && handle
                    .state::<settings::Preferences>()
                    .shared()
                    .0
                    .shortcut
                    .parse::<Shortcut>()
                    .ok()
                    .as_ref()
                    == Some(shortcut)
            {
                let app = handle.clone();
                let target = app.clone();
                let _ = app.run_on_main_thread(move || displays::keyboard_focus(&target));
            }
        })
        .map_err(|e| e.to_string())
}
#[derive(Default)]
struct ActionResult(Mutex<ResultSlot>, utility::Busy);
#[derive(Default)]
struct ResultSlot {
    revision: u64,
    text: Option<String>,
}
#[derive(serde::Serialize)]
struct ResultView {
    token: String,
    text: String,
}
pub(crate) fn validate_result_text(text: &str) -> Result<(), String> {
    if text.len() > opensill_core::MAX_COPY_TEXT || text.contains('\0') {
        return Err("Result contains embedded NUL or exceeds the clipboard text limit".into());
    }
    Ok(())
}
impl ResultSlot {
    fn replace(&mut self, text: String) -> Result<(), String> {
        validate_result_text(&text)?;
        self.revision = self.revision.wrapping_add(1);
        self.text = Some(text);
        Ok(())
    }
    fn clear(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.text = None;
    }
    fn view(&self) -> Option<ResultView> {
        Some(ResultView {
            token: format!("{:016x}", self.revision),
            text: self.text.as_ref()?.clone(),
        })
    }
    fn copyable(&self, token: &str) -> bool {
        token == format!("{:016x}", self.revision)
            && self.text.as_ref().is_some_and(|s| !s.is_empty())
    }
    fn checked_text(&self, token: &str) -> Option<String> {
        if !self.copyable(token) {
            return None;
        }
        self.text.clone()
    }
}
#[tauri::command]
fn action_result(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, ActionResult>,
) -> Result<Option<ResultView>, String> {
    require_utility_label(window.label(), "utility-result")?;
    require_current_window(&app, &window)?;
    Ok(state.0.lock().map_err(|_| "Result unavailable")?.view())
}
#[tauri::command]
async fn copy_action_result(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    expected_token: String,
) -> Result<bool, String> {
    require_utility(&app, &window, "utility-result")?;
    let lease = app.state::<ActionResult>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        require_utility(&app, &window, "utility-result")?;
        let state = app.state::<ActionResult>();
        let text = state
            .0
            .lock()
            .map_err(|_| "Result unavailable")?
            .checked_text(&expected_token);
        let Some(text) = text else {
            return Ok(false);
        };
        // Copy the exact native value, not a textarea-normalized or stale
        // webview value. Hold the publication lease until the write finishes.
        require_utility(&app, &window, "utility-result")?;
        if state
            .0
            .lock()
            .map_err(|_| "Result unavailable")?
            .checked_text(&expected_token)
            .as_deref()
            != Some(text.as_str())
        {
            return Ok(false);
        }
        clipboard_write::text_checked(text, || {
            require_utility(&app, &window, "utility-result").is_err()
                || !state
                    .0
                    .lock()
                    .is_ok_and(|slot| slot.copyable(&expected_token))
        })?;
        Ok(true)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[cfg(test)]
mod result_slot_tests {
    use super::*;
    #[test]
    fn result_token_is_invalidated_by_replacement_and_clear() {
        let mut slot = ResultSlot::default();
        assert!(slot.view().is_none());
        slot.replace("a\r\nb".into()).unwrap();
        let old = slot.view().unwrap();
        assert_eq!(slot.checked_text(&old.token).as_deref(), Some("a\r\nb"));
        slot.replace("new".into()).unwrap();
        let next = slot.view().unwrap();
        assert!(slot.checked_text(&old.token).is_none());
        assert_eq!(slot.checked_text(&next.token).as_deref(), Some("new"));
        slot.clear();
        assert!(slot.checked_text(&next.token).is_none());
        assert!(!slot.copyable(&next.token));
        slot.replace("new".into()).unwrap();
        assert_ne!(slot.view().unwrap().token, next.token);
    }
    #[test]
    fn invalid_result_does_not_replace_reviewed_text() {
        let mut slot = ResultSlot::default();
        slot.replace("reviewed".into()).unwrap();
        let token = slot.view().unwrap().token;
        assert!(slot.replace("a\0b".into()).is_err());
        assert!(slot
            .replace("я".repeat(opensill_core::MAX_COPY_TEXT / 2 + 1))
            .is_err());
        assert_eq!(slot.checked_text(&token).as_deref(), Some("reviewed"));
        assert!(validate_result_text(&"x".repeat(opensill_core::MAX_COPY_TEXT)).is_ok());
    }
    #[test]
    fn empty_response_remains_visible_but_cannot_replace_clipboard() {
        let mut slot = ResultSlot::default();
        slot.replace(String::new()).unwrap();
        let view = slot.view().unwrap();
        assert!(view.text.is_empty());
        assert!(slot.checked_text(&view.token).is_none());
    }
}
/// Keep consent, the external request and result publication in one native review.
async fn shorten_reviewed(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    monitor: Option<tauri::window::Monitor>,
    selected: opensill_core::shortener::Provider,
    input: String,
    expected_version: Option<clipboard::Version>,
    review: actions::ReviewGuard,
) -> Result<String, String> {
    use opensill_core::shortener;
    let host = selected
        .host()
        .ok_or("URL shortening is disabled in settings")?;
    let (text, url) = shortener::request(selected, &input)?;
    let lease = app.state::<ActionResult>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move || {
        use std::time::Duration;
        let _lease = lease;
        let check = || review.check(&app, &window);
        check()?;
        if !confirm_native(
            &app,
            "OpenSill — external URL service",
            &format!("Send this URL to the public {host} shortening service?\n{text}"),
        )? {
            return Err("Cancelled".into());
        }
        check()?;
        let client = reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| "HTTP client unavailable")?;
        check()?;
        let response = client
            .get(url)
            .send()
            .map_err(|_| "Shortening service unavailable")?;
        if !response.status().is_success() {
            return Err(format!(
                "Shortening service HTTP {}",
                response.status().as_u16()
            ));
        }
        let bytes = net_response::read_checked(response, 4096, &check)?;
        let value = String::from_utf8(bytes).map_err(|_| "Invalid service response")?;
        let result = shortener::response(selected, &value)?;
        check()?;
        actions::publish_reviewed_text(&app, &window, monitor, result, expected_version, &review)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
fn quit(app: tauri::AppHandle, window: tauri::WebviewWindow) -> Result<(), String> {
    require_recovery_panel(&app, &window)?;
    quit_at(app);
    Ok(())
}
pub(crate) fn quit_at(app: tauri::AppHandle) {
    app.state::<Lifecycle>()
        .quitting
        .store(true, Ordering::Release);
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        appbar::remove_all();
        handle.exit(0);
    });
}

fn main() {
    // Internal clipboard helper starts before Tauri/WebView2, tray, history or settings.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|v| v == "--opensill-clipboard-worker")
    {
        std::process::exit(if clipboard_worker::serve().is_ok() {
            0
        } else {
            1
        });
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|v| v == "--opensill-selection-worker")
    {
        std::process::exit(if selection_worker::serve().is_ok() {
            0
        } else {
            1
        });
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|v| v == "--opensill-clipboard-writer")
    {
        std::process::exit(if clipboard_write::serve().is_ok() {
            0
        } else {
            1
        });
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|v| v == "--opensill-explorer-worker")
    {
        std::process::exit(if explorer_worker::serve().is_ok() {
            0
        } else {
            1
        });
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|v| v == "--opensill-winrt-worker")
    {
        std::process::exit(if winrt_worker::serve().is_ok() { 0 } else { 1 });
    }
    let app = tauri::Builder::default()
        // Internal native workers have already branched out above.
        // A second interactive launch focuses settings, never executes forwarded arguments.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            let handle = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = show_settings_at(handle, None).await {
                    eprintln!("Second launch: {e}");
                }
            });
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
        .manage(selected_paths::SelectedPaths::default())
        .manage(actions::ActionCatalog::default())
        .manage(ai::AiState::default())
        .manage(desktop::Desktop::default())
        .manage(displays::DisplayState::default())
        .manage(panel_context::KeyboardContext::default())
        .manage(media_state::MediaState::default())
        .manage(DialogBusy::default())
        .manage(SettingsSave::default())
        .manage(history_commands::HistoryPolicySave::default())
        .manage(Lifecycle::default())
        .manage(qr::QrPreview::default())
        .manage(ActionResult::default())
        .invoke_handler(tauri::generate_handler![
            run_builtin,
            panel_context::panel_context,
            panel_context::validate_panel_context,
            refresh_context,
            clipboard_enabled,
            set_clipboard_enabled,
            set_selection_enabled,
            files::image_output_available,
            files::reveal_output,
            files::output_file_action,
            files::copy_output_paths,
            copy_text,
            qr::qr_data,
            qr::copy_qr,
            qr::save_qr,
            confirm_terminal,
            history_commands::show_history,
            history_commands::history_enabled,
            history_commands::history_available,
            history_commands::set_history_enabled,
            history_commands::history_entries,
            history_commands::history_revision,
            history_commands::history_policy,
            history_commands::save_history_policy,
            history_commands::history_search,
            history_commands::history_copy,
            history_commands::history_detail,
            history_commands::history_remove,
            history_commands::history_clear,
            history_commands::system_history,
            widget_commands::microphone,
            widget_commands::speaker_volume,
            widget_commands::timer_set,
            widget_commands::media_key,
            get_settings_editor,
            save_settings,
            settings::choose_setting_path,
            set_panel_source,
            display_info,
            show_settings,
            files::show_files,
            files::choose_images,
            files::append_images,
            files::image_files,
            files::edit_image_batch,
            files::preview_image_file,
            files::cancel_image_operation,
            files::image_operation_progress,
            files::process_images,
            ai::show_ai_settings,
            ai::ai_seed,
            ai::ai_store_key,
            ai::ai_delete_key,
            ai::ai_key_status,
            ai::ai_run,
            ai::ai_cancel,
            ai::ai_copy_result,
            ai::get_ai_config,
            ai::save_ai_config,
            actions::run_action,
            actions::import_manifest,
            actions::validate_rule,
            actions::preview_custom_rule,
            actions::choose_action_executable,
            actions::export_manifest,
            show_actions,
            get_extensions_editor,
            save_extensions,
            system_metrics,
            quick_launch,
            diagnostics::diagnostics,
            desktop::quick_apps,
            desktop::choose_quick_app,
            desktop::add_quick_app,
            desktop::edit_quick_app,
            desktop::remove_quick_app,
            desktop::move_quick_app,
            show_desktop,
            files::ocr_languages,
            files::recognize_images,
            files::copy_ocr_text,
            files::save_ocr_text,
            selected_paths::selected_paths,
            selected_paths::selected_path_action,
            selected_paths::selected_subset_action,
            action_result,
            copy_action_result,
            history_commands::native_history_entries,
            history_commands::native_history_hide,
            history_commands::native_history_restore,
            widget_commands::end_call,
            widget_commands::countdown_start,
            widget_commands::countdown_set_paused,
            widget_commands::countdown_stop,
            widget_commands::countdown_status,
            quit
        ])
        .on_window_event(|window, event| {
            if window.label().starts_with("panel-")
                && matches!(event, tauri::WindowEvent::Focused(false))
            {
                window
                    .state::<panel_context::KeyboardContext>()
                    .clear(window.label());
                let _ = window.set_focusable(false);
            }
            if matches!(event, tauri::WindowEvent::Destroyed) {
                let app = window.app_handle();
                if window.label().starts_with("panel-") {
                    app.state::<panel_context::KeyboardContext>()
                        .clear(window.label());
                }
                match window.label() {
                    "utility-history" => app.state::<system_clipboard::PreviewState>().clear(),
                    "utility-ai" => app.state::<ai::AiState>().clear(),
                    "utility-files" => app.state::<files::Files>().clear(),
                    "utility-paths" => app.state::<selected_paths::SelectedPaths>().clear(),
                    "utility-qr" => app.state::<qr::QrPreview>().clear(),
                    "utility-result" => app
                        .state::<ActionResult>()
                        .0
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clear(),
                    _ => {}
                }
            }
        })
        .setup(|app| {
            let settings_result = app
                .path()
                .app_local_data_dir()
                .map_err(|e| e.to_string())
                .and_then(|dir| app.state::<settings::Preferences>().init(dir));
            if let Err(e) = settings_result {
                eprintln!("Settings load: {e}");
                // Defaults cannot establish the user's previous privacy policy.
                // Keep capture paused until the user explicitly resumes it or
                // repairs settings and restarts. History is already opt-in.
                app.state::<clipboard::ClipboardState>().set_enabled(false);
                app.state::<selection::SelectionState>().set_enabled(false);
            } else {
                // Apply the stored startup choices before either capture
                // worker starts. History remains independently opt-in.
                let prefs = app.state::<settings::Preferences>().shared().0;
                app.state::<clipboard::ClipboardState>()
                    .set_enabled(prefs.clipboard_on_startup);
                app.state::<selection::SelectionState>()
                    .set_enabled(prefs.selection_on_startup);
            }
            // Never open/migrate/prune a pre-existing history database under
            // guessed retention defaults when the user's settings were unreadable.
            let history = app.state::<history::History>();
            if app.state::<settings::Preferences>().persistence_available() {
                let policy = app
                    .state::<settings::Preferences>()
                    .shared()
                    .0
                    .history_policy;
                let initialized = history
                    .configure(policy)
                    .and_then(|_| app.path().app_local_data_dir().map_err(|e| e.to_string()))
                    .and_then(|dir| history.init(dir));
                match initialized {
                    Ok(()) => history.start_maintenance(),
                    Err(e) => eprintln!("History initialization failed: {e}"),
                }
            }
            let shortcut = app.state::<settings::Preferences>().get().shortcut;
            let shortcut_lease = app
                .state::<SettingsSave>()
                .0
                .acquire()
                .map_err(std::io::Error::other)?;
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let _lease = shortcut_lease;
                if let Err(e) = register_shortcut(&handle, &shortcut) {
                    eprintln!("Global shortcut: {e}");
                }
            });
            match tray::install(app.handle()) {
                Ok(()) => app
                    .state::<Lifecycle>()
                    .tray_ready
                    .store(cfg!(windows), Ordering::Release),
                Err(e) => eprintln!("Tray unavailable: {e}"),
            };
            // Display enumeration can temporarily fail during startup, docking
            // or resume. Preserve settings/tray access and let the existing
            // reconciler retry, rather than abort the whole application.
            if let Err(e) = displays::reconcile(app.handle()) {
                eprintln!("Initial display reconciliation: {e}");
            }
            if app.state::<displays::DisplayState>().list().is_empty()
                && app.state::<Lifecycle>().tray_ready.load(Ordering::Acquire)
            {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let _ = show_settings_at(handle, None).await;
                });
            }
            displays::start(app.handle().clone());
            let history = app.state::<history::History>();
            app.state::<clipboard::ClipboardState>()
                .start(history.inner().clone(), app.handle().clone());
            app.state::<selection::SelectionState>()
                .start(app.handle().clone());
            app.state::<desktop::Desktop>().start(app.handle().clone());
            timer::Countdown::worker(app.handle().clone());
            app.state::<media_state::MediaState>()
                .start(app.handle().clone());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("OpenSill startup failed");
    app.run(|handle, event| {
        if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
            let state = handle.state::<Lifecycle>();
            // Last-window closure can also happen without a working tray
            // during docking or after a failed utility creation. Keep the
            // reconciler and recovery settings available until explicit quit.
            if code.is_none() && !state.quitting.load(Ordering::Acquire) {
                api.prevent_exit();
            }
        }
    });
}

#[cfg(test)]
mod shortcut_tests {
    use super::shortcut_changed;
    #[test]
    fn equivalent_shortcut_does_not_require_reregistration() {
        assert!(!shortcut_changed("Ctrl+Alt+Space", "Alt+Ctrl+Space").unwrap());
        assert!(shortcut_changed("Ctrl+Alt+Space", "Ctrl+Shift+Space").unwrap());
        assert!(shortcut_changed("Ctrl+Alt+Space", "not-a-shortcut").is_err());
    }
}

#[cfg(test)]
mod local_directory_tests {
    use super::*;
    #[test]
    fn actual_parent_must_be_an_existing_directory() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.txt");
        std::fs::write(&file, b"test").unwrap();
        assert_eq!(local_directory_for(&file).unwrap(), dir.path());
        assert_eq!(local_directory_for(dir.path()).unwrap(), dir.path());
        assert!(local_directory_for(&dir.path().join("missing.txt")).is_err());
    }
}

#[cfg(test)]
mod native_preview_tests {
    use super::*;
    #[test]
    fn approval_preview_is_bounded_without_truncating_or_mutating_payload() {
        assert!(validate_native_preview("Review:\r\nGet-Date").is_ok());
        assert!(validate_native_preview(&"a".repeat(3000)).is_ok());
        assert!(validate_native_preview(&"a".repeat(3001)).is_err());
        assert!(validate_native_preview(&"😀".repeat(1501)).is_err());
        assert!(validate_native_preview(&("line\n".repeat(33))).is_err());
        assert!(validate_native_preview("hidden\u{202e}").is_err());
    }
}

#[cfg(test)]
mod utility_scope_tests {
    #[test]
    fn private_utility_labels_are_exact_and_not_interchangeable() {
        use super::require_utility_label;
        assert!(require_utility_label("utility-history", "utility-history").is_ok());
        assert!(require_utility_label("utility-qr", "utility-qr").is_ok());
        for wrong in [
            "panel-1",
            "utility-ai",
            "utility-qr",
            "utility-history-extra",
            "",
        ] {
            assert!(require_utility_label(wrong, "utility-history").is_err());
        }
        assert!(require_utility_label("utility-history", "utility-qr").is_err());
    }
}

#[cfg(test)]
mod native_window_identity_tests {
    use super::*;
    #[test]
    fn native_window_identity_rejects_missing_replaced_and_null_handles() {
        assert!(same_native_window(Some(10), Some(10)));
        assert!(!same_native_window(Some(10), Some(11)));
        assert!(!same_native_window(None, None));
        assert!(!same_native_window(Some(0), Some(0)));
        assert!(!same_native_window(Some(10), None));
        assert!(!same_native_window(None, Some(10)));
    }
}
