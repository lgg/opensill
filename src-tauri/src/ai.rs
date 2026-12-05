//! Explicit user-triggered requests; credentials never returned to the UI.
use opensill_core::ai::{self, AiConfig, Provider};
use serde::Serialize;
use std::{sync::Mutex, time::Duration};
use tauri::{AppHandle, Manager};
#[derive(Default)]
pub struct AiState(Mutex<Editor>, crate::utility::Busy);
#[derive(Default)]
struct Editor {
    text: String,
    instruction: String,
    revision: u64,
    request: Option<(String, bool)>,
    result: Option<(String, String)>,
    last_request: u64,
}
impl Editor {
    fn replace(&mut self, text: String, instruction: String) {
        let revision = self.revision.wrapping_add(1);
        *self = Self {
            text,
            instruction,
            revision,
            ..Default::default()
        };
    }
    fn token(&self) -> String {
        self.revision.to_string()
    }
    fn new_page(&mut self) -> Seed {
        // A WebView reload is also a new editor lifetime. Never let a
        // restarted client-side counter reuse an earlier native result ID.
        self.revision = self.revision.wrapping_add(1);
        self.request = None;
        self.result = None;
        self.last_request = 0;
        Seed {
            text: self.text.clone(),
            instruction: self.instruction.clone(),
            editor_token: self.token(),
        }
    }
    fn check_editor(&self, editor: &str) -> Result<(), String> {
        if self.token() != editor {
            return Err("AI editor changed; reopen AI tools".into());
        }
        Ok(())
    }
    fn begin(&mut self, editor: &str, request: &str) -> Result<String, String> {
        self.check_editor(editor)?;
        let suffix = request
            .strip_prefix(editor)
            .and_then(|s| s.strip_prefix(':'))
            .ok_or("Invalid AI request identity")?;
        if request.len() > 64 || suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
            return Err("Invalid AI request identity".into());
        }
        let counter = suffix
            .parse::<u64>()
            .map_err(|_| "Invalid AI request counter")?;
        if counter <= self.last_request || suffix != counter.to_string() {
            return Err("AI request identity was already used; submit again".into());
        }
        // The Busy lease serializes requests, provider changes and exact result copies.
        self.last_request = counter;
        self.result = None;
        self.request = Some((request.to_owned(), false));
        Ok(request.to_owned())
    }
    fn check(&self, id: &str) -> Result<(), String> {
        if self
            .request
            .as_ref()
            .is_some_and(|(current, cancelled)| current == id && !*cancelled)
        {
            Ok(())
        } else {
            Err("AI request cancelled or editor closed; response discarded".into())
        }
    }
    fn cancel(&mut self, id: &str) -> bool {
        if let Some((current, cancelled)) = self.request.as_mut() {
            if current == id {
                *cancelled = true;
                self.result = None;
                return true;
            }
        }
        false
    }
    fn finish(&mut self, id: &str, result: Result<String, String>) -> Result<AiResult, String> {
        let current = self.check(id);
        if self
            .request
            .as_ref()
            .is_some_and(|(active, _)| active == id)
        {
            self.request = None;
        }
        current?;
        let text = result?;
        self.result = Some((id.to_owned(), text.clone()));
        Ok(AiResult {
            token: id.to_owned(),
            text,
        })
    }
}
impl AiState {
    pub fn clear(&self) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replace(String::new(), String::new());
    }
    fn check(&self, id: &str) -> Result<(), String> {
        self.0.lock().map_err(|_| "AI unavailable")?.check(id)
    }
    fn check_editor(&self, token: &str) -> Result<(), String> {
        self.0
            .lock()
            .map_err(|_| "AI unavailable")?
            .check_editor(token)
    }
}
#[derive(Serialize)]
pub struct Seed {
    pub text: String,
    pub instruction: String,
    pub editor_token: String,
}
#[derive(Serialize)]
pub struct AiResult {
    pub token: String,
    pub text: String,
}
pub async fn show_ai_with_instruction(
    app: AppHandle,
    monitor: Option<tauri::window::Monitor>,
    text: String,
    instruction: String,
    review: Option<(tauri::WebviewWindow, crate::actions::ReviewGuard)>,
) -> Result<bool, String> {
    if text.trim().is_empty() || text.len() > 64 * 1024 || instruction.len() > 4096 {
        return Err("Choose text up to 64 KB and instruction up to 4 KB".into());
    }
    let lease = app.state::<AiState>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move||{
        let _lease=lease;
        crate::ensure_running(&app)?;
        if let Some((window,review))=&review{review.check(&app,window)?;}
        if app.get_webview_window("utility-ai").is_some(){
            if !crate::confirm_native(&app,"OpenSill — replace AI input","Replace the current AI editor draft with this selection? Unsaved text, provider edits and results will be discarded.")?{return Ok(false);}
        }
        crate::ensure_running(&app)?;
        if let Some((window,review))=&review{review.check(&app,window)?;}
        app.state::<AiState>().0.lock().map_err(|_|"AI unavailable")?.replace(text,instruction);
        if let Err(e)=crate::utility::show(&app,monitor,"utility-ai","ai.html","OpenSill — AI",650.,740.,true){
            app.state::<AiState>().clear();return Err(e);
        }
        Ok(true)
    }).await.map_err(|e|e.to_string())?
}
/// Configure an optional provider even when selection and clipboard are empty
/// or disabled. Focusing an existing editor must not overwrite its draft.
#[tauri::command]
pub async fn show_ai_settings(app: AppHandle, window: tauri::WebviewWindow) -> Result<(), String> {
    let label = window.label();
    if !matches!(label, "utility-settings" | "utility-desktop") {
        return Err("Open AI tools from Settings or Desktop".into());
    }
    crate::require_utility(&app, &window, label)?;
    let monitor = crate::utility::anchor(&app, Some(&window));
    let lease = app.state::<AiState>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        crate::require_utility(&app, &window, window.label())?;
        if app.get_webview_window("utility-ai").is_none() {
            app.state::<AiState>().clear();
        }
        crate::utility::show(
            &app,
            monitor,
            "utility-ai",
            "ai.html",
            "OpenSill — AI",
            650.,
            740.,
            false,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub fn ai_seed(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, AiState>,
) -> Result<Seed, String> {
    crate::require_utility_label(window.label(), "utility-ai")?;
    crate::require_current_window(&app, &window)?;
    let mut editor = state.0.lock().map_err(|_| "AI unavailable")?;
    Ok(editor.new_page())
}
#[cfg(windows)]
fn entry(config: &AiConfig) -> Result<keyring::Entry, String> {
    let url = ai::endpoint(config)?;
    // Keys scoped by exact endpoint and provider to prevent cross-provider reuse.
    keyring::Entry::new("OpenSill AI", &format!("{:?}:{}", config.provider, url))
        .map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn ai_store_key(
    app: AppHandle,
    window: tauri::WebviewWindow,
    config: AiConfig,
    key: String,
    editor_token: String,
) -> Result<(), String> {
    crate::require_utility(&app, &window, "utility-ai")?;
    let lease = app.state::<AiState>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        crate::require_utility(&app, &window, "utility-ai")?;
        app.state::<AiState>().check_editor(&editor_token)?;
        if key.trim().is_empty() || key.len() > 4096 || key.chars().any(char::is_control) {
            return Err("Invalid key".into());
        }
        #[cfg(windows)]
        {
            let entry = entry(&config)?;
            crate::require_utility(&app, &window, "utility-ai")?;
            app.state::<AiState>().check_editor(&editor_token)?;
            entry
                .set_password(&key)
                .map_err(|_| "Could not store credential".into())
        }
        #[cfg(not(windows))]
        {
            let _ = (config, key);
            Err("Secure storage not available on this platform yet".into())
        }
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn ai_delete_key(
    app: AppHandle,
    window: tauri::WebviewWindow,
    config: AiConfig,
    editor_token: String,
) -> Result<(), String> {
    crate::require_utility(&app, &window, "utility-ai")?;
    let lease = app.state::<AiState>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        crate::require_utility(&app, &window, "utility-ai")?;
        app.state::<AiState>().check_editor(&editor_token)?;
        #[cfg(windows)]
        {
            let entry = entry(&config)?;
            crate::require_utility(&app, &window, "utility-ai")?;
            app.state::<AiState>().check_editor(&editor_token)?;
            match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(_) => Err("Could not delete credential".into()),
            }
        }
        #[cfg(not(windows))]
        {
            let _ = config;
            Err("Secure storage not available".into())
        }
    })
    .await
    .map_err(|e| e.to_string())?
}
fn key(config: &AiConfig) -> Result<Option<String>, String> {
    #[cfg(windows)]
    {
        match entry(config)?.get_password() {
            Ok(k) => Ok(Some(k)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = config;
        Ok(None)
    }
}
#[tauri::command]
pub async fn ai_key_status(
    app: AppHandle,
    window: tauri::WebviewWindow,
    config: AiConfig,
    editor_token: String,
) -> Result<bool, String> {
    // Initial WebView loading can precede the native show() call. This is
    // a boolean-only read, never a credential mutation or outbound request.
    crate::require_utility_label(window.label(), "utility-ai")?;
    crate::require_current_window(&app, &window)?;
    ai::endpoint(&config)?;
    let lease = app.state::<AiState>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        crate::require_current_window(&app, &window)?;
        let state = app.state::<AiState>();
        state.check_editor(&editor_token)?;
        #[cfg(windows)]
        {
            let stored = key(&config)?.is_some();
            state.check_editor(&editor_token)?;
            crate::require_current_window(&app, &window)?;
            Ok(stored)
        }
        #[cfg(not(windows))]
        {
            let _ = config;
            Err("Secure storage not available".into())
        }
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn ai_run(
    app: AppHandle,
    window: tauri::WebviewWindow,
    config: AiConfig,
    instruction: String,
    text: String,
    editor_token: String,
    request_id: String,
) -> Result<AiResult, String> {
    crate::require_utility(&app, &window, "utility-ai")?;
    let url = ai::endpoint(&config)?;
    let body = ai::request(&config, &instruction, &text)?;
    let lease = app.state::<AiState>().1.acquire()?;
    let request = app
        .state::<AiState>()
        .0
        .lock()
        .map_err(|_| "AI unavailable")?
        .begin(&editor_token, &request_id)?;
    tauri::async_runtime::spawn_blocking(move||{
        let _lease=lease;
        let state=app.state::<AiState>();
        let current=||{crate::ensure_running(&app)?;state.check(&request)};
        // Require an interactive editor until transmission begins. After
        // explicit approval and send, minimizing must not discard a valid
        // response; closure, replacement and cancellation still revoke it.
        let before_send=||{crate::require_utility(&app,&window,"utility-ai")?;current()};
        let result=(||{
            before_send()?;
            let prompt=format!("Send the displayed text and instruction ({} bytes) to:\n{}\nModel: {}\n\nThe provider may retain the content. Continue?",text.len()+instruction.len(),url,config.model);
            if !crate::confirm_native(&app,"OpenSill — AI request",&prompt)?{return Err("Cancelled".into());}
            before_send()?;
            let token=key(&config)?;
            call_provider_checked(config.provider,url,body,token,&current,&before_send)
        })();
        let result=result.and_then(|text|{current()?;Ok(text)});
        let published=state.0.lock().map_err(|_|"AI unavailable")?.finish(&request,result);
        published
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
pub fn ai_cancel(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, AiState>,
    request_id: String,
) -> Result<bool, String> {
    crate::require_utility_label(window.label(), "utility-ai")?;
    crate::require_current_window(&app, &window)?;
    Ok(state
        .0
        .lock()
        .map_err(|_| "AI unavailable")?
        .cancel(&request_id))
}
#[tauri::command]
pub async fn ai_copy_result(
    app: AppHandle,
    window: tauri::WebviewWindow,
    expected_token: String,
) -> Result<bool, String> {
    crate::require_utility(&app, &window, "utility-ai")?;
    let lease = app.state::<AiState>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        crate::require_utility(&app, &window, "utility-ai")?;
        let state = app.state::<AiState>();
        let text = state
            .0
            .lock()
            .map_err(|_| "AI unavailable")?
            .result
            .as_ref()
            .filter(|(token, _)| token == &expected_token)
            .map(|(_, text)| text.clone());
        let Some(text) = text else {
            return Ok(false);
        };
        crate::require_utility(&app, &window, "utility-ai")?;
        if !state
            .0
            .lock()
            .map_err(|_| "AI unavailable")?
            .result
            .as_ref()
            .is_some_and(|(token, _)| token == &expected_token)
        {
            return Ok(false);
        }
        crate::clipboard_write::text_checked(text, || {
            crate::require_utility(&app, &window, "utility-ai").is_err()
                || !state.0.lock().is_ok_and(|editor| {
                    editor
                        .result
                        .as_ref()
                        .is_some_and(|(token, _)| token == &expected_token)
                })
        })?;
        Ok(true)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn get_ai_config(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, crate::settings::Preferences>,
    provider: Option<Provider>,
) -> Result<AiConfig, String> {
    crate::require_utility_label(window.label(), "utility-ai")?;
    crate::require_current_window(&app, &window)?;
    let s = state.get();
    Ok(provider.map(|p| s.ai_profile(p)).unwrap_or(s.ai))
}
#[tauri::command]
pub async fn save_ai_config(
    app: AppHandle,
    window: tauri::WebviewWindow,
    config: AiConfig,
    editor_token: String,
) -> Result<(), String> {
    crate::require_utility(&app, &window, "utility-ai")?;
    ai::endpoint(&config)?;
    let lease = app.state::<AiState>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        crate::require_utility(&app, &window, "utility-ai")?;
        app.state::<AiState>().check_editor(&editor_token)?;
        app.state::<crate::settings::Preferences>()
            .try_update_checked(
                |s| {
                    s.save_ai(config);
                    Ok(())
                },
                || {
                    crate::require_utility(&app, &window, "utility-ai")?;
                    app.state::<AiState>().check_editor(&editor_token)
                },
            )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
fn call_provider(
    provider: Provider,
    url: url::Url,
    body: serde_json::Value,
    token: Option<String>,
) -> Result<String, String> {
    call_provider_checked(provider, url, body, token, || Ok(()), || Ok(()))
}
fn call_provider_checked(
    provider: Provider,
    url: url::Url,
    body: serde_json::Value,
    token: Option<String>,
    current: impl Fn() -> Result<(), String>,
    before_send: impl Fn() -> Result<(), String>,
) -> Result<String, String> {
    current()?;
    let loopback = matches!(
        url.host_str(),
        Some("localhost" | "127.0.0.1" | "[::1]" | "::1")
    );
    let builder = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(60))
        .connect_timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none());
    let client = if loopback {
        builder.no_proxy()
    } else {
        builder
    }
    .build()
    .map_err(|_| "HTTP client unavailable")?;
    let mut request = client.post(url).json(&body);
    if provider == Provider::Anthropic {
        let token = token.ok_or("Store an Anthropic API key first")?;
        request = request
            .header("x-api-key", token)
            .header("anthropic-version", "2023-06-01");
    } else if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    current()?;
    before_send()?;
    let res = request.send().map_err(|e| {
        if e.is_timeout() {
            "AI request timed out"
        } else {
            "AI connection failed"
        }
    })?;
    current()?;
    if !res.status().is_success() {
        return Err(format!("AI provider HTTP {}", res.status().as_u16()));
    }
    let bytes = crate::net_response::read_checked(res, 1024 * 1024, &current)?;
    current()?;
    let value = serde_json::from_slice(&bytes).map_err(|_| "Invalid AI response")?;
    ai::response(provider, &value)
}

#[cfg(test)]
mod http_tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
    };
    fn mock(
        status: u16,
        body: &'static str,
        headers: &'static str,
    ) -> (url::Url, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let thread = std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + Duration::from_secs(8);
            let mut socket = loop {
                match listener.accept() {
                    Ok((s, _)) => break s,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && std::time::Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(10))
                    }
                    Err(e) => panic!("mock accept: {e}"),
                }
            };
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&mut socket);
            let mut head = String::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" || line.is_empty() {
                    break;
                }
                head.push_str(&line);
            }
            let size = head
                .lines()
                .find_map(|s| {
                    s.split_once(':')
                        .filter(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                        .and_then(|(_, v)| v.trim().parse::<usize>().ok())
                })
                .unwrap_or(0);
            let mut payload = vec![0; size];
            reader.read_exact(&mut payload).unwrap();
            drop(reader);
            write!(socket,"HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n{body}",body.len()).unwrap();
            head + &String::from_utf8_lossy(&payload)
        });
        (
            url::Url::parse(&format!("http://{address}/v1/chat/completions")).unwrap(),
            thread,
        )
    }
    #[test]
    fn openai_compatible_request() {
        let (url, server) = mock(200, r#"{"choices":[{"message":{"content":"ok"}}]}"#, "");
        let body =
            serde_json::json!({"model":"example","messages":[{"role":"user","content":"hello"}]});
        assert_eq!(
            call_provider(Provider::Compatible, url, body, Some("dummy-key".into())).unwrap(),
            "ok"
        );
        let request = server.join().unwrap();
        assert!(request.starts_with("POST /v1/chat/completions"));
        assert!(request
            .to_ascii_lowercase()
            .contains("authorization: bearer dummy-key"));
        assert!(request.contains("hello"));
    }
    #[test]
    fn anthropic_headers() {
        let (url, server) = mock(200, r#"{"content":[{"type":"text","text":"ok"}]}"#, "");
        assert_eq!(
            call_provider(
                Provider::Anthropic,
                url,
                serde_json::json!({}),
                Some("dummy-key".into())
            )
            .unwrap(),
            "ok"
        );
        let request = server.join().unwrap().to_ascii_lowercase();
        assert!(request.contains("x-api-key: dummy-key"));
        assert!(request.contains("anthropic-version: 2023-06-01"));
    }
    #[test]
    fn redirect_is_not_followed() {
        let (url, server) = mock(302, "{}", "Location: https://example.invalid/never\r\n");
        assert!(
            call_provider(Provider::Compatible, url, serde_json::json!({}), None)
                .unwrap_err()
                .contains("302")
        );
        server.join().unwrap();
    }
}

#[cfg(test)]
mod editor_tests {
    use super::*;
    #[test]
    fn request_identity_is_single_use_even_after_completion_or_cancellation() {
        let mut editor = Editor::default();
        for id in ["0:0", "0:01", "0:18446744073709551616"] {
            assert!(editor.begin("0", id).is_err());
        }
        let id = editor.begin("0", "0:1").unwrap();
        editor.finish(&id, Ok("first".into())).unwrap();
        assert!(editor.begin("0", "0:1").is_err());
        let next = editor.begin("0", "0:2").unwrap();
        assert!(editor.cancel(&next));
        assert!(editor.finish(&next, Ok("cancelled".into())).is_err());
        assert!(editor.begin("0", "0:2").is_err());
        assert!(editor.begin("0", "0:1").is_err());
        let seed = editor.new_page();
        assert!(editor
            .begin(&seed.editor_token, &format!("{}:1", seed.editor_token))
            .is_ok());
    }
    #[test]
    fn cancelled_or_closed_editor_never_publishes_an_obsolete_result() {
        let mut editor = Editor::default();
        assert!(editor.begin("1", "1:1").is_err());
        assert!(editor.begin("0", "0:").is_err());
        let first = editor.begin("0", "0:1").unwrap();
        assert!(!editor.cancel("0:2"));
        assert!(editor.check(&first).is_ok());
        assert!(editor.cancel(&first));
        assert!(editor.finish(&first, Ok("secret".into())).is_err());
        assert!(editor.result.is_none());
        assert!(editor.request.is_none());
        let second = editor.begin("0", "0:2").unwrap();
        editor.replace(String::new(), String::new());
        assert!(editor.finish(&second, Ok("obsolete".into())).is_err());
        assert!(editor.result.is_none());
        let third = editor.begin("1", "1:1").unwrap();
        assert!(!editor.cancel(&second));
        let result = editor.finish(&third, Ok("a\r\nb".into())).unwrap();
        assert_eq!(result.token, third);
        assert_eq!(editor.result.unwrap().1, "a\r\nb");
    }
    #[test]
    fn page_reload_revokes_pending_requests_and_preserves_seed() {
        let mut editor = Editor::default();
        editor.replace("selection".into(), "instruction".into());
        let first = editor.new_page();
        let request = format!("{}:1", first.editor_token);
        editor.begin(&first.editor_token, &request).unwrap();
        let second = editor.new_page();
        assert_ne!(first.editor_token, second.editor_token);
        assert_eq!(second.text, "selection");
        assert_eq!(second.instruction, "instruction");
        assert!(editor.finish(&request, Ok("old".into())).is_err());
        assert!(editor.begin(&first.editor_token, &request).is_err());
        let next = format!("{}:1", second.editor_token);
        editor.begin(&second.editor_token, &next).unwrap();
        assert!(!editor.cancel(&request));
        assert!(editor.finish(&next, Ok("new".into())).is_ok());
    }
    #[test]
    fn hidden_editor_before_transmission_never_contacts_the_endpoint() {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = url::Url::parse(&format!(
            "http://{}/v1/chat/completions",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let result = call_provider_checked(
            Provider::Compatible,
            url,
            serde_json::json!({}),
            None,
            || Ok(()),
            || Err("Editor hidden".into()),
        );
        assert_eq!(result.unwrap_err(), "Editor hidden");
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
    #[test]
    fn cancellation_before_send_never_contacts_the_endpoint() {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = url::Url::parse(&format!(
            "http://{}/v1/chat/completions",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let calls = std::cell::Cell::new(0);
        let result = call_provider_checked(
            Provider::Compatible,
            url,
            serde_json::json!({}),
            None,
            || {
                calls.set(calls.get() + 1);
                if calls.get() == 1 {
                    Ok(())
                } else {
                    Err("Cancelled".into())
                }
            },
            || Ok(()),
        );
        assert_eq!(result.unwrap_err(), "Cancelled");
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}

#[cfg(test)]
mod editor_credential_tests {
    use super::*;
    #[test]
    fn editor_replacement_and_reload_revoke_credential_tokens() {
        let mut editor = Editor::default();
        let first = editor.new_page().editor_token;
        assert!(editor.check_editor(&first).is_ok());
        let second = editor.new_page().editor_token;
        assert!(editor.check_editor(&first).is_err());
        assert!(editor.check_editor(&second).is_ok());
        editor.replace(String::new(), String::new());
        assert!(editor.check_editor(&second).is_err());
    }
}
