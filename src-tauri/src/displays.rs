//! Reconcile panel windows on topology/work-area changes, on the UI thread.
use opensill_core::{panel_rect, Rect};
use std::{collections::{HashMap, HashSet}, sync::{Arc, atomic::{AtomicBool, Ordering}}, time::Duration};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

pub fn reconcile(app: &AppHandle) -> tauri::Result<()> {
    let monitors = app.available_monitors()?;
    // A transient empty enumeration during sleep/docking must not destroy all windows.
    if monitors.is_empty() { return Ok(()); }
    let mut desired = HashSet::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut monitors = monitors;
    monitors.sort_by_key(|m| (m.position().x, m.position().y));
    for monitor in monitors {
        // Name is a provisional display identity, not a persistent hardware identifier.
        let name = monitor.name().map(|n| n.as_str()).unwrap_or("unknown");
        let encoded: String = name.as_bytes().iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join("");
        let count = seen.entry(encoded.clone()).or_default();
        let label = format!("panel-{encoded}-{count}");
        *count += 1;
        let area = monitor.work_area();
        let Some(r) = panel_rect(Rect{x:area.position.x,y:area.position.y,width:area.size.width,height:area.size.height},monitor.scale_factor(),92) else { continue; };
        desired.insert(label.clone());
        let existing = app.get_webview_window(&label);
        let is_new = existing.is_none();
        let panel = match existing {
            Some(w) => w,
            None => WebviewWindowBuilder::new(app, &label, WebviewUrl::App("index.html".into()))
                .title("OpenSill").decorations(false).resizable(false).skip_taskbar(true)
                .always_on_top(true).focused(false).visible(false).transparent(true).build()?,
        };
        let position = PhysicalPosition::new(r.x,r.y);
        let size = PhysicalSize::new(r.width,r.height);
        if panel.outer_position().ok() != Some(position) { panel.set_position(position)?; }
        if panel.inner_size().ok() != Some(size) { panel.set_size(size)?; }
        if is_new { panel.show()?; }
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
