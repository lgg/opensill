//! Reconcile panel windows on topology/work-area changes, on the UI thread.
use opensill_core::{Rect,settings::{edge_rect,Mode}};
use crate::settings::Preferences;
use std::{collections::{HashMap, HashSet}, sync::{Arc, atomic::{AtomicBool, Ordering}}, time::Duration};
use std::{sync::Mutex,time::Instant};
use serde::Serialize;
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

#[derive(Clone,Serialize)]
pub struct DisplayInfo {pub id:String,pub name:String,pub x:i32,pub y:i32,pub width:u32,pub height:u32,pub work_x:i32,pub work_y:i32,pub work_width:u32,pub work_height:u32,pub scale:f64,pub focused:bool,pub panel_status:String}
#[derive(Default)]
pub struct DisplayState {reconciling:Mutex<()>,last_focus:Mutex<Option<(i32,i32)>>, displays:Mutex<Vec<DisplayInfo>>,identities:Mutex<HashMap<(String,i32,i32,u32,u32),(Instant,String)>>,creating:Mutex<HashSet<String>>,failed:Mutex<HashMap<String,(Instant,String)>>,expanded:Mutex<HashSet<String>>,keyboard_reveal:Mutex<HashMap<String,Instant>>,recovery_opening:AtomicBool,recovery_attempt:Mutex<Option<Instant>>}
impl DisplayState {
    pub fn list(&self)->Vec<DisplayInfo>{self.displays.lock().unwrap_or_else(|e|e.into_inner()).clone()}
    pub fn focused(&self,id:&str)->bool{self.displays.lock().unwrap_or_else(|e|e.into_inner()).iter().any(|d|d.id==id&&d.focused)}
    pub fn usable(&self,id:&str)->bool{self.displays.lock().unwrap_or_else(|e|e.into_inner()).iter().any(|d|d.id==id&&visible_status(&d.panel_status))}
    fn reachable(&self,id:&str)->bool{self.displays.lock().unwrap_or_else(|e|e.into_inner()).iter().any(|d|d.id==id&&reachable_status(&d.panel_status))}
    fn request_keyboard_reveal(&self,id:&str){
        self.keyboard_reveal.lock().unwrap_or_else(|e|e.into_inner()).insert(id.to_owned(),Instant::now());
    }
    fn keyboard_revealing(&self,id:&str)->bool{
        let mut requests=self.keyboard_reveal.lock().unwrap_or_else(|e|e.into_inner());
        requests.retain(|_,at|at.elapsed()<Duration::from_secs(2));
        requests.contains_key(id)
    }
    fn invalidate_identities(&self){self.identities.lock().unwrap_or_else(|e|e.into_inner()).clear();}
    // Keep known monitor IDs for the settings editor, but never authorize
    // context or target actions from an inventory we cannot currently verify.
    fn invalidate_inventory(&self){
        let mut displays=self.displays.lock().unwrap_or_else(|e|e.into_inner());
        for d in displays.iter_mut(){d.focused=false;d.panel_status="monitor inventory unavailable".into();}
    }
    fn unavailable(&self,app:&AppHandle){
        self.invalidate_inventory();
        self.expanded.lock().unwrap_or_else(|e|e.into_inner()).clear();
        self.keyboard_reveal.lock().unwrap_or_else(|e|e.into_inner()).clear();
        // Keep the windows alive for recovery, but do not leave private
        // content or a shell reservation on an unverified virtual desktop.
        for (label,panel) in app.webview_windows(){
            if label.starts_with("panel-"){
                app.state::<crate::panel_context::KeyboardContext>().clear(&label);
                let _=panel.set_focusable(false);
                #[cfg(windows)]if let Ok(hwnd)=panel.hwnd(){crate::appbar::remove(hwnd.0 as isize);}
                let _=panel.hide();
            }
        }
        if !app.state::<crate::Lifecycle>().tray_ready.load(Ordering::Acquire){self.request_recovery(app);}
    }
    fn identity(&self,name:&str,x:i32,y:i32,w:u32,h:u32)->String{
        let key=(name.to_owned(),x,y,w,h);
        let mut ids=self.identities.lock().unwrap_or_else(|e|e.into_inner());
        if let Some((at,id))=ids.get(&key){if at.elapsed()<Duration::from_secs(8){return id.clone();}}
        ids.retain(|_,(at,_)|at.elapsed()<Duration::from_secs(30));
        if ids.len()>128{ids.clear();}
        let id=hardware_identity(x,y).unwrap_or_else(||name.to_owned());
        ids.insert(key,(Instant::now(),id.clone()));id
    }
    fn creation_status(&self,id:&str)->String{
        if self.creating.lock().unwrap_or_else(|e|e.into_inner()).contains(id){return "creating".into();}
        self.failed.lock().unwrap_or_else(|e|e.into_inner()).get(id).map(|(_,e)|format!("error: {e}")).unwrap_or_else(||"pending".into())
    }
    fn schedule(&self,app:&AppHandle,id:&str){
        if app.state::<crate::Lifecycle>().quitting.load(Ordering::Acquire){return;}
        if self.failed.lock().unwrap_or_else(|e|e.into_inner()).get(id).is_some_and(|(at,_)|at.elapsed()<Duration::from_secs(5)){return;}
        if !self.creating.lock().unwrap_or_else(|e|e.into_inner()).insert(id.to_owned()){return;}
        let handle=app.clone();let id=id.to_owned();
        // Window creation must not block a Windows event callback or synchronous IPC.
        tauri::async_runtime::spawn(async move{
            let builder_app=handle.clone();let label=id.clone();
            let result=tauri::async_runtime::spawn_blocking(move||{
                if builder_app.state::<crate::Lifecycle>().quitting.load(Ordering::Acquire)||builder_app.get_webview_window(&label).is_some(){return Ok(());}
                WebviewWindowBuilder::new(&builder_app,&label,WebviewUrl::App("index.html".into()))
                    .title("OpenSill").decorations(false).resizable(false).skip_taskbar(true)
                    .always_on_top(true).focusable(false).focused(false).visible(false).transparent(true)
                    .build().map(|_|()).map_err(|e|e.to_string())
            }).await.map_err(|e|e.to_string()).and_then(|v|v);
            let state=handle.state::<DisplayState>();
            state.creating.lock().unwrap_or_else(|e|e.into_inner()).remove(&id);
            let mut failed=state.failed.lock().unwrap_or_else(|e|e.into_inner());
            match result{Ok(())=>{failed.remove(&id);},Err(e)=>{eprintln!("Create panel {id}: {e}");failed.insert(id,(Instant::now(),e));}}
            drop(failed);
            let next=handle.clone();
            let _=handle.run_on_main_thread(move||{let _=reconcile(&next);});
        });
    }
    fn request_recovery(&self,app:&AppHandle){
        if app.state::<crate::Lifecycle>().quitting.load(Ordering::Acquire)
            ||app.get_webview_window("utility-settings").is_some_and(|w|w.is_visible().unwrap_or(false)){return;}
        let mut last=self.recovery_attempt.lock().unwrap_or_else(|e|e.into_inner());
        if last.is_some_and(|at|at.elapsed()<Duration::from_secs(5))
            ||self.recovery_opening.swap(true,Ordering::AcqRel){return;}
        *last=Some(Instant::now());drop(last);
        let handle=app.clone();
        tauri::async_runtime::spawn(async move{
            let result=crate::show_settings_at(handle.clone(),None).await;
            handle.state::<DisplayState>().recovery_opening.store(false,Ordering::Release);
            if let Err(e)=result{eprintln!("Recovery settings: {e}");}
        });
    }
    fn focus(&self)->Option<(i32,i32)>{
        let mut last=self.last_focus.lock().unwrap_or_else(|e|e.into_inner());
        if let Some(p)=foreground_monitor_point(){*last=Some(p);}
        (*last).or_else(cursor_point)
    }
}
pub fn reconcile(app: &AppHandle) -> tauri::Result<()> {
    if app.state::<crate::Lifecycle>().quitting.load(Ordering::Acquire){return Ok(());}
    let state=app.state::<DisplayState>();
    // Native shell calls can dispatch nested Windows messages. Never
    // reconcile the same inventory or AppBar entries recursively.
    let Ok(_reconciling)=state.reconciling.try_lock()else{return Ok(());};
    let monitors = match app.available_monitors(){
        Ok(monitors)=>monitors,
        Err(e)=>{state.unavailable(app);return Err(e);}
    };
    // A transient empty enumeration during sleep/docking must not destroy all windows.
    if monitors.is_empty(){
        state.unavailable(app);
        return Ok(());
    }
    let settings=app.state::<Preferences>().shared().0;
    let on_display=|p:(i32,i32)|monitors.iter().any(|m|in_rect(p.0,p.1,Rect{x:m.position().x,y:m.position().y,width:m.size().width,height:m.size().height}));
    let focus=state.focus().filter(|p|on_display(*p)).or_else(||cursor_point().filter(|p|on_display(*p)))
        .or_else(||app.primary_monitor().ok().flatten().map(|m|(m.position().x,m.position().y)))
        .or_else(||monitors.first().map(|m|(m.position().x,m.position().y)));
    let mut inventory=Vec::new();
    let cursor=cursor_point();
    let mut desired = HashSet::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut monitors = monitors;
    monitors.sort_by_key(|m| (m.position().x, m.position().y));
    for monitor in monitors {
        // Hardware device interface when available; fallback name disambiguated by position.
        let fallback=monitor.name().map(|n|n.as_str()).unwrap_or("unknown");
        let identity=state.identity(fallback,monitor.position().x,monitor.position().y,monitor.size().width,monitor.size().height);
        use sha2::{Digest,Sha256};
        let encoded=format!("{:x}",Sha256::digest(identity.as_bytes()));
        let count = seen.entry(encoded.clone()).or_default();
        let label = format!("panel-{encoded}-{count}");
        *count += 1;
        let area = monitor.work_area();
        let profile=settings.profile(&label);
        let in_focus=focus.map(|(x,y)|i64::from(x)>=i64::from(monitor.position().x)&&i64::from(y)>=i64::from(monitor.position().y)&&i64::from(x)<i64::from(monitor.position().x)+i64::from(monitor.size().width)&&i64::from(y)<i64::from(monitor.position().y)+i64::from(monitor.size().height)).unwrap_or(true);
        inventory.push(DisplayInfo{id:label.clone(),name:fallback.to_owned(),x:monitor.position().x,y:monitor.position().y,width:monitor.size().width,height:monitor.size().height,work_x:area.position.x,work_y:area.position.y,work_width:area.size.width,work_height:area.size.height,scale:monitor.scale_factor(),focused:in_focus,panel_status:if profile.enabled{"pending".into()}else{"disabled".into()}});
        if !profile.enabled {continue;}
        desired.insert(label.clone());
        let Some(info)=inventory.last_mut()else{continue;};
        let work=Rect{x:area.position.x,y:area.position.y,width:area.size.width,height:area.size.height};
        let Some(full)=edge_rect(work,monitor.scale_factor(),profile.thickness,profile.edge)else{
            // A disconnected or temporarily unusable work area must not leave
            // an existing always-on-top panel or reserved shell space behind.
            if let Some(panel)=app.get_webview_window(&label){
                app.state::<crate::panel_context::KeyboardContext>().clear(&label);
                let _=panel.set_focusable(false);
                #[cfg(windows)]if let Ok(hwnd)=panel.hwnd(){crate::appbar::remove(hwnd.0 as isize);}
                let _=panel.hide();
            }
            info.panel_status="invalid work area".into();continue;
        };
        let Some(panel)=app.get_webview_window(&label)else{
            state.schedule(app,&label);info.panel_status=state.creation_status(&label);continue;
        };
        let visible=settings.mode!=Mode::FollowFocus || in_focus;
        let active=panel.is_focused().unwrap_or(false);
        let mut r=full;
        let mut overlay_fallback=false;
        let mut collapsed=false;
        {
            let mut expanded=state.expanded.lock().unwrap_or_else(|e|e.into_inner());
            if profile.autohide&&visible{
                let strip=edge_rect(work,monitor.scale_factor(),6,profile.edge).unwrap_or(full);
                let (rect,open)=opensill_core::settings::autohide_geometry(full,strip,expanded.contains(&label),active||state.keyboard_revealing(&label),cursor);
                r=rect;collapsed=!open;if open{expanded.insert(label.clone());}else{expanded.remove(&label);}
            }else{expanded.remove(&label);}
        }
        #[cfg(windows)]
        if let Ok(hwnd)=panel.hwnd(){
            let handle=hwnd.0 as isize;
            if visible&&profile.reserve_space&&!profile.autohide{
                let full=Rect{x:monitor.position().x,y:monitor.position().y,width:monitor.size().width,height:monitor.size().height};
                let thickness=edge_rect(full,monitor.scale_factor(),profile.thickness,profile.edge).map(|rect|if matches!(profile.edge,opensill_core::settings::Edge::Top|opensill_core::settings::Edge::Bottom){rect.height}else{rect.width}).unwrap_or(1);
                match crate::appbar::reserve(handle,full,profile.edge,thickness){
                    Ok(rect)=>r=rect,
                    Err(_)=>{crate::appbar::remove(handle);overlay_fallback=true;}
                }
            }else{crate::appbar::remove(handle);}
        }else if visible&&profile.reserve_space{
            overlay_fallback=true;
        }
        let position = PhysicalPosition::new(r.x,r.y);
        let size = PhysicalSize::new(r.width,r.height);
        let applied=(||->tauri::Result<()>{
            if panel.outer_position().ok()!=Some(position){panel.set_position(position)?;}
            if panel.inner_size().ok()!=Some(size){panel.set_size(size)?;}
            if visible&&!panel.is_visible().unwrap_or(false){panel.show()?;}
            if collapsed{
                app.state::<crate::panel_context::KeyboardContext>().clear(&label);
                panel.set_focusable(false)?;
            }
            if !visible{
                app.state::<crate::panel_context::KeyboardContext>().clear(&label);
                if panel.is_focused().unwrap_or(false){panel.set_focusable(false)?;}
                if panel.is_visible().unwrap_or(false){panel.hide()?;}
            }
            Ok(())
        })();
        if applied.is_err(){
            // Shell reservation is useful only when the panel actually occupies
            // its assigned position. Do not retain an invisible dead strip or
            // a previously frozen keyboard target after failed positioning.
            app.state::<crate::panel_context::KeyboardContext>().clear(&label);
            let _=panel.set_focusable(false);
            #[cfg(windows)]if let Ok(hwnd)=panel.hwnd(){crate::appbar::remove(hwnd.0 as isize);}
            let _=panel.hide();
        }
        info.panel_status=match applied{Ok(())=>if visible&&collapsed{"collapsed"}else if visible&&overlay_fallback{"visible (reservation unavailable; overlay)"}else if visible{"visible"}else{"hidden by focus"}.into(),Err(e)=>format!("error: {e}")};
    }
    // If tray installation failed, keep settings reachable even when every
    // profile is disabled or all panel creations failed. Do not revive a
    // disabled/disconnected panel with potentially private contextual content.
    let tray_ready=app.state::<crate::Lifecycle>().tray_ready.load(Ordering::Acquire);
    if needs_recovery(tray_ready,inventory.iter().map(|d|d.panel_status.as_str())){
        // A failed previous placement can leave a hidden settings window.
        // Its existence alone is not a usable recovery route.
        if !app.get_webview_window("utility-settings").is_some_and(|w|w.is_visible().unwrap_or(false)){
            state.request_recovery(app);
            // Avoid destroying the last native window before recovery opens.
            // Disabled panels suppress context while waiting.
            for (label,panel) in app.webview_windows(){
                if label.starts_with("panel-"){
                    app.state::<crate::panel_context::KeyboardContext>().clear(&label);
                    let _=panel.set_focusable(false);
                    #[cfg(windows)]if let Ok(hwnd)=panel.hwnd(){crate::appbar::remove(hwnd.0 as isize);}
                    let _=panel.hide();desired.insert(label);
                }
            }
        }
    }
    state.expanded.lock().unwrap_or_else(|e|e.into_inner()).retain(|id|desired.contains(id));
    state.keyboard_reveal.lock().unwrap_or_else(|e|e.into_inner()).retain(|id,at|desired.contains(id)&&at.elapsed()<Duration::from_secs(2));
    state.failed.lock().unwrap_or_else(|e|e.into_inner()).retain(|id,_|desired.contains(id));
    *state.displays.lock().unwrap_or_else(|e|e.into_inner())=inventory;
    for (label, panel) in app.webview_windows() {
        if label.starts_with("panel-") && !desired.contains(&label) {
            // Destroy is fallible. Revoke the retained target and hide the
            // obsolete window first, even if the native destroy fails.
            app.state::<crate::panel_context::KeyboardContext>().clear(&label);
            let _=panel.set_focusable(false);
            let _=panel.hide();
            #[cfg(windows)]if let Ok(hwnd)=panel.hwnd(){crate::appbar::remove(hwnd.0 as isize);}
            if let Err(e)=panel.destroy(){eprintln!("Remove panel {label}: {e}");}
        }
    }
    Ok(())
}

fn visible_status(status:&str)->bool{matches!(status,"visible"|"visible (reservation unavailable; overlay)")}
fn reachable_status(status:&str)->bool{visible_status(status)||status=="collapsed"}
fn needs_recovery<'a>(tray_ready:bool,statuses:impl Iterator<Item=&'a str>)->bool{
    !tray_ready&&!statuses.into_iter().any(|s|reachable_status(s)||matches!(s,"pending"|"creating"))
}
#[cfg(test)]
mod recovery_tests{
    use super::*;
    #[test]fn only_successfully_visible_panels_can_expose_context(){
        let state=DisplayState::default();
        for status in ["pending","creating","disabled","hidden by focus","invalid work area","error: failure","collapsed","visible","visible (reservation unavailable; overlay)"]{
            *state.displays.lock().unwrap()=vec![DisplayInfo{id:"panel-a".into(),name:"Monitor".into(),x:-1920,y:0,width:1920,height:1080,work_x:-1920,work_y:0,work_width:1920,work_height:1040,scale:1.,focused:true,panel_status:status.into()}];
            assert_eq!(state.usable("panel-a"),visible_status(status));
            assert_eq!(state.reachable("panel-a"),reachable_status(status));
            assert!(!state.usable("panel-b"));
        }
    }
    #[test]fn unavailable_inventory_revokes_context_but_preserves_display_identity(){
        let state=DisplayState::default();
        let display=DisplayInfo{id:"panel-a".into(),name:"Monitor".into(),x:-1920,y:0,width:1920,height:1080,work_x:-1920,work_y:0,work_width:1920,work_height:1040,scale:1.,focused:true,panel_status:"visible".into()};
        *state.displays.lock().unwrap()=vec![display.clone()];
        assert!(state.usable("panel-a")&&state.focused("panel-a"));
        state.invalidate_inventory();
        assert!(!state.usable("panel-a")&&!state.focused("panel-a"));
        let known=state.list();assert_eq!(known.len(),1);assert_eq!(known[0].id,"panel-a");assert_eq!((known[0].x,known[0].work_height),(-1920,1040));
        *state.displays.lock().unwrap()=vec![display];
        assert!(state.usable("panel-a")&&state.focused("panel-a"));
    }
    #[test]fn fallback_requires_no_usable_or_pending_panel_and_no_tray(){
        assert!(!needs_recovery(true,["disabled","error: creation failed"].into_iter()));
        assert!(!needs_recovery(false,["disabled","creating"].into_iter()));
        assert!(!needs_recovery(false,["collapsed"].into_iter()));
        assert!(!visible_status("collapsed"));assert!(reachable_status("collapsed"));
        assert!(!needs_recovery(false,["visible (reservation unavailable; overlay)"].into_iter()));
        assert!(needs_recovery(false,["hidden by focus","disabled"].into_iter()));
        assert!(needs_recovery(false,["invalid work area","error: creation failed"].into_iter()));
    }
}

pub fn start(app: AppHandle) {
    // Fallback periodic reconciliation; at most one pending UI callback.
    let pending = Arc::new(AtomicBool::new(false));
    let events=crate::display_listener::start();
    std::thread::spawn(move || loop {
        let prefs=app.state::<Preferences>().shared().0;
        let fast=matches!(prefs.mode,Mode::FollowFocus|Mode::Hybrid)||prefs.default_profile.autohide||prefs.profiles.values().any(|p|p.autohide);
        let wait=Duration::from_millis(if fast{250}else{1500});
        match events.recv_timeout(wait){
            Ok(true)=>app.state::<DisplayState>().invalidate_identities(),
            Ok(false)=>{},
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected)=>std::thread::sleep(wait),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)=>{},
        }
        if pending.swap(true, Ordering::AcqRel) { continue; }
        let handle = app.clone();
        let guard = pending.clone();
        if app.run_on_main_thread(move || {
            if let Err(error) = reconcile(&handle) { eprintln!("Panel reconciliation: {error}"); }
            guard.store(false, Ordering::Release);
        }).is_err() { break; }
    });
}

#[cfg(windows)]
fn foreground_monitor_point()->Option<(i32,i32)> {
    use windows_sys::Win32::{UI::WindowsAndMessaging::{GetForegroundWindow,GetWindowThreadProcessId},Graphics::Gdi::{MonitorFromWindow,MONITOR_DEFAULTTONEAREST,GetMonitorInfoW,MONITORINFO}};
    unsafe {
        let w=GetForegroundWindow(); if w.is_null(){return None;}
        let mut pid=0;GetWindowThreadProcessId(w,&mut pid);
        // Utility windows should not cause a different panel to disappear.
        if pid==0||pid==std::process::id(){return None;}
        // Win32 chooses the monitor with greatest intersection, or the nearest
        // monitor if the foreground window is outside the virtual desktop.
        let monitor=MonitorFromWindow(w,MONITOR_DEFAULTTONEAREST);
        if monitor.is_null(){return None;}
        let mut info:MONITORINFO=std::mem::zeroed();
        info.cbSize=std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor,&mut info)==0{return None;}
        let r=info.rcMonitor;
        if r.right<=r.left||r.bottom<=r.top{return None;}
        Some((r.left,r.top))
    }
}
#[cfg(not(windows))]
fn foreground_monitor_point()->Option<(i32,i32)>{None}

#[cfg(windows)]
fn hardware_identity(x:i32,y:i32)->Option<String>{
    use windows_sys::Win32::{Foundation::POINT,Graphics::Gdi::{MonitorFromPoint,MONITOR_DEFAULTTONULL,GetMonitorInfoW,MONITORINFOEXW,MONITORINFO,EnumDisplayDevicesW,DISPLAY_DEVICEW},UI::WindowsAndMessaging::EDD_GET_DEVICE_INTERFACE_NAME};
    unsafe{
        let monitor=MonitorFromPoint(POINT{x,y},MONITOR_DEFAULTTONULL);if monitor.is_null(){return None;}
        let mut info:MONITORINFOEXW=std::mem::zeroed();
        info.monitorInfo.cbSize=std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(monitor,(&mut info as *mut MONITORINFOEXW).cast::<MONITORINFO>())==0{return None;}
        let mut display:DISPLAY_DEVICEW=std::mem::zeroed();display.cb=std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
        if EnumDisplayDevicesW(info.szDevice.as_ptr(),0,&mut display,EDD_GET_DEVICE_INTERFACE_NAME)==0{return None;}
        let end=display.DeviceID.iter().position(|&c|c==0).unwrap_or(display.DeviceID.len());
        let id=String::from_utf16_lossy(&display.DeviceID[..end]);if id.is_empty(){None}else{Some(id)}
    }
}
#[cfg(not(windows))]
fn hardware_identity(_:i32,_:i32)->Option<String>{None}

fn in_rect(x:i32,y:i32,r:Rect)->bool{
    i64::from(x)>=i64::from(r.x)&&i64::from(y)>=i64::from(r.y)&&i64::from(x)<i64::from(r.x)+i64::from(r.width)&&i64::from(y)<i64::from(r.y)+i64::from(r.height)
}
#[cfg(windows)]
fn cursor_point()->Option<(i32,i32)>{
    use windows_sys::Win32::{Foundation::POINT,UI::WindowsAndMessaging::GetCursorPos};
    let mut p=POINT{x:0,y:0};if unsafe{GetCursorPos(&mut p)}==0{None}else{Some((p.x,p.y))}
}
#[cfg(not(windows))]
fn cursor_point()->Option<(i32,i32)>{None}
pub fn keyboard_focus(app:&AppHandle){
    let point=cursor_point();
    if app.state::<crate::Lifecycle>().quitting.load(Ordering::Acquire){return;}
    let state=app.state::<DisplayState>();
    if state.reconciling.try_lock().is_err(){return;}
    let mut panels:Vec<_>=app.webview_windows().into_iter().filter(|(label,w)|label.starts_with("panel-")&&state.reachable(label)&&w.is_visible().unwrap_or(false)).collect();
    panels.sort_by_key(|(label,w)|{
        let contains=point.is_some_and(|(x,y)|w.current_monitor().ok().flatten().is_some_and(|m|in_rect(x,y,Rect{x:m.position().x,y:m.position().y,width:m.size().width,height:m.size().height})));
        (!contains,label.clone())
    });
    if let Some((label,panel))=panels.into_iter().next(){
        // A collapsed strip is reachable by hotkey, but it is not an
        // interactive context surface. Expand it before granting focus.
        state.request_keyboard_reveal(&label);
        let _=reconcile(app);
        if !state.usable(&label){return;}
        app.state::<crate::panel_context::KeyboardContext>().capture(app,&label);
        if panel.set_focusable(true).is_err()||panel.set_focus().is_err(){
            app.state::<crate::panel_context::KeyboardContext>().clear(&label);
            let _=panel.set_focusable(false);
        }
        let _=reconcile(app);
    }else{
        let handle=app.clone();tauri::async_runtime::spawn(async move{let _=crate::show_settings_at(handle,None).await;});
    }
}

#[cfg(test)]
mod keyboard_reveal_tests{
    use super::*;
    #[test]fn reveal_request_is_specific_and_expires(){
        let state=DisplayState::default();state.request_keyboard_reveal("panel-a");
        assert!(state.keyboard_revealing("panel-a"));assert!(!state.keyboard_revealing("panel-b"));
        state.keyboard_reveal.lock().unwrap().insert("panel-a".into(),Instant::now()-Duration::from_secs(3));
        assert!(!state.keyboard_revealing("panel-a"));
        assert!(state.keyboard_reveal.lock().unwrap().is_empty());
    }
}
