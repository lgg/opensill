use crate::settings::Preferences;
use opensill_core::{
    actions::{self, Action, Context, HttpMethod, Manifest, Rule},
    classify,
};
use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;
#[path = "manifest_io.rs"]
mod manifest_io;
use manifest_io::{encode_manifest, read_manifest};
#[derive(Clone, Serialize)]
pub struct Available {
    pub key: String,
    pub name: String,
}
// Bind the displayed action to the complete rule, not just its editable ID.
fn versioned_key(prefix: &str, rule: &Rule) -> String {
    use sha2::{Digest, Sha256};
    let bytes = serde_json::to_vec(rule).expect("serializable action");
    format!("{prefix}:{:x}", Sha256::digest(bytes))
}
fn rules_from(settings: &opensill_core::settings::Settings) -> Vec<(String, Rule)> {
    let mut out: Vec<_> = settings
        .actions
        .iter()
        .cloned()
        .filter(|r| r.enabled)
        .map(|r| (versioned_key(&format!("custom:{}", r.id), &r), r))
        .collect();
    for p in settings.plugins.iter().filter(|p| p.enabled) {
        for r in p.actions.iter().cloned().filter(|r| r.enabled) {
            out.push((versioned_key(&format!("plugin:{}:{}", p.id, r.id), &r), r));
        }
    }
    out
}
/// A dispatch guard may be called repeatedly while a native worker reads
/// a response. Resolve one enabled rule by its unambiguous ID prefix and
/// hash only that rule, rather than cloning and hashing the entire catalog.
fn reviewed_rule<'a>(
    settings: &'a opensill_core::settings::Settings,
    key: &str,
) -> Option<&'a Rule> {
    let (prefix, digest) = key.rsplit_once(':')?;
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut parts = prefix.split(':');
    let kind = parts.next()?;
    let first = parts.next()?;
    let rule = match kind {
        "custom" if parts.next().is_none() => settings
            .actions
            .iter()
            .find(|r| r.id == first && r.enabled)?,
        "plugin" => {
            let action = parts.next()?;
            if parts.next().is_some() {
                return None;
            }
            let plugin = settings
                .plugins
                .iter()
                .find(|p| p.id == first && p.enabled)?;
            plugin
                .actions
                .iter()
                .find(|r| r.id == action && r.enabled)?
        }
        _ => return None,
    };
    (versioned_key(prefix, rule) == key).then_some(rule)
}
#[derive(Default)]
pub struct ActionCatalog(std::sync::Mutex<Catalog>);
#[derive(Default)]
struct Catalog {
    revision: Option<u64>,
    rules: Vec<(String, Rule)>,
    compiled: Vec<Option<opensill_core::actions::CompiledPattern>>,
    // A small bounded cache shared by panels; no raw clipboard/selection is retained.
    matches: std::collections::VecDeque<([u8; 32], Vec<Available>)>,
}
fn input_facts(snapshot: &crate::clipboard::Snapshot) -> actions::InputFacts {
    actions::InputFacts {
        source: Some(snapshot.source),
        image: snapshot.image_available,
    }
}
fn context_key(
    text: &str,
    files: &[String],
    executable: &str,
    facts: actions::InputFacts,
) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    let mut field = |s: &str| {
        h.update((s.len() as u64).to_le_bytes());
        h.update(s.as_bytes());
    };
    field(text);
    field(executable);
    for file in files {
        field(file);
    }
    h.update([
        match facts.source {
            None => 0,
            Some(actions::InputSource::Selection) => 1,
            Some(actions::InputSource::Clipboard) => 2,
        },
        u8::from(facts.image),
    ]);
    h.finalize().into()
}
pub(crate) fn matching_snapshot(
    app: &AppHandle,
    settings: &opensill_core::settings::Settings,
    revision: u64,
    snapshot: &crate::clipboard::Snapshot,
    executable: &str,
) -> Vec<Available> {
    matching_actions_at(
        app,
        settings,
        revision,
        &snapshot.text,
        &snapshot.files,
        executable,
        input_facts(snapshot),
    )
}
fn matching_actions_at(
    app: &AppHandle,
    settings: &opensill_core::settings::Settings,
    revision: u64,
    text: &str,
    files: &[String],
    executable: &str,
    facts: actions::InputFacts,
) -> Vec<Available> {
    if text.len() > 256 * 1024
        || executable.len() > 260
        || files.len() > 100
        || files.iter().map(|s| s.len()).sum::<usize>() > 256 * 1024
    {
        return Vec::new();
    }
    let c = Context {
        text,
        kind: classify(text),
        executable,
    };
    let catalog = app.state::<ActionCatalog>();
    let mut cache = catalog.0.lock().unwrap_or_else(|e| e.into_inner());
    if cache.revision != Some(revision) {
        let current = rules_from(settings);
        let compiled = current
            .iter()
            .map(|(_, r)| match &r.trigger {
                actions::Trigger::TextRegex { pattern } => actions::compile_pattern(pattern).ok(),
                _ => None,
            })
            .collect();
        *cache = Catalog {
            revision: Some(revision),
            rules: current,
            compiled,
            matches: Default::default(),
        };
    }
    let key = context_key(text, files, executable, facts);
    if let Some((_, result)) = cache.matches.iter().find(|(k, _)| *k == key) {
        return result.clone();
    }
    let paths = actions::effective_paths(text, c.kind, files);
    let result: Vec<_> = cache
        .rules
        .iter()
        .zip(&cache.compiled)
        .filter(|((_, r), regex)| r.matches_with_facts(&c, regex.as_ref(), &paths, facts))
        .map(|((key, r), _)| Available {
            key: key.clone(),
            name: r.name.clone(),
        })
        .collect();
    if cache.matches.len() >= 8 {
        cache.matches.pop_front();
    }
    cache.matches.push_back((key, result.clone()));
    result
}
/// A modal confirmation can outlive a rule edit, capture pause, or a
/// monitor profile change. Preserve the reviewed input across focus changes,
/// but never let an approval override these explicit revocations.
enum ReviewTarget {
    Custom(String),
    Builtin(u64),
}
/// Settings which alter the meaning or destination of a reviewed action.
/// Cosmetic preferences and changes to other custom rules are deliberately
/// excluded so an unrelated settings save does not cancel an active review.
#[derive(PartialEq, Eq)]
struct ReviewEnvironment {
    mode: opensill_core::settings::Mode,
    prefer_selection: bool,
    browser: String,
    terminal_directory: String,
}
impl ReviewEnvironment {
    fn capture(settings: &opensill_core::settings::Settings, panel: &str) -> Self {
        Self {
            mode: settings.mode,
            prefer_selection: settings.profile(panel).prefer_selection,
            browser: settings.browser.clone(),
            terminal_directory: settings.terminal_directory.clone(),
        }
    }
}
pub(crate) struct ReviewGuard {
    target: ReviewTarget,
    policy: u64,
    selection_epoch: u64,
    clipboard_epoch: u64,
    display_epoch: u64,
    source: Option<actions::InputSource>,
    has_payload: bool,
    environment: ReviewEnvironment,
    panel: String,
}
fn review_policy(
    settings: &opensill_core::settings::Settings,
    panel: &str,
    key: &str,
    policy: u64,
) -> Result<(), String> {
    let profile = settings.profile(panel);
    if !profile.enabled || !profile.show_context {
        return Err("Context actions were disabled; choose the action again".into());
    }
    if settings.capture_policy() != policy {
        return Err("Capture exclusions changed; choose the action again".into());
    }
    if reviewed_rule(settings, key).is_none() {
        return Err("Action was edited or disabled; choose it again".into());
    }
    Ok(())
}
fn builtin_review_policy(
    settings: &opensill_core::settings::Settings,
    panel: &str,
    policy: u64,
    expected: u64,
    actual: u64,
) -> Result<(), String> {
    let profile = settings.profile(panel);
    if expected != actual
        || settings.capture_policy() != policy
        || !profile.enabled
        || !profile.show_context
    {
        return Err("Built-in action settings changed; choose the action again".into());
    }
    Ok(())
}
impl ReviewGuard {
    fn new(app: &AppHandle, panel: &str, key: String) -> Self {
        Self::from_target(app, panel, ReviewTarget::Custom(key))
    }
    pub(crate) fn builtin(app: &AppHandle, panel: &str, revision: u64) -> Self {
        Self::from_target(app, panel, ReviewTarget::Builtin(revision))
    }
    fn from_target(app: &AppHandle, panel: &str, target: ReviewTarget) -> Self {
        let settings = app.state::<Preferences>().shared().0;
        Self {
            target,
            policy: settings.capture_policy(),
            environment: ReviewEnvironment::capture(&settings, panel),
            panel: panel.to_owned(),
            selection_epoch: app.state::<crate::selection::SelectionState>().generation(),
            clipboard_epoch: app.state::<crate::clipboard::ClipboardState>().generation(),
            display_epoch: app
                .state::<crate::displays::DisplayState>()
                .topology_generation(),
            source: None,
            has_payload: false,
        }
    }
    pub(crate) fn bind_snapshot(&mut self, snapshot: &crate::clipboard::Snapshot) {
        self.source = input_facts(snapshot).source;
        self.has_payload =
            !snapshot.text.is_empty() || !snapshot.files.is_empty() || snapshot.image_available;
    }
    pub(crate) fn check(
        &self,
        app: &AppHandle,
        window: &tauri::WebviewWindow,
    ) -> Result<(), String> {
        crate::ensure_running(app)?;
        if self.panel != window.label() || !crate::current_window(app, window) {
            return Err("Source panel closed or changed; choose the action again".into());
        }
        if app
            .state::<crate::displays::DisplayState>()
            .topology_generation()
            != self.display_epoch
        {
            return Err("Monitor configuration changed; choose the action again".into());
        }
        let (settings, revision) = app.state::<Preferences>().shared();
        if self.environment != ReviewEnvironment::capture(&settings, window.label()) {
            return Err("Action source or launch settings changed; choose the action again".into());
        }
        match &self.target {
            ReviewTarget::Custom(key) => {
                review_policy(&settings, window.label(), key, self.policy)?
            }
            ReviewTarget::Builtin(expected) => {
                builtin_review_policy(&settings, window.label(), self.policy, *expected, revision)?
            }
        }
        if self.has_payload {
            let valid = match self.source {
                Some(actions::InputSource::Selection) => {
                    let state = app.state::<crate::selection::SelectionState>();
                    state.enabled() && state.generation() == self.selection_epoch
                }
                Some(actions::InputSource::Clipboard) => {
                    let state = app.state::<crate::clipboard::ClipboardState>();
                    state.enabled() && state.generation() == self.clipboard_epoch
                }
                None => false,
            };
            if !valid {
                return Err("Capture was paused or refreshed; choose the action again".into());
            }
        }
        Ok(())
    }
}
#[tauri::command]
pub async fn run_action(
    app: AppHandle,
    window: tauri::WebviewWindow,
    key: String,
    expected_context: String,
    expected_version: Option<crate::clipboard::Version>,
) -> Result<String, String> {
    let monitor = crate::utility::anchor(&app, Some(&window));
    let mut review = ReviewGuard::new(&app, window.label(), key.clone());
    let baseline = crate::clipboard::version();
    let context =
        crate::panel_context::checked_action_context(&app, &window, &expected_context, &key)?;
    let facts = input_facts(&context.snapshot);
    review.bind_snapshot(&context.snapshot);
    review.check(&app, &window)?;
    let version = crate::clipboard::reviewed_output_version(
        &context.snapshot,
        expected_version,
        baseline.as_ref(),
        crate::clipboard::version().as_ref(),
    );
    let text = context.snapshot.text;
    let files = actions::effective_paths(&text, context.snapshot.kind, &context.snapshot.files)
        .into_owned();
    let executable = context.executable;
    let target_token = context.target_token;
    if text.len() > 256 * 1024
        || files.len() > 100
        || files.iter().map(|s| s.len()).sum::<usize>() > 256 * 1024
    {
        return Err("Action input too large".into());
    }
    let r = reviewed_rule(&app.state::<Preferences>().shared().0, &key)
        .cloned()
        .ok_or("Action was removed or edited")?;
    r.validate_authoring()?;
    let compiled = match &r.trigger {
        actions::Trigger::TextRegex { pattern } => Some(actions::compile_pattern(pattern)?),
        _ => None,
    };
    if !r.matches_with_facts(
        &Context {
            text: &text,
            kind: classify(&text),
            executable: &executable,
        },
        compiled.as_ref(),
        &files,
        facts,
    ) {
        return Err("Context no longer matches".into());
    }
    let exact_target = if matches!(&r.trigger, actions::Trigger::Application { .. })
        || matches!(&r.action, Action::Shortcut { .. })
    {
        let (target, pid) =
            crate::panel_context::checked_target(&app, &window, target_token.as_deref())?;
        if !crate::foreground::window_executable(target).eq_ignore_ascii_case(&executable) {
            return Err("Target application changed".into());
        }
        Some((target, pid))
    } else {
        None
    };
    // Reserve the shared result channel before external side effects start.
    let result_lease = if matches!(&r.action, Action::Http { .. } | Action::Rpc { .. }) {
        Some(app.state::<crate::ActionResult>().1.acquire()?)
    } else {
        None
    };
    match r.action{
        Action::Ai{instruction}=>crate::ai::show_ai_with_instruction(app,monitor,text,instruction,Some((window,review))).await.map(|opened|if opened{"AI editor opened".into()}else{"Cancelled".into()}),
        Action::PowerShell{template}=>crate::confirm_terminal_reviewed(app,window,template,target_token,Some(review)).await.map(|ran|if ran{"PowerShell launched".into()}else{"Cancelled".into()}),
        action=>tauri::async_runtime::spawn_blocking(move||{
            let _result_lease=result_lease;
            let current_version=crate::panel_context::validate_panel_context(app.clone(),window.clone(),expected_context)?;
            let clipboard_version=version.filter(|v|current_version.as_ref()==Some(v));
            if let Some((target,pid))=exact_target{
                if crate::foreground::window_pid(target)!=Some(pid)||crate::panel_context::action_target(&app,&window)!=Some(target)||!crate::foreground::window_executable(target).eq_ignore_ascii_case(&executable){
                    return Err("Target application changed".into());
                }
            }
            review.check(&app,&window)?;
            match action{
                Action::Url{template}=>{
                    let (url,approval)=actions::reviewed_url(&template,&text,&files)?;
                    if !confirm(&app,&approval)?{return Ok("Cancelled".into());}
                    review.check(&app,&window)?;
                    let browser=review.environment.browser.clone();
                    crate::open_browser(url,&browser,crate::launch::position(&app,monitor),move||review.check(&app,&window))?;
                    Ok("Opened URL".into())
                }
                Action::Copy{template}=>{
                    let result=actions::expand(&template,&text,&files,128*1024)?;
                    if result.is_empty(){return Err("Custom copy action has no output".into());}
                    let _lease=app.state::<crate::ActionResult>().1.acquire()?;
                    publish_reviewed_text(&app,&window,monitor,result,clipboard_version,&review)
                }
                Action::Http{url,method}=>{
                    use std::time::Duration;
                    let (url,approval)=actions::reviewed_http(&url,method,&text,&files)?;
                    if !confirm(&app,&approval)?{return Ok("Cancelled".into());}
                    let local=matches!(url.host_str(),Some("localhost"|"127.0.0.1"|"[::1]"|"::1"));
                    let builder=reqwest::blocking::Client::builder().timeout(Duration::from_secs(20)).connect_timeout(Duration::from_secs(5)).redirect(reqwest::redirect::Policy::none());
                    let client=if local{builder.no_proxy()}else{builder}.build().map_err(|_|"HTTP client unavailable")?;
                    let request=if method==HttpMethod::Get{client.get(url)}else{client.post(url).json(&serde_json::json!({"selection":text,"files":files}))};
                    review.check(&app,&window)?;
                    let res=request.send().map_err(|_|"HTTP action failed")?;
                    if !res.status().is_success(){return Err(format!("HTTP {}",res.status().as_u16()));}
                    let data=crate::net_response::read_checked(res,256*1024,||review.check(&app,&window))?;
                    review.check(&app,&window)?;
                    show_result(&app,monitor,decode_http_text(data)?)?;Ok("HTTP result opened for manual copy".into())
                }
                Action::Shortcut{chord}=>{
                    let keys=actions::parse_chord(&chord)?;
                    let (target,pid)=exact_target.ok_or("No target window")?;
                    if !crate::foreground::window_executable(target).eq_ignore_ascii_case(&executable){return Err("Target application changed".into());}
                    if !confirm(&app,&format!("Send {chord} to {executable}?\nThe original target window must still be available."))?{return Ok("Cancelled".into());}
                    review.check(&app,&window)?;
                    // Confirmation can change foreground: never send to an unrelated app.
                    if crate::foreground::window_pid(target)!=Some(pid)||!crate::foreground::restore_target(target)||!crate::foreground::executable().eq_ignore_ascii_case(&executable){return Err("Target application lost focus".into());}
                    crate::input::send_to_target_checked(&keys,target,pid,||review.check(&app,&window).is_ok()&&crate::foreground::window_executable(target).eq_ignore_ascii_case(&executable))?;
                    Ok("Shortcut sent to reviewed application".into())
                }
                Action::Rpc{executable:program,args,method}=>{
                    if !opensill_core::reviewable_confirmation(&program)||args.iter().any(|arg|!opensill_core::reviewable_confirmation(arg)){return Err("Plugin executable or arguments contain hidden or ambiguous characters".into());}
                    let reviewed=crate::local_path::approve_executable(std::path::Path::new(&program))?;
                    let preview=format!("Run external plugin?\n{program}\nResolved executable: {}\nWorking directory: {}\nArguments: {args:?}\nMethod: {method}\nIt will receive the selection, app name and copied file paths and runs with your OS permissions.",reviewed.identity.target.display(),reviewed.identity.resolved_directory.display());
                    if preview.chars().count()>1800{return Err("Plugin command preview too long".into());}
                    if !confirm(&app,&preview)?{return Ok("Cancelled".into());}
                    review.check(&app,&window)?;
                    let result=crate::plugin_rpc::execute_checked(&program,&reviewed,&args,&method,&text,&executable,&files,||review.check(&app,&window))?;
                    review.check(&app,&window)?;
                    show_result(&app,monitor,result)?;Ok("Plugin result opened for manual copy".into())
                }
                Action::Program{executable,args}=>{
                    let path=std::path::Path::new(&executable);
                    let reviewed=crate::local_path::approve_executable(path)?;
                    let args=actions::program_arguments(&args,&text,&files)?;
                    if !opensill_core::reviewable_confirmation(&executable)||args.iter().any(|arg|!opensill_core::reviewable_confirmation(arg)){return Err("Executable or arguments contain hidden or ambiguous characters".into());}
                    let preview=format!("Executable:\n{executable}\nResolved executable: {}\nWorking directory: {}\n\nArguments:\n{:?}",reviewed.identity.target.display(),reviewed.identity.resolved_directory.display(),args);
                    if preview.chars().count()>1000{return Err("Command preview too long".into());}
                    if !confirm(&app,&preview)?{return Ok("Cancelled".into());}
                    let args:Vec<_>=args.iter().map(String::as_str).collect();
                    let position=crate::launch::position(&app,monitor);
                    review.check(&app,&window)?;
                    crate::launch::spawn_approved(path,&reviewed,&args,position,||review.check(&app,&window))?;
                    Ok("Application launched".into())
                }
                _=>Err("Invalid action".into())
            }
        }).await.map_err(|e|e.to_string())?,
    }
}
fn confirm(app: &AppHandle, text: &str) -> Result<bool, String> {
    crate::confirm_native(app, "OpenSill — custom action", text)
}
#[tauri::command]
pub async fn import_manifest(
    app: AppHandle,
    window: tauri::WebviewWindow,
) -> Result<Option<Manifest>, String> {
    crate::require_utility(&app, &window, "utility-actions")?;
    tauri::async_runtime::spawn_blocking(move || {
        crate::require_utility(&app, &window, "utility-actions")?;
        let Some(path) = app
            .dialog()
            .file()
            .add_filter("OpenSill plugin manifest", &["json"])
            .blocking_pick_file()
        else {
            return Ok(None);
        };
        let path = path.into_path().map_err(|e| e.to_string())?;
        let plugin = read_manifest(&path)?;
        crate::require_utility(&app, &window, "utility-actions")?;
        Ok(Some(plugin)) // Preview in settings; no automatic execution or install.
    })
    .await
    .map_err(|e| e.to_string())?
}

fn decode_http_text(data: Vec<u8>) -> Result<String, String> {
    let text = String::from_utf8(data).map_err(|_| "HTTP action response is not UTF-8 text")?;
    if text.contains('\0') {
        return Err("HTTP action response contains NUL; cannot copy as text".into());
    }
    Ok(text)
}
/// Caller holds the ActionResult lease. Revalidate before both clipboard
/// publication and opening the manual-result window.
pub(crate) fn publish_reviewed_text(
    app: &AppHandle,
    window: &tauri::WebviewWindow,
    monitor: Option<tauri::window::Monitor>,
    text: String,
    version: Option<crate::clipboard::Version>,
    review: &ReviewGuard,
) -> Result<String, String> {
    crate::validate_result_text(&text)?;
    review.check(app, window)?;
    let status = match crate::clipboard_write::text_if_unchanged_checked(&text, version, || {
        review.check(app, window).is_err()
    }) {
        Ok(true) => return Ok("Result copied to clipboard".into()),
        Ok(false) => "Clipboard changed or unavailable; result opened for manual copy",
        Err(_) => "Clipboard write failed; check clipboard. Result opened for manual copy",
    };
    review.check(app, window)?;
    show_result(app, monitor, text)?;
    Ok(status.into())
}
pub(crate) fn show_result(
    app: &AppHandle,
    monitor: Option<tauri::window::Monitor>,
    text: String,
) -> Result<(), String> {
    let state = app.state::<crate::ActionResult>();
    state
        .0
        .lock()
        .map_err(|_| "Result unavailable")?
        .replace(text)?;
    if let Err(e) = crate::utility::show(
        app,
        monitor,
        "utility-result",
        "result.html",
        "OpenSill — Action result",
        560.,
        420.,
        true,
    ) {
        state.0.lock().unwrap_or_else(|e| e.into_inner()).clear();
        return Err(e);
    }
    Ok(())
}

#[tauri::command]
pub fn preview_custom_rule(
    app: AppHandle,
    window: tauri::WebviewWindow,
    rule: Rule,
    sample: actions::RuleSample,
) -> Result<actions::RulePreview, String> {
    crate::require_utility(&app, &window, "utility-actions")?;
    let result = actions::preview_rule(&rule, &sample)?;
    crate::require_utility(&app, &window, "utility-actions")?;
    Ok(result)
}
#[tauri::command]
pub fn validate_rule(
    app: AppHandle,
    window: tauri::WebviewWindow,
    rule: Rule,
) -> Result<(), String> {
    crate::require_utility(&app, &window, "utility-actions")?;
    rule.validate_authoring()
}
fn checked_action_executable(path: &std::path::Path) -> Result<String, String> {
    crate::local_path::review_executable(path)?;
    let value = path
        .to_str()
        .ok_or("Unsupported executable path encoding")?;
    // Use the same authoring validation as a manually entered Program rule.
    let rule = Rule {
        id: "executable-picker".into(),
        name: "Executable".into(),
        enabled: true,
        trigger: actions::Trigger::Always,
        action: Action::Program {
            executable: value.into(),
            args: vec![],
        },
    };
    rule.validate_authoring()?;
    Ok(value.into())
}
#[tauri::command]
pub async fn choose_action_executable(
    app: AppHandle,
    window: tauri::WebviewWindow,
) -> Result<Option<String>, String> {
    crate::require_utility(&app, &window, "utility-actions")?;
    tauri::async_runtime::spawn_blocking(move || {
        crate::require_utility(&app, &window, "utility-actions")?;
        let Some(path) = app
            .dialog()
            .file()
            .add_filter("Windows executable", &["exe"])
            .blocking_pick_file()
        else {
            return Ok(None);
        };
        let path = path.into_path().map_err(|e| e.to_string())?;
        let value = checked_action_executable(&path)?;
        crate::require_utility(&app, &window, "utility-actions")?;
        Ok(Some(value))
    })
    .await
    .map_err(|e| e.to_string())?
}
#[cfg(all(test, windows))]
mod executable_picker_tests {
    use super::*;
    #[test]
    fn picker_requires_local_existing_executable_and_rejects_directory_or_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let executable = dir.path().join("Tool.EXE");
        std::fs::write(&executable, b"fixture").unwrap();
        assert_eq!(
            checked_action_executable(&executable).unwrap(),
            executable.to_str().unwrap()
        );
        assert!(checked_action_executable(&dir.path().join("missing.exe")).is_err());
        let folder = dir.path().join("folder.exe");
        std::fs::create_dir(&folder).unwrap();
        assert!(checked_action_executable(&folder).is_err());
        let document = dir.path().join("data.txt");
        std::fs::write(&document, b"fixture").unwrap();
        assert!(checked_action_executable(&document).is_err());
    }
}
#[tauri::command]
pub async fn export_manifest(
    app: AppHandle,
    window: tauri::WebviewWindow,
    manifest: Manifest,
) -> Result<bool, String> {
    crate::require_utility(&app, &window, "utility-actions")?;
    tauri::async_runtime::spawn_blocking(move || {
        crate::require_utility(&app, &window, "utility-actions")?;
        use std::io::Write;
        let bytes = encode_manifest(&manifest)?;
        let Some(path) = app
            .dialog()
            .file()
            .set_file_name(format!("{}.json", manifest.id))
            .add_filter("OpenSill manifest", &["json"])
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let path = path.into_path().map_err(|e| e.to_string())?;
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            || !crate::local_path::new_file(&path)
        {
            return Err("Choose an unambiguous local .json output file".into());
        }
        let parent = path.parent().ok_or("No output directory")?;
        let reviewed = crate::local_path::checked_directory(parent)?;
        let resolved = crate::local_path::resolved_directory(parent)?;
        let target = resolved.join(path.file_name().ok_or("Missing manifest filename")?);
        if !crate::local_path::new_file(&target)
            || crate::local_path::checked_directory(&resolved)? != reviewed
        {
            return Err("Invalid manifest output directory".into());
        }
        let mut file = tempfile::NamedTempFile::new_in(&resolved).map_err(|e| e.to_string())?;
        file.write_all(&bytes)
            .and_then(|_| file.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        if crate::local_path::checked_directory(parent)? != reviewed
            || crate::local_path::checked_directory(&resolved)? != reviewed
        {
            return Err("Manifest output directory changed; choose it again".into());
        }
        crate::require_utility(&app, &window, "utility-actions")?;
        file.persist_noclobber(target)
            .map_err(|e| e.error.to_string())?;
        Ok(true)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod cache_tests {
    use super::*;
    #[test]
    fn context_hash_includes_files_and_target_without_ambiguous_boundaries() {
        let facts = actions::InputFacts::default();
        assert_eq!(
            context_key("a", &["b".into()], "x", facts),
            context_key("a", &["b".into()], "x", facts)
        );
        assert_ne!(
            context_key("a", &["b".into()], "x", facts),
            context_key("a", &["c".into()], "x", facts)
        );
        assert_ne!(
            context_key("ab", &[], "c", facts),
            context_key("a", &[], "bc", facts)
        );
        assert_ne!(
            context_key("a", &[], "x", facts),
            context_key("a", &[], "y", facts)
        );
    }
    #[test]
    fn source_and_image_changes_invalidate_cached_action_matches() {
        use actions::{InputFacts, InputSource};
        let selection = InputFacts {
            source: Some(InputSource::Selection),
            image: false,
        };
        let clipboard = InputFacts {
            source: Some(InputSource::Clipboard),
            image: false,
        };
        let image = InputFacts {
            image: true,
            ..clipboard
        };
        assert_ne!(
            context_key("a", &[], "x", selection),
            context_key("a", &[], "x", clipboard)
        );
        assert_ne!(
            context_key("", &[], "x", clipboard),
            context_key("", &[], "x", image)
        );
        assert_ne!(
            context_key("", &[], "x", clipboard),
            context_key("", &[], "x", InputFacts::default())
        );
    }
}

#[cfg(test)]
mod versioned_action_tests {
    use super::*;
    #[test]
    fn catalog_preserves_editor_order_and_disabled_duplicate_is_inert() {
        let mut settings = opensill_core::settings::Settings::default();
        let make = |id: &str, enabled: bool| Rule {
            id: id.into(),
            name: id.into(),
            enabled,
            trigger: actions::Trigger::Always,
            action: Action::Copy {
                template: "value".into(),
            },
        };
        settings.actions = vec![
            make("second", true),
            make("disabled-copy", false),
            make("first", true),
        ];
        settings.plugins = vec![
            Manifest {
                schema: 1,
                id: "b".into(),
                name: "B".into(),
                version: "1".into(),
                enabled: true,
                actions: vec![make("plugin-b", true)],
            },
            Manifest {
                schema: 1,
                id: "a".into(),
                name: "A".into(),
                version: "1".into(),
                enabled: true,
                actions: vec![make("plugin-a", true)],
            },
        ];
        let ids = |settings: &opensill_core::settings::Settings| {
            rules_from(settings)
                .into_iter()
                .map(|(_, r)| r.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&settings), ["second", "first", "plugin-b", "plugin-a"]);
        settings.actions.swap(0, 2);
        settings.plugins.swap(0, 1);
        assert_eq!(ids(&settings), ["first", "second", "plugin-a", "plugin-b"]);
    }
    #[test]
    fn reviewed_rule_revokes_on_edit_disable_or_capture_policy_change() {
        let mut settings = opensill_core::settings::Settings::default();
        settings.actions.push(Rule {
            id: "one".into(),
            name: "One".into(),
            enabled: true,
            trigger: actions::Trigger::Always,
            action: Action::Copy {
                template: "value".into(),
            },
        });
        let key = rules_from(&settings)[0].0.clone();
        let policy = settings.capture_policy();
        assert!(review_policy(&settings, "panel-a", &key, policy).is_ok());
        settings.default_profile.show_context = false;
        assert!(review_policy(&settings, "panel-a", &key, policy).is_err());
        settings.default_profile.show_context = true;
        settings.actions[0].enabled = false;
        assert!(review_policy(&settings, "panel-a", &key, policy).is_err());
        settings.actions[0].enabled = true;
        settings.actions[0].name = "Edited".into();
        assert!(review_policy(&settings, "panel-a", &key, policy).is_err());
        settings.actions[0].name = "One".into();
        settings.excluded_apps.push("example.exe".into());
        assert!(review_policy(&settings, "panel-a", &key, policy).is_err());
    }
    #[test]
    fn reviewed_plugin_revokes_when_manifest_disabled() {
        let mut settings = opensill_core::settings::Settings::default();
        settings.plugins.push(Manifest {
            schema: 1,
            id: "plugin".into(),
            name: "Plugin".into(),
            version: "1".into(),
            enabled: true,
            actions: vec![Rule {
                id: "one".into(),
                name: "One".into(),
                enabled: true,
                trigger: actions::Trigger::Always,
                action: Action::Copy {
                    template: "value".into(),
                },
            }],
        });
        let key = rules_from(&settings)[0].0.clone();
        let policy = settings.capture_policy();
        assert!(review_policy(&settings, "panel-a", &key, policy).is_ok());
        settings.plugins[0].enabled = false;
        assert!(review_policy(&settings, "panel-a", &key, policy).is_err());
    }
    #[test]
    fn builtin_review_rejects_reconfiguration_and_capture_policy_changes() {
        let mut settings = opensill_core::settings::Settings::default();
        let policy = settings.capture_policy();
        assert!(builtin_review_policy(&settings, "panel-a", policy, 7, 7).is_ok());
        assert!(builtin_review_policy(&settings, "panel-a", policy, 7, 8).is_err());
        settings.default_profile.show_context = false;
        assert!(builtin_review_policy(&settings, "panel-a", policy, 7, 7).is_err());
        settings.default_profile.show_context = true;
        settings.excluded_apps.push("editor.exe".into());
        assert!(builtin_review_policy(&settings, "panel-a", policy, 7, 7).is_err());
    }
    #[test]
    fn review_environment_is_bound_to_source_and_launch_settings() {
        let mut settings = opensill_core::settings::Settings::default();
        let initial = ReviewEnvironment::capture(&settings, "panel-a");
        settings.default_profile.theme = opensill_core::settings::Theme::Light;
        assert!(initial == ReviewEnvironment::capture(&settings, "panel-a"));
        settings.default_profile.prefer_selection = false;
        assert!(initial != ReviewEnvironment::capture(&settings, "panel-a"));
        settings.default_profile.prefer_selection = true;
        settings.browser = "C:/browser.exe".into();
        assert!(initial != ReviewEnvironment::capture(&settings, "panel-a"));
        settings.browser.clear();
        settings.terminal_directory = "C:/work".into();
        assert!(initial != ReviewEnvironment::capture(&settings, "panel-a"));
        settings.terminal_directory.clear();
        settings.mode = opensill_core::settings::Mode::Independent;
        assert!(initial != ReviewEnvironment::capture(&settings, "panel-a"));
    }
    #[test]
    fn edited_action_cannot_use_old_key() {
        let mut r = Rule {
            id: "one".into(),
            name: "One".into(),
            enabled: true,
            trigger: actions::Trigger::Always,
            action: Action::Copy {
                template: "before".into(),
            },
        };
        let key = versioned_key("custom:one", &r);
        assert_eq!(key, versioned_key("custom:one", &r));
        r.action = Action::Copy {
            template: "after".into(),
        };
        assert_ne!(key, versioned_key("custom:one", &r));
        assert_ne!(
            versioned_key("plugin:one:one", &r),
            versioned_key("custom:one", &r)
        );
    }
}

#[cfg(test)]
mod http_result_tests {
    use super::*;
    #[test]
    fn http_consent_discloses_method_and_exact_configured_endpoint() {
        let url = actions::http_url("https://example.org/path?mode=transform").unwrap();
        let (_, get) = actions::reviewed_http(
            url.as_str(),
            HttpMethod::Get,
            &"x".repeat(123),
            &["a".into(), "b".into()],
        )
        .unwrap();
        let (_, post) = actions::reviewed_http(
            url.as_str(),
            HttpMethod::Post,
            &"x".repeat(123),
            &["a".into(), "b".into()],
        )
        .unwrap();
        assert!(
            get.contains("Method: GET")
                && get.contains(url.as_str())
                && get.contains("server logs")
        );
        assert!(
            post.contains("Method: POST")
                && post.contains(url.as_str())
                && post.contains("JSON request body")
        );
        assert!(get.contains("123 bytes") && get.contains("2 file paths"));
    }
    #[test]
    fn rejects_non_text_http_results() {
        assert!(decode_http_text(vec![255]).is_err());
        assert!(decode_http_text(b"a\0b".to_vec()).is_err());
        assert_eq!(
            decode_http_text("Привет".as_bytes().to_vec()).unwrap(),
            "Привет"
        );
    }
}

#[cfg(test)]
mod reviewed_rule_lookup_tests {
    use super::*;
    fn rule(id: &str) -> Rule {
        Rule {
            id: id.into(),
            name: id.into(),
            enabled: true,
            trigger: actions::Trigger::Always,
            action: Action::Copy {
                template: "{selection}".into(),
            },
        }
    }
    #[test]
    fn targeted_lookup_matches_catalog_and_rejects_stale_or_ambiguous_keys() {
        let mut settings = opensill_core::settings::Settings::default();
        settings.actions = vec![rule("shared"), rule("other")];
        settings.plugins = vec![Manifest {
            schema: 1,
            id: "plugin.one".into(),
            name: "Plugin".into(),
            version: "1".into(),
            enabled: true,
            actions: vec![rule("shared")],
        }];
        let keys = rules_from(&settings);
        for (key, value) in &keys {
            assert_eq!(reviewed_rule(&settings, key), Some(value));
        }
        let custom = &keys[0].0;
        let plugin = &keys[2].0;
        assert_ne!(custom, plugin);
        for malformed in [
            "custom:shared",
            "custom:shared:bad",
            "plugin:plugin.one:shared:bad",
            "other:shared:bad",
        ] {
            assert!(reviewed_rule(&settings, malformed).is_none());
        }
        settings.actions[1].name = "Changed elsewhere".into();
        assert!(reviewed_rule(&settings, custom).is_some());
        assert!(reviewed_rule(&settings, plugin).is_some());
        settings.actions[0].name = "Edited".into();
        assert!(reviewed_rule(&settings, custom).is_none());
        settings.plugins[0].enabled = false;
        assert!(reviewed_rule(&settings, plugin).is_none());
    }
}
