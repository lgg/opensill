use opensill_core::{actions::{self,Action,Context,Rule,Manifest},classify};
use serde::Serialize;
use tauri::{AppHandle,Manager};
use tauri_plugin_dialog::{DialogExt,MessageDialogButtons};
use crate::settings::Preferences;
#[derive(Serialize)]
pub struct Available{pub key:String,pub name:String}
fn rules(app:&AppHandle)->Vec<(String,Rule)>{
    let settings=app.state::<Preferences>().get();
    let mut out:Vec<_>=settings.actions.into_iter().map(|r|(format!("custom:{}",r.id),r)).collect();
    for p in settings.plugins{for r in p.actions{out.push((format!("plugin:{}:{}",p.id,r.id),r));}}
    out
}
#[tauri::command]
pub fn available_actions(app:AppHandle,text:String,executable:String)->Vec<Available>{
    if text.len()>256*1024{return Vec::new();}
    let c=Context{text:&text,kind:classify(&text),executable:&executable};
    rules(&app).into_iter().filter(|(_,r)|r.matches(&c)).map(|(key,r)|Available{key,name:r.name}).collect()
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
