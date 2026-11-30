//! Reconcile panel windows on topology/work-area changes, on the UI thread.
use opensill_core::{Rect,settings::{edge_rect,Mode}};
use crate::settings::Preferences;
use std::{collections::{HashMap, HashSet}, sync::{Arc, atomic::{AtomicBool, Ordering}}, time::Duration};
use std::{sync::Mutex,time::Instant};
use serde::Serialize;
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

#[derive(Clone,Serialize)]
pub struct DisplayInfo {pub id:String,pub name:String,pub width:u32,pub height:u32,pub scale:f64,pub focused:bool}
#[derive(Default)]
pub struct DisplayState {last_focus:Mutex<Option<(i32,i32)>>, displays:Mutex<Vec<DisplayInfo>>,identities:Mutex<HashMap<(String,i32,i32,u32,u32),(Instant,String)>>}
impl DisplayState {
    pub fn list(&self)->Vec<DisplayInfo>{self.displays.lock().unwrap_or_else(|e|e.into_inner()).clone()}
    pub fn focused(&self,id:&str)->bool{self.displays.lock().unwrap_or_else(|e|e.into_inner()).iter().any(|d|d.id==id&&d.focused)}
    fn invalidate_identities(&self){self.identities.lock().unwrap_or_else(|e|e.into_inner()).clear();}
    fn identity(&self,name:&str,x:i32,y:i32,w:u32,h:u32)->String{
        let key=(name.to_owned(),x,y,w,h);
        let mut ids=self.identities.lock().unwrap_or_else(|e|e.into_inner());
        if let Some((at,id))=ids.get(&key){if at.elapsed()<Duration::from_secs(8){return id.clone();}}
        ids.retain(|_,(at,_)|at.elapsed()<Duration::from_secs(30));
        if ids.len()>128{ids.clear();}
        let id=hardware_identity(x,y).unwrap_or_else(||name.to_owned());
        ids.insert(key,(Instant::now(),id.clone()));id
    }
    fn focus(&self)->Option<(i32,i32)>{
        let mut last=self.last_focus.lock().unwrap_or_else(|e|e.into_inner());
        if let Some(p)=foreground_center(){*last=Some(p);}
        (*last).or_else(cursor_point)
    }
}
pub fn reconcile(app: &AppHandle) -> tauri::Result<()> {
    let monitors = app.available_monitors()?;
    // A transient empty enumeration during sleep/docking must not destroy all windows.
    if monitors.is_empty() { return Ok(()); }
    let settings=app.state::<Preferences>().get();
    let state=app.state::<DisplayState>();
    let focus=state.focus().filter(|(x,y)|monitors.iter().any(|m|in_rect(*x,*y,Rect{x:m.position().x,y:m.position().y,width:m.size().width,height:m.size().height}))).or_else(cursor_point);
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
        inventory.push(DisplayInfo{id:label.clone(),name:fallback.to_owned(),width:monitor.size().width,height:monitor.size().height,scale:monitor.scale_factor(),focused:in_focus});
        if !profile.enabled {continue;}
        let Some(r) = edge_rect(Rect{x:area.position.x,y:area.position.y,width:area.size.width,height:area.size.height},monitor.scale_factor(),profile.thickness,profile.edge) else { continue; };
        desired.insert(label.clone());
        let existing = app.get_webview_window(&label);
        let is_new = existing.is_none();
        let panel = match existing {
            Some(w) => w,
            None => WebviewWindowBuilder::new(app, &label, WebviewUrl::App("index.html".into()))
                .title("OpenSill").decorations(false).resizable(false).skip_taskbar(true)
                .always_on_top(true).focusable(false).focused(false).visible(false).transparent(true).build()?,
        };
        let visible=settings.mode!=Mode::FollowFocus || in_focus;
        let active=panel.is_focused().unwrap_or(false);
        let hover=cursor.is_some_and(|(x,y)|in_rect(x,y,r));
        let compact=profile.autohide && !active && !hover;
        let mut r=if compact {edge_rect(Rect{x:area.position.x,y:area.position.y,width:area.size.width,height:area.size.height},monitor.scale_factor(),6,profile.edge).unwrap_or(r)}else{r};
        #[cfg(windows)]
        if let Ok(hwnd)=panel.hwnd(){
            let handle=hwnd.0 as isize;
            if visible&&profile.reserve_space&&!profile.autohide{
                let full=Rect{x:monitor.position().x,y:monitor.position().y,width:monitor.size().width,height:monitor.size().height};
                let thickness=if matches!(profile.edge,opensill_core::settings::Edge::Top|opensill_core::settings::Edge::Bottom){r.height}else{r.width};
                match crate::appbar::reserve(handle,full,profile.edge,thickness){
                    Ok(rect)=>r=rect,
                    Err(e)=>{crate::appbar::remove(handle);eprintln!("AppBar reservation failed; using overlay: {e}");}
                }
            }else{crate::appbar::remove(handle);}
        }
        let position = PhysicalPosition::new(r.x,r.y);
        let size = PhysicalSize::new(r.width,r.height);
        if panel.outer_position().ok() != Some(position) { panel.set_position(position)?; }
        if panel.inner_size().ok() != Some(size) { panel.set_size(size)?; }
        if visible && (is_new || !panel.is_visible().unwrap_or(false)) {panel.show()?;}
        if !visible && panel.is_visible().unwrap_or(false) {panel.hide()?;}
    }
    // If every connected profile is disabled, retain an existing panel as recovery.
    if desired.is_empty()&&!app.state::<crate::Lifecycle>().tray_ready.load(Ordering::Acquire){
        if let Some((label,panel))=app.webview_windows().into_iter().find(|(label,_)|label.starts_with("panel-")){
            #[cfg(windows)]if let Ok(hwnd)=panel.hwnd(){crate::appbar::remove(hwnd.0 as isize);}
            let _=panel.show();desired.insert(label);
        }
    }
    *state.displays.lock().unwrap_or_else(|e|e.into_inner())=inventory;
    for (label, panel) in app.webview_windows() {
        if label.starts_with("panel-") && !desired.contains(&label) {
            #[cfg(windows)]if let Ok(hwnd)=panel.hwnd(){crate::appbar::remove(hwnd.0 as isize);}
            panel.destroy()?;
        }
    }
    Ok(())
}

pub fn start(app: AppHandle) {
    // Fallback periodic reconciliation; at most one pending UI callback.
    let pending = Arc::new(AtomicBool::new(false));
    let events=crate::display_listener::start();
    std::thread::spawn(move || loop {
        let prefs=app.state::<Preferences>().get();
        let fast=matches!(prefs.mode,Mode::FollowFocus|Mode::Hybrid)||prefs.default_profile.autohide||prefs.profiles.values().any(|p|p.autohide);
        let wait=Duration::from_millis(if fast{250}else{1500});
        match events.recv_timeout(wait){
            Ok(())=>app.state::<DisplayState>().invalidate_identities(),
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
fn foreground_center()->Option<(i32,i32)> {
    use windows_sys::Win32::{UI::WindowsAndMessaging::{GetForegroundWindow,GetWindowRect,GetWindowThreadProcessId},Foundation::RECT};
    unsafe {
        let w=GetForegroundWindow(); if w.is_null(){return None;}
        let mut pid=0;GetWindowThreadProcessId(w,&mut pid);
        // Utility windows should not cause a different panel to disappear.
        if pid==std::process::id(){return None;}
        let mut r:RECT=std::mem::zeroed();
        if GetWindowRect(w,&mut r)==0 {return None;}
        Some((((i64::from(r.left)+i64::from(r.right))/2) as i32,((i64::from(r.top)+i64::from(r.bottom))/2) as i32))
    }
}
#[cfg(not(windows))]
fn foreground_center()->Option<(i32,i32)>{None}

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
    let mut panels:Vec<_>=app.webview_windows().into_iter().filter(|(label,w)|label.starts_with("panel-")&&w.is_visible().unwrap_or(false)).collect();
    panels.sort_by_key(|(label,w)|{
        let contains=point.is_some_and(|(x,y)|w.current_monitor().ok().flatten().is_some_and(|m|in_rect(x,y,Rect{x:m.position().x,y:m.position().y,width:m.size().width,height:m.size().height})));
        (!contains,label.clone())
    });
    if let Some((label,panel))=panels.into_iter().next(){
        app.state::<crate::panel_context::KeyboardContext>().capture(app,&label);
        let _=panel.set_focusable(true);if panel.set_focus().is_err(){app.state::<crate::panel_context::KeyboardContext>().clear(&label);}
        let _=reconcile(app);
    }else{
        let handle=app.clone();tauri::async_runtime::spawn(async move{let _=crate::show_settings(handle).await;});
    }
}
