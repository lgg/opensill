use serde::Serialize;
use std::{sync::{Arc,Mutex},time::Duration};
#[derive(Clone,Default,Serialize)]
pub struct Metrics{pub cpu:f32,pub memory_used:u64,pub memory_total:u64}
#[derive(Clone,Default)]
pub struct Desktop(Arc<Mutex<Option<Metrics>>>);
fn sample(cpu:f32,memory_used:u64,memory_total:u64)->Option<Metrics>{
    if !cpu.is_finite()||!(0.0..=100.0).contains(&cpu)||memory_total==0||memory_used>memory_total{return None;}
    Some(Metrics{cpu,memory_used,memory_total})
}
impl Desktop{
    pub fn start(&self){
        let state=self.clone();
        std::thread::spawn(move||{
            let mut system=sysinfo::System::new();
            // CPU usage is a delta. Establish a baseline before publishing
            // the first sample, instead of displaying invented zero usage.
            system.refresh_cpu_usage();
            std::thread::sleep(Duration::from_secs(2));
            loop{
                system.refresh_cpu_usage();system.refresh_memory();
                let next=sample(system.global_cpu_usage(),system.used_memory(),system.total_memory());
                *state.0.lock().unwrap_or_else(|e|e.into_inner())=next;
                std::thread::sleep(Duration::from_secs(2));
            }
        });
    }
    pub fn metrics(&self)->Option<Metrics>{self.0.lock().unwrap_or_else(|e|e.into_inner()).clone()}
}
pub fn launch(id:&str,position:Option<(i32,i32)>)->Result<(),String>{
    let root=std::env::var_os("SystemRoot").ok_or("SystemRoot unavailable")?;
    let name=match id{"explorer"=>"explorer.exe","notepad"=>"System32/notepad.exe","calculator"=>"System32/calc.exe","task_manager"=>"System32/Taskmgr.exe",_=>return Err("Unknown application".into())};
    crate::launch::spawn(&std::path::PathBuf::from(root).join(name),None,&[],false,position)
}

use opensill_core::settings::QuickApp;
use tauri::{AppHandle,Manager};
use tauri_plugin_dialog::DialogExt;
#[derive(Clone,Serialize)]
pub struct LaunchLabel{pub id:String,pub name:String}
pub fn labels(settings:&opensill_core::settings::Settings)->Vec<LaunchLabel>{
    settings.quick_apps.iter().map(|a|LaunchLabel{id:a.id.clone(),name:a.name.clone()}).collect()
}
fn local_exe(path:&std::path::Path)->bool{
    crate::local_path::executable_directory(path).is_ok()
}
#[tauri::command]
pub fn quick_apps(app:AppHandle)->Vec<QuickApp>{app.state::<crate::settings::Preferences>().get().quick_apps}
#[tauri::command]
pub async fn choose_quick_app(app:AppHandle)->Result<Option<String>,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let Some(p)=app.dialog().file().add_filter("Windows executable",&["exe"]).blocking_pick_file()else{return Ok(None);};
        let path=p.into_path().map_err(|e|e.to_string())?;
        if !local_exe(&path){return Err("Choose a local executable".into());}
        Ok(Some(path.to_string_lossy().into_owned()))
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
pub async fn add_quick_app(app:AppHandle,name:String,executable:String)->Result<(),String>{
    tauri::async_runtime::spawn_blocking(move||{
        use sha2::{Sha256,Digest};
        if !local_exe(std::path::Path::new(&executable)){return Err("Executable not found or unsupported".into());}
        let digest=Sha256::digest(executable.to_ascii_lowercase().as_bytes());
        let item=QuickApp{id:format!("app-{digest:x}"),name:name.trim().to_owned(),executable};item.validate()?;
        app.state::<crate::settings::Preferences>().update(|s|{
            if let Some(old)=s.quick_apps.iter_mut().find(|a|a.id==item.id){*old=item;}else{s.quick_apps.push(item);}
        })
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
pub async fn remove_quick_app(app:AppHandle,id:String)->Result<(),String>{
    tauri::async_runtime::spawn_blocking(move||app.state::<crate::settings::Preferences>().try_update(|s|{
        let i=s.quick_apps.iter().position(|a|a.id==id).ok_or("Pinned app no longer exists")?;
        s.quick_apps.remove(i);Ok(())
    })).await.map_err(|e|e.to_string())?
}
#[tauri::command]
pub async fn move_quick_app(app:AppHandle,id:String,direction:i8)->Result<(),String>{
    if !matches!(direction,-1|1){return Err("Invalid move direction".into());}
    tauri::async_runtime::spawn_blocking(move||app.state::<crate::settings::Preferences>().try_update(|s|move_pin(&mut s.quick_apps,&id,direction))).await.map_err(|e|e.to_string())?
}
fn move_pin(items:&mut [QuickApp],id:&str,direction:i8)->Result<(),String>{
    if !matches!(direction,-1|1){return Err("Invalid move direction".into());}
    let i=items.iter().position(|a|a.id==id).ok_or("Pinned app no longer exists")?;
    let j=i.checked_add_signed(isize::from(direction)).filter(|&j|j<items.len()).ok_or("Pinned app is already at the list boundary")?;
    items.swap(i,j);Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn metrics_are_unavailable_until_valid_sample(){
        let state=Desktop::default();assert!(state.metrics().is_none());
        for (cpu,used,total) in [(0.0,0,0),(f32::NAN,0,1),(101.0,1,1),(1.0,2,1)]{assert!(sample(cpu,used,total).is_none());}
        assert!(sample(0.0,0,1024).is_some());
        *state.0.lock().unwrap()=sample(35.0,512,1024);
        assert_eq!(state.metrics().unwrap().cpu,35.0);
    }
    #[test]fn move_pin_rejects_stale_or_invalid_moves(){
        let make=|id:&str|QuickApp{id:id.into(),name:id.into(),executable:"C:/app.exe".into()};
        let mut items=[make("a"),make("b")];
        assert!(move_pin(&mut items,"a",-1).is_err());
        assert!(move_pin(&mut items,"b",1).is_err());
        assert!(move_pin(&mut items,"missing",1).is_err());
        assert!(move_pin(&mut items,"a",0).is_err());
        assert_eq!(items[0].id,"a");
        move_pin(&mut items,"a",1).unwrap();assert_eq!(items[0].id,"b");
        move_pin(&mut items,"a",-1).unwrap();assert_eq!(items[0].id,"a");
    }
}
pub fn launch_configured(app:&AppHandle,id:&str,position:Option<(i32,i32)>)->Result<(),String>{
    if id=="terminal"{
        let prefs=app.state::<crate::settings::Preferences>().shared().0;
        // The desktop terminal has no selected path. Honor the configured
        // working directory or explicitly use home, not OpenSill's cwd.
        let cwd=if prefs.terminal_directory.is_empty(){
            app.path().home_dir().map_err(|e|e.to_string())?
        }else{std::path::PathBuf::from(&prefs.terminal_directory)};
        if !crate::local_path::existing(&cwd)||!cwd.is_dir(){return Err("Terminal directory is unavailable; update Settings".into());}
        return crate::launch::powershell(Some(&cwd),&["-NoLogo","-NoProfile"],position);
    }
    if !id.starts_with("app-"){return launch(id,position);}
    let prefs=app.state::<crate::settings::Preferences>().shared().0;
    let item=prefs.quick_apps.iter().find(|a|a.id==id).ok_or("Pinned app no longer exists")?;
    item.validate()?;
    let path=std::path::Path::new(&item.executable);
    let cwd=crate::local_path::executable_directory(path)?;
    crate::launch::spawn(path,Some(&cwd),&[],false,position)
}
