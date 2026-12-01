//! Explicit user-triggered requests; credentials never returned to the UI.
use opensill_core::ai::{self,AiConfig,Provider};
use serde::Serialize;
use std::{io::Read,sync::Mutex,time::Duration};
use tauri::{AppHandle,Manager};
#[derive(Default)]
pub struct AiState(Mutex<(String,String)>,crate::utility::Busy);
impl AiState{pub fn clear(&self){*self.0.lock().unwrap_or_else(|e|e.into_inner())=(String::new(),String::new());}}
#[derive(Serialize)]
pub struct Seed{pub text:String,pub instruction:String}
#[tauri::command]
pub async fn show_ai(app:AppHandle,window:tauri::WebviewWindow,text:String,instruction:Option<String>)->Result<(),String>{
    let monitor=crate::utility::anchor(&app,Some(&window));
    show_ai_with_instruction(app,monitor,text,instruction.unwrap_or_default()).await
}
pub async fn show_ai_with_instruction(app:AppHandle,monitor:Option<tauri::window::Monitor>,text:String,instruction:String)->Result<(),String>{
    if text.trim().is_empty()||text.len()>64*1024||instruction.len()>4096{return Err("Choose text up to 64 KB and instruction up to 4 KB".into());}
    let lease=app.state::<AiState>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move||{
        let _lease=lease;
        if app.get_webview_window("utility-ai").is_some(){
            if !crate::confirm_native(&app,"OpenSill — replace AI input","Replace the current AI editor draft with this selection? Unsaved text, provider edits and results will be discarded.")?{return Ok(());}
        }
        *app.state::<AiState>().0.lock().map_err(|_|"AI unavailable")?=(text,instruction);
        if let Err(e)=crate::utility::show(&app,monitor,"utility-ai","ai.html","OpenSill — AI",650.,740.,true){
            app.state::<AiState>().clear();return Err(e);
        }
        Ok(())
    }).await.map_err(|e|e.to_string())?
}
/// Configure an optional provider even when selection and clipboard are empty
/// or disabled. Focusing an existing editor must not overwrite its draft.
#[tauri::command]
pub async fn show_ai_settings(app:AppHandle,window:tauri::WebviewWindow)->Result<(),String>{
    let monitor=crate::utility::anchor(&app,Some(&window));
    let lease=app.state::<AiState>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move||{
        let _lease=lease;
        if app.get_webview_window("utility-ai").is_none(){app.state::<AiState>().clear();}
        crate::utility::show(&app,monitor,"utility-ai","ai.html","OpenSill — AI",650.,740.,false)
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
pub fn ai_seed(window:tauri::WebviewWindow,state:tauri::State<'_,AiState>)->Result<Seed,String>{
    if window.label()!="utility-ai"{return Err("Only the AI editor can read its seed".into());}
    let (text,instruction)=state.0.lock().map_err(|_|"AI unavailable")?.clone();
    Ok(Seed{text,instruction})
}
#[tauri::command]
pub fn ai_default_endpoint(provider:Provider)->String{ai::default_endpoint(provider).into()}
#[cfg(windows)]
fn entry(config:&AiConfig)->Result<keyring::Entry,String>{
    let url=ai::endpoint(config)?;
    // Keys scoped by exact endpoint and provider to prevent cross-provider reuse.
    keyring::Entry::new("OpenSill AI",&format!("{:?}:{}",config.provider,url)).map_err(|e|e.to_string())
}
#[tauri::command]
pub async fn ai_store_key(app:AppHandle,window:tauri::WebviewWindow,config:AiConfig,key:String)->Result<(),String>{
    if window.label()!="utility-ai"{return Err("Only the AI editor can manage credentials".into());}
    let lease=app.state::<AiState>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move||{
        let _lease=lease;
        if key.trim().is_empty()||key.len()>4096||key.chars().any(char::is_control){return Err("Invalid key".into());}
        #[cfg(windows)]{entry(&config)?.set_password(&key).map_err(|e|e.to_string())}
        #[cfg(not(windows))]{let _=(config,key);Err("Secure storage not available on this platform yet".into())}
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
pub async fn ai_delete_key(app:AppHandle,window:tauri::WebviewWindow,config:AiConfig)->Result<(),String>{
    if window.label()!="utility-ai"{return Err("Only the AI editor can manage credentials".into());}
    let lease=app.state::<AiState>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move||{
        let _lease=lease;
        #[cfg(windows)]{match entry(&config)?.delete_credential(){Ok(())|Err(keyring::Error::NoEntry)=>Ok(()),Err(e)=>Err(e.to_string())}}
        #[cfg(not(windows))]{let _=config;Err("Secure storage not available".into())}
    }).await.map_err(|e|e.to_string())?
}
fn key(config:&AiConfig)->Result<Option<String>,String>{
    #[cfg(windows)]{match entry(config)?.get_password(){Ok(k)=>Ok(Some(k)),Err(keyring::Error::NoEntry)=>Ok(None),Err(e)=>Err(e.to_string())}}
    #[cfg(not(windows))]{let _=config;Ok(None)}
}
#[tauri::command]
pub async fn ai_run(app:AppHandle,window:tauri::WebviewWindow,config:AiConfig,instruction:String,text:String)->Result<String,String>{
    if window.label()!="utility-ai"{return Err("Only the AI editor can submit requests".into());}
    let url=ai::endpoint(&config)?;
    let body=ai::request(&config,&instruction,&text)?;
    let lease=app.state::<AiState>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move||{
        let _lease=lease;
        let prompt=format!("Send the displayed text and instruction ({} bytes) to:\n{}\n\nThe provider may retain the content. Continue?",text.len()+instruction.len(),url);
        if !crate::confirm_native(&app,"OpenSill — AI request",&prompt)?{return Err("Cancelled".into());}
        let token=key(&config)?;
        call_provider(config.provider,url,body,token)

    }).await.map_err(|e|e.to_string())?
}

#[tauri::command]
pub fn get_ai_config(state:tauri::State<'_,crate::settings::Preferences>,provider:Option<Provider>)->AiConfig{let s=state.get();provider.map(|p|s.ai_profile(p)).unwrap_or(s.ai)}
#[tauri::command]
pub async fn save_ai_config(app:AppHandle,window:tauri::WebviewWindow,config:AiConfig)->Result<(),String>{
    if window.label()!="utility-ai"{return Err("Only the AI editor can save provider settings".into());}
    ai::endpoint(&config)?;
    let lease=app.state::<AiState>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move||{
        let _lease=lease;
        app.state::<crate::settings::Preferences>().update(|s|s.save_ai(config))
    }).await.map_err(|e|e.to_string())?
}

fn call_provider(provider:Provider,url:url::Url,body:serde_json::Value,token:Option<String>)->Result<String,String>{
        let loopback=matches!(url.host_str(),Some("localhost"|"127.0.0.1"|"[::1]"|"::1"));
        let builder=reqwest::blocking::Client::builder().timeout(Duration::from_secs(60)).connect_timeout(Duration::from_secs(8)).redirect(reqwest::redirect::Policy::none());
        let client=if loopback{builder.no_proxy()}else{builder}.build().map_err(|_|"HTTP client unavailable")?;
        let mut request=client.post(url).json(&body);
        if provider==Provider::Anthropic{
            let token=token.ok_or("Store an Anthropic API key first")?;
            request=request.header("x-api-key",token).header("anthropic-version","2023-06-01");
        }else if let Some(token)=token{request=request.bearer_auth(token);}
        let res=request.send().map_err(|e|if e.is_timeout(){"AI request timed out"}else{"AI connection failed"})?;
        if !res.status().is_success(){return Err(format!("AI provider HTTP {}",res.status().as_u16()));}
        let mut bytes=Vec::new();res.take(1024*1024+1).read_to_end(&mut bytes).map_err(|_|"AI response read failed")?;
        if bytes.len()>1024*1024{return Err("AI response exceeds limit".into());}
        let value=serde_json::from_slice(&bytes).map_err(|_|"Invalid AI response")?;
        ai::response(provider,&value)
}

#[cfg(test)]
mod http_tests{
    use super::*;
    use std::{io::{BufRead,BufReader,Write},net::TcpListener};
    fn mock(status:u16,body:&'static str,headers:&'static str)->(url::Url,std::thread::JoinHandle<String>){
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();let address=listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let thread=std::thread::spawn(move||{
            let deadline=std::time::Instant::now()+Duration::from_secs(8);
            let mut socket=loop{match listener.accept(){Ok((s,_))=>break s,Err(e)if e.kind()==std::io::ErrorKind::WouldBlock&&std::time::Instant::now()<deadline=>std::thread::sleep(Duration::from_millis(10)),Err(e)=>panic!("mock accept: {e}")}};
            socket.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut reader=BufReader::new(&mut socket);let mut head=String::new();
            loop{let mut line=String::new();reader.read_line(&mut line).unwrap();if line=="\r\n"||line.is_empty(){break;}head.push_str(&line);}
            let size=head.lines().find_map(|s|s.split_once(':').filter(|(k,_)|k.eq_ignore_ascii_case("content-length")).and_then(|(_,v)|v.trim().parse::<usize>().ok())).unwrap_or(0);
            let mut payload=vec![0;size];reader.read_exact(&mut payload).unwrap();drop(reader);
            write!(socket,"HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n{body}",body.len()).unwrap();
            head+&String::from_utf8_lossy(&payload)
        });
        (url::Url::parse(&format!("http://{address}/v1/chat/completions")).unwrap(),thread)
    }
    #[test]fn openai_compatible_request(){
        let (url,server)=mock(200,r#"{"choices":[{"message":{"content":"ok"}}]}"#,"");
        let body=serde_json::json!({"model":"example","messages":[{"role":"user","content":"hello"}]});
        assert_eq!(call_provider(Provider::Compatible,url,body,Some("dummy-key".into())).unwrap(),"ok");
        let request=server.join().unwrap();assert!(request.starts_with("POST /v1/chat/completions"));assert!(request.to_ascii_lowercase().contains("authorization: bearer dummy-key"));assert!(request.contains("hello"));
    }
    #[test]fn anthropic_headers(){
        let (url,server)=mock(200,r#"{"content":[{"type":"text","text":"ok"}]}"#,"");
        assert_eq!(call_provider(Provider::Anthropic,url,serde_json::json!({}),Some("dummy-key".into())).unwrap(),"ok");
        let request=server.join().unwrap().to_ascii_lowercase();assert!(request.contains("x-api-key: dummy-key"));assert!(request.contains("anthropic-version: 2023-06-01"));
    }
    #[test]fn redirect_is_not_followed(){
        let (url,server)=mock(302,"{}","Location: https://example.invalid/never\r\n");
        assert!(call_provider(Provider::Compatible,url,serde_json::json!({}),None).unwrap_err().contains("302"));server.join().unwrap();
    }
}
