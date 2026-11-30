//! UI Automation providers may hang indefinitely; isolate them from the host.
use serde::{Deserialize,Serialize};
use std::io;
const REQUEST_LIMIT:usize=32*1024;
const RESPONSE_LIMIT:usize=64*1024;
#[derive(Serialize,Deserialize)]
pub struct Request{pub target:isize,pub pid:u32,pub parent_pid:u32,pub excluded:Vec<String>}
impl Request{
    fn valid(&self)->bool{self.target!=0&&self.pid!=0&&self.parent_pid!=0&&self.pid!=self.parent_pid&&self.excluded.len()<=100&&self.excluded.iter().all(|x|!x.trim().is_empty()&&x.trim()==x.as_str()&&x.len()<=260&&!x.contains(['\\','/'])&&!x.chars().any(char::is_control))}
}
#[cfg(windows)]
pub fn serve()->io::Result<()>{
    use uiautomation::{UIAutomation,patterns::UITextPattern};
    let mut automation=None;
    crate::worker_ipc::serve(REQUEST_LIMIT,RESPONSE_LIMIT,|r:Request|{
        if !r.valid(){return Err(crate::worker_ipc::invalid());}
        let current=||crate::foreground::target()==Some(r.target)&&crate::foreground::window_pid(r.target)==Some(r.pid);
        if !current(){return Ok(None);}
        let name=crate::foreground::window_executable(r.target);
        if name.is_empty()||r.excluded.iter().any(|e|e.eq_ignore_ascii_case(&name)){return Ok(None);}
        if automation.is_none(){automation=UIAutomation::new().ok();}
        let text=automation.as_ref().and_then(|a|{
            let root=a.get_raw_view_walker().ok()?;
            let belongs=|element:&uiautomation::UIElement|->Option<bool>{
                // Prove the element is in the foreground window's UIA ancestry.
                // A renderer PID can legitimately differ from the browser window PID.
                let mut node=element.clone();
                for _ in 0..64{
                    let pid=node.get_process_id().ok()? as u32;
                    if pid==r.parent_pid||pid==std::process::id()||node.is_password().ok()?{return Some(false);}
                    let executable=crate::foreground::process_executable(pid);
                    if executable.is_empty()||r.excluded.iter().any(|e|e.eq_ignore_ascii_case(&executable)){return Some(false);}
                    let handle=node.get_native_window_handle().ok()?;
                    let hwnd:isize=handle.into();
                    if hwnd==r.target{return Some(pid==r.pid);}
                    node=root.get_parent(&node).ok()?;
                }
                Some(false)
            };
            let element=a.get_focused_element().ok()?;
            if !belongs(&element)?{return None;}
            let pattern=element.get_pattern::<UITextPattern>().ok()?;
            let ranges=pattern.get_selection().ok()?;
            if ranges.len()!=1{return None;}
            let range=ranges.first()?;
            let enclosing=range.get_enclosing_element().ok()?;
            if !belongs(&enclosing)?{return None;}
            let text=range.get_text(8193).ok()?;
            if text.trim().is_empty()||text.chars().count()>8192{return None;}
            Some(text)
        });
        Ok(if current(){text}else{None})
    })
}
#[cfg(not(windows))]
pub fn serve()->io::Result<()>{Err(io::Error::new(io::ErrorKind::Unsupported,"Windows adapter only"))}
#[cfg(windows)]
#[derive(Default)]
pub struct Reader(crate::worker_ipc::Client<Request,Option<String>>);
#[cfg(windows)]
impl Reader{
    pub fn read(&mut self,request:Request,cancel:impl Fn()->bool)->Result<Option<String>,crate::worker_ipc::TransportError>{
        self.0.request_cancellable("--opensill-selection-worker",request,REQUEST_LIMIT,RESPONSE_LIMIT,std::time::Duration::from_millis(1200),cancel)
    }
    pub fn reset(&mut self){self.0.reset();}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn never_capture_host(){assert!(!Request{target:1,pid:1,parent_pid:1,excluded:vec![]}.valid());assert!(Request{target:1,pid:2,parent_pid:1,excluded:vec![]}.valid());}
}
