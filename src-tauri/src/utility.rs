//! Central utility placement: the invoking monitor is captured before any dialog
//! or native worker can change focus. Use physical geometry across mixed DPI.
use tauri::{AppHandle,Manager,WebviewWindow,WebviewWindowBuilder,WebviewUrl,PhysicalPosition,PhysicalSize};
use tauri::window::Monitor;
use opensill_core::{Rect,settings::fit_window};
pub fn anchor(app:&AppHandle,caller:Option<&WebviewWindow>)->Option<Monitor>{
    caller.and_then(|w|w.current_monitor().ok().flatten())
        .or_else(||app.cursor_position().ok().and_then(|p|app.monitor_from_point(p.x,p.y).ok().flatten()))
        .or_else(||app.primary_monitor().ok().flatten())
}
static OPENING:std::sync::Mutex<()> = std::sync::Mutex::new(());
pub fn show(app:&AppHandle,monitor:Option<Monitor>,label:&str,page:&str,title:&str,width:f64,height:f64,reload:bool)->Result<(),String>{
    let _gate=OPENING.try_lock().map_err(|_|"Another utility is opening; retry")?;
    // The target may have disappeared while a worker ran; re-resolve its physical center.
    let monitor=monitor.and_then(|m|{
        let p=m.position();let s=m.size();
        app.monitor_from_point(f64::from(p.x)+f64::from(s.width)/2.,f64::from(p.y)+f64::from(s.height)/2.).ok().flatten()
    }).or_else(||anchor(app,None));
    let existing=app.get_webview_window(label);
    let is_new=existing.is_none();
    let w=match existing{
        Some(w)=>w,
        None=>WebviewWindowBuilder::new(app,label,WebviewUrl::App(page.into()))
            .title(title).inner_size(width,height).visible(false).build().map_err(|e|e.to_string())?,
    };
    let result=place(&w,monitor,width,height,reload,is_new);
    // A partially initialized window must not remain hidden forever, nor
    // display the old page after a failed payload reload. Preserve existing
    // non-reloaded editors because they can contain unsaved user changes.
    if result.is_err()&&discard_failed_window(is_new,reload){
        let _=w.hide();
        if let Err(e)=w.destroy(){eprintln!("Failed utility cleanup ({label}): {e}");}
    }
    result
}
fn discard_failed_window(is_new:bool,reload:bool)->bool{is_new||reload}
fn place(w:&WebviewWindow,monitor:Option<Monitor>,width:f64,height:f64,reload:bool,is_new:bool)->Result<(),String>{
    if w.is_minimized().unwrap_or(false){w.unminimize().map_err(|e|e.to_string())?;}
    // An existing editor already on its invoking monitor should not lose
    // user-chosen dimensions, placement or maximized state on every open.
    if !is_new&&!reload{
        let keep=match (&monitor,w.current_monitor().ok().flatten()){
            (Some(target),Some(current)) if target.position()==current.position()&&target.size()==current.size()=>{
                let area=target.work_area();
                w.is_maximized().unwrap_or(false)||w.outer_position().ok().zip(w.outer_size().ok()).is_some_and(|(pos,size)|
                    contains_window(Rect{x:area.position.x,y:area.position.y,width:area.size.width,height:area.size.height},
                        Rect{x:pos.x,y:pos.y,width:size.width,height:size.height}))
            }
            (None,_)=>true,
            _=>false,
        };
        if keep{w.show().map_err(|e|e.to_string())?;return w.set_focus().map_err(|e|e.to_string());}
    }
    if w.is_maximized().unwrap_or(false){w.unmaximize().map_err(|e|e.to_string())?;}
    if let Some(m)=monitor{
        let area=m.work_area();let work=Rect{x:area.position.x,y:area.position.y,width:area.size.width,height:area.size.height};
        if work.width>0&&work.height>0{
            // Move first to let the window adopt the destination DPI. Set a bounded
            // physical client size afterward and use actual outer geometry for centering.
            w.set_position(PhysicalPosition::new(work.x,work.y)).map_err(|e|e.to_string())?;
            let scale=m.scale_factor();
            let outer=w.outer_size().map_err(|e|e.to_string())?;let inner=w.inner_size().map_err(|e|e.to_string())?;
            let frame_w=outer.width.saturating_sub(inner.width);let frame_h=outer.height.saturating_sub(inner.height);
            let wanted_w=if is_new{(width*scale).round() as u32}else{inner.width};
            let wanted_h=if is_new{(height*scale).round() as u32}else{inner.height};
            let client_w=wanted_w.min(work.width.saturating_sub(frame_w)).max(1);
            let client_h=wanted_h.min(work.height.saturating_sub(frame_h)).max(1);
            w.set_size(PhysicalSize::new(client_w,client_h)).map_err(|e|e.to_string())?;
            let bounds=fit_window(work,client_w.saturating_add(frame_w),client_h.saturating_add(frame_h)).ok_or("Invalid monitor work area")?;
            w.set_position(PhysicalPosition::new(bounds.x,bounds.y)).map_err(|e|e.to_string())?;
        }
    }
    if reload&&!is_new{w.eval("window.location.reload()").map_err(|e|e.to_string())?;}
    w.show().map_err(|e|e.to_string())?;
    w.set_focus().map_err(|e|e.to_string())
}

fn contains_window(work:Rect,window:Rect)->bool{
    window.width>0&&window.height>0&&window.x>=work.x&&window.y>=work.y
        &&i64::from(window.x)+i64::from(window.width)<=i64::from(work.x)+i64::from(work.width)
        &&i64::from(window.y)+i64::from(window.height)<=i64::from(work.y)+i64::from(work.height)
}

/// An owned lease is Send and survives async IPC until the native operation finishes.
/// Reopening a utility cannot replace its in-flight input or reload its result page.
#[derive(Clone,Default)]
pub struct Busy(std::sync::Arc<std::sync::atomic::AtomicBool>);
pub struct Lease(std::sync::Arc<std::sync::atomic::AtomicBool>);
impl Busy{
    pub fn acquire(&self)->Result<Lease,String>{
        use std::sync::atomic::Ordering;
        self.0.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire)
            .map_err(|_|"This utility is already processing a request; retry when it finishes".to_owned())?;
        Ok(Lease(self.0.clone()))
    }
}
impl Drop for Lease{fn drop(&mut self){self.0.store(false,std::sync::atomic::Ordering::Release);}}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn retained_window_must_fit_the_current_work_area(){
        let work=Rect{x:-1600,y:-100,width:1600,height:900};
        assert!(contains_window(work,Rect{x:-1500,y:0,width:500,height:500}));
        assert!(!contains_window(work,Rect{x:-100,y:0,width:500,height:500}));
        assert!(!contains_window(work,Rect{x:-1700,y:0,width:500,height:500}));
        assert!(!contains_window(work,Rect{x:-100,y:0,width:0,height:0}));
    }
    #[test]fn failed_window_cleanup_preserves_existing_editors_only(){
        assert!(!discard_failed_window(false,false));
        assert!(discard_failed_window(true,false));
        assert!(discard_failed_window(false,true));
        assert!(discard_failed_window(true,true));
    }
    #[test]fn lease_blocks_until_dropped(){
        let busy=Busy::default();let copy=busy.clone();let lease=busy.acquire().unwrap();
        assert!(copy.acquire().is_err());drop(lease);assert!(copy.acquire().is_ok());
    }
}
