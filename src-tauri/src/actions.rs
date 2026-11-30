use opensill_core::{actions::{self,Action,Context,Rule,Manifest,HttpMethod},classify};
use serde::Serialize;
use tauri::{AppHandle,Manager};
use tauri_plugin_dialog::{DialogExt,MessageDialogButtons};
use crate::settings::Preferences;
#[derive(Clone,Serialize)]
pub struct Available{pub key:String,pub name:String}
fn rules(app:&AppHandle)->Vec<(String,Rule)>{
    let settings=app.state::<Preferences>().get();
    let mut out:Vec<_>=settings.actions.into_iter().map(|r|(format!("custom:{}",r.id),r)).collect();
    for p in settings.plugins{for r in p.actions{out.push((format!("plugin:{}:{}",p.id,r.id),r));}}
    out
}
#[tauri::command]
pub fn available_actions(app:AppHandle,text:String,executable:String)->Vec<Available>{
    matching_actions(&app,&text,&[],&executable)
}
pub(crate) fn matching_actions(app:&AppHandle,text:&str,files:&[String],executable:&str)->Vec<Available>{
    if text.len()>256*1024{return Vec::new();}
    let c=Context{text,kind:classify(text),executable};
    rules(app).into_iter().filter(|(_,r)|{
        if files.len()!=1{return r.matches(&c);}
        match &r.trigger{
            actions::Trigger::FileExtension{..}=>files.iter().all(|p|r.matches(&Context{text:p,kind:opensill_core::ContextKind::Path,executable})),
            _=>r.matches(&c),
        }
    }).map(|(key,r)|Available{key,name:r.name}).collect()
}
#[tauri::command]
pub async fn run_action(app:AppHandle,key:String,text:String,executable:String)->Result<(),String>{
    let r=rules(&app).into_iter().find(|(k,_)|k==&key).map(|(_,r)|r).ok_or("Action was removed")?;
    r.validate()?;
    if !r.matches(&Context{text:&text,kind:classify(&text),executable:&executable}){return Err("Context no longer matches".into());}
    match r.action{
        Action::Ai{instruction}=>crate::ai::show_ai_with_instruction(app,text,instruction).await,
        Action::PowerShell{template}=>crate::confirm_terminal(app,template).await.map(|_|()),
        action=>tauri::async_runtime::spawn_blocking(move||{
            match action{
                Action::Url{template}=>{
                    let url=actions::render_url(&template,&text)?;
                    if !confirm(&app,&format!("Open this URL?\n{url}")){return Ok(());}
                    crate::open_browser(url,&app.state::<Preferences>().get().browser)
                }
                Action::Copy{template}=>{
                    let result=actions::substitute(&template,&text)?;
                    arboard::Clipboard::new().and_then(|mut c|c.set_text(result)).map_err(|e|e.to_string())
                }
                Action::Http{url,method}=>{
                    use std::{io::Read,time::Duration};
                    let mut url=actions::http_url(&url)?;
                    if method==HttpMethod::Get{url.query_pairs_mut().append_pair("selection",&text);}
                    if !confirm(&app,&format!("Send selected text ({} bytes) to {}?",text.len(),url.origin().ascii_serialization())){return Ok(());}
                    if text.len()>64*1024{return Err("HTTP action input too large".into());}
                    let client=reqwest::blocking::Client::builder().timeout(Duration::from_secs(20)).redirect(reqwest::redirect::Policy::none()).build().map_err(|_|"HTTP client unavailable")?;
                    let request=if method==HttpMethod::Get{client.get(url)}else{client.post(url).json(&serde_json::json!({"selection":text}))};
                    let res=request.send().map_err(|_|"HTTP action failed")?;
                    if !res.status().is_success(){return Err(format!("HTTP {}",res.status().as_u16()));}
                    let mut data=Vec::new();res.take(256*1024+1).read_to_end(&mut data).map_err(|_|"HTTP read failed")?;
                    if data.len()>256*1024{return Err("Response too large".into());}
                    show_result(&app,String::from_utf8_lossy(&data).into_owned())
                }
                Action::Shortcut{chord}=>{
                    let keys=actions::parse_chord(&chord)?;
                    let target=crate::foreground::target().ok_or("No target window")?;
                    if !crate::foreground::executable().eq_ignore_ascii_case(&executable){return Err("Target application changed".into());}
                    if !confirm(&app,&format!("Send {chord} to the active application?\nFocus the target before confirming.")){return Ok(());}
                    // Confirmation can change foreground: never send to an unrelated app.
                    if !crate::foreground::restore_target(target)||!crate::foreground::executable().eq_ignore_ascii_case(&executable){return Err("Target application lost focus".into());}
                    send_chord(&keys)
                }
                Action::Rpc{executable:program,args,method}=>{
                    if !confirm(&app,&format!("Run external plugin?\n{program}\nMethod: {method}\nIt will receive the selection and app name and runs with your OS permissions.")){return Ok(());}
                    let result=crate::plugin_rpc::execute(&program,&args,&method,&text,&executable)?;
                    show_result(&app,result)
                }
                Action::Program{executable,args}=>{
                    let path=std::path::Path::new(&executable);
                    if !path.is_absolute()||!path.is_file()||!path.extension().is_some_and(|e|e.eq_ignore_ascii_case("exe")){return Err("Select an absolute .exe path".into());}
                    let args=args.iter().map(|a|actions::substitute(a,&text)).collect::<Result<Vec<_>,_>>()?;
                    let preview=format!("Executable:\n{executable}\n\nArguments:\n{:?}",args);
                    if preview.chars().count()>1000{return Err("Command preview too long".into());}
                    if !confirm(&app,&preview){return Ok(());}
                    std::process::Command::new(path).args(args).spawn().map(|_|()).map_err(|e|e.to_string())
                }
                _=>Err("Invalid action".into())
            }
        }).await.map_err(|e|e.to_string())?,
    }
}
fn confirm(app:&AppHandle,text:&str)->bool{app.dialog().message(text).title("OpenSill — custom action").buttons(MessageDialogButtons::YesNo).blocking_show()}
#[tauri::command]
pub async fn import_manifest(app:AppHandle)->Result<Option<Manifest>,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let Some(path)=app.dialog().file().add_filter("OpenSill plugin manifest",&["json"]).blocking_pick_file()else{return Ok(None);};
        let path=path.into_path().map_err(|e|e.to_string())?;
        if std::fs::metadata(&path).map_err(|e|e.to_string())?.len()>128*1024{return Err("Manifest too large".into());}
        let raw=std::fs::read(path).map_err(|e|e.to_string())?;
        let plugin:Manifest=serde_json::from_slice(&raw).map_err(|e|e.to_string())?;plugin.validate()?;
        Ok(Some(plugin)) // Preview in settings; no automatic execution or install.
    }).await.map_err(|e|e.to_string())?
}

fn show_result(app:&AppHandle,text:String)->Result<(),String>{
    let state=app.state::<crate::ActionResult>();
    *state.0.lock().map_err(|_|"Result unavailable")?=text;
    let handle=app.clone();
    tauri::async_runtime::spawn(async move{let _=crate::show_result_window(handle).await;});
    Ok(())
}
#[cfg(windows)]
pub(crate) fn send_chord(keys:&[u16])->Result<(),String>{
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{keybd_event,KEYEVENTF_KEYUP,KEYEVENTF_EXTENDEDKEY};
    for &key in keys{unsafe{keybd_event(key as u8,0,if key==0x5b{KEYEVENTF_EXTENDEDKEY}else{0},0);}}
    for &key in keys.iter().rev(){unsafe{keybd_event(key as u8,0,KEYEVENTF_KEYUP|if key==0x5b{KEYEVENTF_EXTENDEDKEY}else{0},0);}}
    Ok(())
}
#[cfg(not(windows))]
pub(crate) fn send_chord(_: &[u16])->Result<(),String>{Err("Windows adapter only".into())}
