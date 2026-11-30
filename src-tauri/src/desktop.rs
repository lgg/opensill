use serde::Serialize;
use std::{sync::{Arc,Mutex},time::Duration};
#[derive(Clone,Default,Serialize)]
pub struct Metrics{pub cpu:f32,pub memory_used:u64,pub memory_total:u64}
#[derive(Clone,Default)]
pub struct Desktop(Arc<Mutex<Metrics>>);
impl Desktop{
    pub fn start(&self){
        let state=self.clone();
        std::thread::spawn(move||{
            let mut system=sysinfo::System::new();
            loop{
                system.refresh_cpu_usage();system.refresh_memory();
                let next=Metrics{cpu:system.global_cpu_usage(),memory_used:system.used_memory(),memory_total:system.total_memory()};
                *state.0.lock().unwrap_or_else(|e|e.into_inner())=next;
                std::thread::sleep(Duration::from_secs(2));
            }
        });
    }
    pub fn metrics(&self)->Metrics{self.0.lock().unwrap_or_else(|e|e.into_inner()).clone()}
}
#[cfg(windows)]
pub fn launch(id:&str)->Result<(),String>{
    let root=std::env::var_os("SystemRoot").ok_or("SystemRoot unavailable")?;
    let name=match id{"explorer"=>"explorer.exe","notepad"=>"System32/notepad.exe","calculator"=>"System32/calc.exe","terminal"=>"System32/WindowsPowerShell/v1.0/powershell.exe","task_manager"=>"System32/Taskmgr.exe",_=>return Err("Unknown application".into())};
    std::process::Command::new(std::path::PathBuf::from(root).join(name)).spawn().map(|_|()).map_err(|e|e.to_string())
}
#[cfg(not(windows))]
pub fn launch(_: &str)->Result<(),String>{Err("Windows adapter only".into())}
