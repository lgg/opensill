//! Reconcile panel windows on topology/work-area changes, on the UI thread.
use opensill_core::{Rect,settings::{edge_rect,Mode}};
use crate::settings::Preferences;
use std::{collections::{HashMap, HashSet}, sync::{Arc, atomic::{AtomicBool, Ordering}}, time::Duration};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

pub fn reconcile(app: &AppHandle) -> tauri::Result<()> {
    let monitors = app.available_monitors()?;
    // A transient empty enumeration during sleep/docking must not destroy all windows.
    if monitors.is_empty() { return Ok(()); }
    let settings=app.state::<Preferences>().get();
    let focus=foreground_center();
    let mut desired = HashSet::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut monitors = monitors;
    monitors.sort_by_key(|m| (m.position().x, m.position().y));
    for monitor in monitors {
        // Name is a provisional display identity, not a persistent hardware identifier.
        let fallback=monitor.name().map(|n|n.as_str()).unwrap_or("unknown");
        let identity=hardware_identity(monitor.position().x,monitor.position().y).unwrap_or_else(||fallback.to_string());
        use sha2::{Digest,Sha256};
        let encoded=format!("{:x}",Sha256::digest(identity.as_bytes()));
        let count = seen.entry(encoded.clone()).or_default();
        let label = format!("panel-{encoded}-{count}");
        *count += 1;
        let area = monitor.work_area();
        let profile=settings.profile(&label);
        if !profile.enabled {continue;}
        let in_focus=focus.map(|(x,y)|i64::from(x)>=i64::from(monitor.position().x)&&i64::from(y)>=i64::from(monitor.position().y)&&i64::from(x)<i64::from(monitor.position().x)+i64::from(monitor.size().width)&&i64::from(y)<i64::from(monitor.position().y)+i64::from(monitor.size().height)).unwrap_or(true);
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
        let position = PhysicalPosition::new(r.x,r.y);
        let size = PhysicalSize::new(r.width,r.height);
        if panel.outer_position().ok() != Some(position) { panel.set_position(position)?; }
        if panel.inner_size().ok() != Some(size) { panel.set_size(size)?; }
        let visible=settings.mode!=Mode::FollowFocus || in_focus;
        if visible && (is_new || !panel.is_visible().unwrap_or(false)) {panel.show()?;}
        if !visible && panel.is_visible().unwrap_or(false) {panel.hide()?;}
    }
    for (label, panel) in app.webview_windows() {
        if label.starts_with("panel-") && !desired.contains(&label) { panel.destroy()?; }
    }
    Ok(())
}

pub fn start(app: AppHandle) {
    // Fallback periodic reconciliation; at most one pending UI callback.
    let pending = Arc::new(AtomicBool::new(false));
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(2));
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
    use windows_sys::Win32::{Foundation::POINT,Graphics::Gdi::{MonitorFromPoint,MONITOR_DEFAULTTONULL,GetMonitorInfoW,MONITORINFOEXW,MONITORINFO,EnumDisplayDevicesW,DISPLAY_DEVICEW,EDD_GET_DEVICE_INTERFACE_NAME}};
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
