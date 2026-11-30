//! Selection state is independent of the clipboard. Native UIA calls are supervised
//! in a separate process, with generation and exact window identity checks.
use std::{sync::{Arc, Mutex, atomic::{AtomicBool,AtomicU64, Ordering}}, time::{Duration, Instant}};
use crate::clipboard::Snapshot;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
struct Target{hwnd:isize,pid:u32}
fn target(hwnd:Option<isize>)->Option<Target>{let hwnd=hwnd?;Some(Target{hwnd,pid:crate::foreground::window_pid(hwnd)?})}
#[derive(Clone)]
struct Captured{at:Instant,target:Target,epoch:u64,policy:u64,value:Snapshot}
#[derive(Clone)]
pub struct SelectionState{
    value:Arc<Mutex<Option<Captured>>>,
    enabled:Arc<AtomicBool>,
    generation:Arc<AtomicU64>,
    status:Arc<Mutex<&'static str>>,
}
impl Default for SelectionState{
    fn default()->Self{Self{value:Arc::new(Mutex::new(None)),enabled:Arc::new(AtomicBool::new(true)),generation:Arc::new(AtomicU64::new(0)),status:Arc::new(Mutex::new("waiting"))}}
}
impl SelectionState{
    pub fn enabled(&self)->bool{self.enabled.load(Ordering::Acquire)}
    pub fn generation(&self)->u64{self.generation.load(Ordering::Acquire)}
    pub fn status(&self)->&'static str{if !self.enabled(){"paused"}else{*self.status.lock().unwrap_or_else(|e|e.into_inner())}}
    pub fn invalidate(&self){
        self.generation.fetch_add(1,Ordering::AcqRel);
        *self.value.lock().unwrap_or_else(|e|e.into_inner())=None;
    }
    pub fn set_enabled(&self,enabled:bool){
        if self.enabled.swap(enabled,Ordering::AcqRel)!=enabled{self.invalidate();}
    }
    pub fn snapshot(&self,policy:u64)->Option<Snapshot>{self.for_target(crate::foreground::target(),policy)}
    pub(crate) fn for_target(&self,hwnd:Option<isize>,policy:u64)->Option<Snapshot>{
        let id=target(hwnd)?;
        if !self.enabled(){return None;}
        self.value.lock().unwrap_or_else(|e|e.into_inner()).as_ref()
            .filter(|s|s.at.elapsed()<Duration::from_secs(2)&&s.target==id&&s.epoch==self.generation()&&s.policy==policy)
            .map(|s|s.value.clone())
    }
    fn publish(&self,id:Target,epoch:u64,policy:u64,value:Option<Snapshot>){
        let mut slot=self.value.lock().unwrap_or_else(|e|e.into_inner());
        if self.enabled()&&self.generation()==epoch{
            *slot=value.map(|value|Captured{at:Instant::now(),target:id,epoch,policy,value});
        }
    }
    fn set_status(&self,status:&'static str){*self.status.lock().unwrap_or_else(|e|e.into_inner())=status;}
    #[cfg(windows)]
    pub fn start(&self,app:tauri::AppHandle){
        use tauri::Manager;
        use crate::{selection_worker::{Reader,Request},worker_ipc::TransportError};
        let state=self.clone();
        std::thread::spawn(move||{
            let mut reader=Reader::default();
            let mut failed:Option<(Target,Instant)>=None;let mut last_epoch=state.generation();let mut last_policy=None;let mut last_target=None;
            loop{
                if !state.enabled(){reader.reset();failed=None;std::thread::sleep(Duration::from_millis(450));continue;}
                let epoch=state.generation();
                let prefs=app.state::<crate::settings::Preferences>().shared().0;let policy=prefs.capture_policy();
                if epoch!=last_epoch||last_policy!=Some(policy){failed=None;last_epoch=epoch;last_policy=Some(policy);}
                let Some(id)=target(crate::foreground::target())else{
                    // Frozen keyboard-panel context is held separately. Do not retain
                    // a live selection across an observed loss of foreground.
                    *state.value.lock().unwrap_or_else(|e|e.into_inner())=None;
                    last_target=None;failed=None;state.set_status("no external target");std::thread::sleep(Duration::from_millis(450));continue;};
                if last_target!=Some(id){
                    *state.value.lock().unwrap_or_else(|e|e.into_inner())=None;
                    last_target=Some(id);failed=None;
                }
                if failed.is_some_and(|(t,at)|t==id&&at.elapsed()<Duration::from_secs(8)){
                    std::thread::sleep(Duration::from_millis(450));continue;
                }
                let executable=crate::foreground::window_executable(id.hwnd);
                if executable.is_empty()||prefs.excludes(&executable){
                    state.publish(id,epoch,policy,None);state.set_status("excluded or unidentified application");
                    std::thread::sleep(Duration::from_millis(450));continue;
                }
                let request=Request{target:id.hwnd,pid:id.pid,parent_pid:std::process::id(),excluded:prefs.excluded_apps.clone()};
                match reader.read(request,||!state.enabled()||state.generation()!=epoch||target(crate::foreground::target())!=Some(id)||app.state::<crate::settings::Preferences>().shared().0.capture_policy()!=policy){
                    Ok(text)=>{
                        failed=None;
                        if target(crate::foreground::target())==Some(id){
                            state.set_status(if text.is_some(){"ready"}else{"no readable selection"});
                            let value=text.map(|text|Snapshot{kind:opensill_core::classify(&text),text,status:"ready".into(),source:"selection".into(),files:Vec::new(),image_available:false,sequence:None});
                            state.publish(id,epoch,policy,value);
                        }else{state.publish(id,epoch,policy,None);}
                    }
                    Err(TransportError::Cancelled)=>{failed=None;state.publish(id,epoch,policy,None);continue;}
                    Err(e)=>{
                        failed=Some((id,Instant::now()));
                        state.publish(id,epoch,policy,None);
                        state.set_status(if e==TransportError::Timeout{"selection provider timed out"}else{"selection worker unavailable"});
                    }
                }
                std::thread::sleep(Duration::from_millis(450));
            }
        });
    }
    #[cfg(not(windows))]
    pub fn start(&self,_:tauri::AppHandle){}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn old_generation_cannot_publish_after_resume(){
        let s=SelectionState::default();let id=Target{hwnd:1,pid:2};let generation=s.generation();
        s.set_enabled(false);s.set_enabled(true);
        s.publish(id,generation,0,Some(Snapshot{text:"old".into(),kind:opensill_core::ContextKind::Text,status:"ready".into(),source:"selection".into(),files:vec![],image_available:false,sequence:None}));
        assert!(s.value.lock().unwrap().is_none());
        s.publish(id,s.generation(),0,Some(Snapshot{text:"new".into(),kind:opensill_core::ContextKind::Text,status:"ready".into(),source:"selection".into(),files:vec![],image_available:false,sequence:None}));
        assert!(s.value.lock().unwrap().is_some());s.invalidate();assert!(s.value.lock().unwrap().is_none());
    }
}
