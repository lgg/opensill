//! Central utility placement: the invoking monitor is captured before any dialog
//! or native worker can change focus. Use physical geometry across mixed DPI.
use opensill_core::{settings::fit_window, Rect};
use tauri::window::Monitor;
use tauri::{
    AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};
pub fn anchor(app: &AppHandle, caller: Option<&WebviewWindow>) -> Option<Monitor> {
    caller
        .and_then(|w| w.current_monitor().ok().flatten())
        .or_else(|| {
            app.cursor_position()
                .ok()
                .and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten())
        })
        .or_else(|| app.primary_monitor().ok().flatten())
}
static OPENING: std::sync::Mutex<()> = std::sync::Mutex::new(());
pub fn show(
    app: &AppHandle,
    monitor: Option<Monitor>,
    label: &str,
    page: &str,
    title: &str,
    width: f64,
    height: f64,
    reload: bool,
) -> Result<(), String> {
    let _gate = OPENING
        .try_lock()
        .map_err(|_| "Another utility is opening; retry")?;
    // The invoking display may have disappeared or returned invalid geometry.
    // Prefer a valid live monitor, not another stale snapshot. If none can
    // be placed safely, the settings recovery window can use OS placement.
    let monitor = placement_monitor(app, monitor);
    if monitor.is_none() && label != "utility-settings" {
        return Err("No usable monitor work area; refresh displays and retry".into());
    }
    let existing = app.get_webview_window(label);
    let is_new = existing.is_none();
    let w = match existing {
        Some(w) => w,
        None => WebviewWindowBuilder::new(app, label, WebviewUrl::App(page.into()))
            .title(title)
            .inner_size(width, height)
            .visible(false)
            .build()
            .map_err(|e| e.to_string())?,
    };
    let result = place(&w, monitor, width, height, reload, is_new);
    // A partially initialized window must not remain hidden forever, nor
    // display the old page after a failed payload reload. Preserve existing
    // non-reloaded editors because they can contain unsaved user changes.
    if result.is_err() && discard_failed_window(is_new, reload) {
        let _ = w.hide();
        if let Err(e) = w.destroy() {
            eprintln!("Failed utility cleanup ({label}): {e}");
        }
    }
    result
}
fn discard_failed_window(is_new: bool, reload: bool) -> bool {
    is_new || reload
}
fn usable_monitor(m: &Monitor) -> bool {
    valid_scale(m.scale_factor()) && checked_monitor_work(m).is_ok()
}
fn valid_scale(scale: f64) -> bool {
    scale.is_finite() && scale > 0.0
}
pub(crate) fn placement_monitor(app: &AppHandle, requested: Option<Monitor>) -> Option<Monitor> {
    let resolved = requested.and_then(|m| {
        let p = m.position();
        let s = m.size();
        app.monitor_from_point(
            f64::from(p.x) + f64::from(s.width) / 2.,
            f64::from(p.y) + f64::from(s.height) / 2.,
        )
        .ok()
        .flatten()
    });
    let cursor = || {
        app.cursor_position()
            .ok()
            .and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten())
            .filter(usable_monitor)
    };
    resolved
        .filter(usable_monitor)
        .or_else(cursor)
        .or_else(|| app.primary_monitor().ok().flatten().filter(usable_monitor))
        .or_else(|| {
            app.available_monitors()
                .ok()?
                .into_iter()
                .find(usable_monitor)
        })
}
pub(crate) fn checked_monitor_work(m: &Monitor) -> Result<Rect, String> {
    let p = m.position();
    let s = m.size();
    let a = m.work_area();
    crate::displays::checked_work_area(
        Rect {
            x: p.x,
            y: p.y,
            width: s.width,
            height: s.height,
        },
        Rect {
            x: a.position.x,
            y: a.position.y,
            width: a.size.width,
            height: a.size.height,
        },
    )
    .ok_or_else(|| "Invalid monitor work area".into())
}
fn place(
    w: &WebviewWindow,
    monitor: Option<Monitor>,
    width: f64,
    height: f64,
    reload: bool,
    is_new: bool,
) -> Result<(), String> {
    let work_area = monitor.as_ref().map(checked_monitor_work).transpose()?;
    if w.is_minimized().unwrap_or(false) {
        w.unminimize().map_err(|e| e.to_string())?;
    }
    // An existing editor already on its invoking monitor should not lose
    // user-chosen dimensions, placement or maximized state on every open.
    if !is_new && !reload {
        let keep = match (&monitor, w.current_monitor().ok().flatten()) {
            (Some(target), Some(current))
                if target.position() == current.position() && target.size() == current.size() =>
            {
                let area = work_area.ok_or("Invalid monitor work area")?;
                w.is_maximized().unwrap_or(false)
                    || w.outer_position()
                        .ok()
                        .zip(w.outer_size().ok())
                        .is_some_and(|(pos, size)| {
                            contains_window(
                                area,
                                Rect {
                                    x: pos.x,
                                    y: pos.y,
                                    width: size.width,
                                    height: size.height,
                                },
                            )
                        })
            }
            (None, _) => true,
            _ => false,
        };
        if keep {
            w.show().map_err(|e| e.to_string())?;
            return w.set_focus().map_err(|e| e.to_string());
        }
    }
    if w.is_maximized().unwrap_or(false) {
        w.unmaximize().map_err(|e| e.to_string())?;
    }
    if let Some(m) = monitor {
        let work = work_area.ok_or("Invalid monitor work area")?;
        // Snapshot the old logical client size BEFORE moving. Windows can
        // report either old or new physical dimensions during a DPI change;
        // never infer the user's intended logical size from that transition.
        let (logical_w, logical_h) = if is_new {
            (width, height)
        } else {
            let size = w.inner_size().map_err(|e| e.to_string())?;
            let old_scale = w.scale_factor().map_err(|e| e.to_string())?;
            (
                logical_extent(size.width, old_scale).ok_or("Invalid source DPI")?,
                logical_extent(size.height, old_scale).ok_or("Invalid source DPI")?,
            )
        };
        w.set_position(PhysicalPosition::new(work.x, work.y))
            .map_err(|e| e.to_string())?;
        let scale = m.scale_factor();
        let outer = w.outer_size().map_err(|e| e.to_string())?;
        let inner = w.inner_size().map_err(|e| e.to_string())?;
        let frame_w = outer.width.saturating_sub(inner.width);
        let frame_h = outer.height.saturating_sub(inner.height);
        let client_w = fit_client(logical_w, scale, work.width, frame_w)
            .ok_or("Monitor work area too small or invalid DPI")?;
        let client_h = fit_client(logical_h, scale, work.height, frame_h)
            .ok_or("Monitor work area too small or invalid DPI")?;
        w.set_size(PhysicalSize::new(client_w, client_h))
            .map_err(|e| e.to_string())?;
        let bounds = fit_window(
            work,
            client_w.saturating_add(frame_w),
            client_h.saturating_add(frame_h),
        )
        .ok_or("Invalid monitor work area")?;
        w.set_position(PhysicalPosition::new(bounds.x, bounds.y))
            .map_err(|e| e.to_string())?;
    }
    if reload && !is_new {
        w.eval("window.location.reload()")
            .map_err(|e| e.to_string())?;
    }
    w.show().map_err(|e| e.to_string())?;
    w.set_focus().map_err(|e| e.to_string())
}

fn logical_extent(physical: u32, scale: f64) -> Option<f64> {
    if physical == 0 || !valid_scale(scale) {
        return None;
    }
    let logical = f64::from(physical) / scale;
    (logical.is_finite() && logical > 0.0).then_some(logical)
}
fn fit_client(logical: f64, scale: f64, work: u32, frame: u32) -> Option<u32> {
    if !logical.is_finite() || logical <= 0.0 || !valid_scale(scale) {
        return None;
    }
    let available = work.checked_sub(frame).filter(|v| *v > 0)?;
    let physical = logical * scale;
    if !physical.is_finite() {
        return None;
    }
    Some(physical.round().max(1.0).min(f64::from(available)) as u32)
}
fn contains_window(work: Rect, window: Rect) -> bool {
    window.width > 0
        && window.height > 0
        && window.x >= work.x
        && window.y >= work.y
        && i64::from(window.x) + i64::from(window.width)
            <= i64::from(work.x) + i64::from(work.width)
        && i64::from(window.y) + i64::from(window.height)
            <= i64::from(work.y) + i64::from(work.height)
}

/// An owned lease is Send and survives async IPC until the native operation finishes.
/// Reopening a utility cannot replace its in-flight input or reload its result page.
#[derive(Clone, Default)]
pub struct Busy(std::sync::Arc<std::sync::atomic::AtomicBool>);
pub struct Lease(std::sync::Arc<std::sync::atomic::AtomicBool>);
impl Busy {
    pub fn acquire(&self) -> Result<Lease, String> {
        use std::sync::atomic::Ordering;
        self.0
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| {
                "This utility is already processing a request; retry when it finishes".to_owned()
            })?;
        Ok(Lease(self.0.clone()))
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::Release);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn utility_logical_size_survives_mixed_dpi_transfers() {
        let logical = logical_extent(900, 1.5).unwrap();
        assert_eq!(logical, 600.0);
        assert_eq!(fit_client(logical, 1.0, 1920, 16), Some(600));
        assert_eq!(fit_client(logical, 2.0, 1920, 32), Some(1200));
        assert_eq!(fit_client(logical, 2.0, 700, 32), Some(668));
        assert_eq!(fit_client(logical, 2.0, 32, 32), None);
        assert_eq!(fit_client(logical, f64::NAN, 1920, 32), None);
        assert_eq!(logical_extent(900, 0.0), None);
        assert_eq!(logical_extent(0, 1.0), None);
    }
    #[test]
    fn retained_window_must_fit_the_current_work_area() {
        let work = Rect {
            x: -1600,
            y: -100,
            width: 1600,
            height: 900,
        };
        assert!(contains_window(
            work,
            Rect {
                x: -1500,
                y: 0,
                width: 500,
                height: 500
            }
        ));
        assert!(!contains_window(
            work,
            Rect {
                x: -100,
                y: 0,
                width: 500,
                height: 500
            }
        ));
        assert!(!contains_window(
            work,
            Rect {
                x: -1700,
                y: 0,
                width: 500,
                height: 500
            }
        ));
        assert!(!contains_window(
            work,
            Rect {
                x: -100,
                y: 0,
                width: 0,
                height: 0
            }
        ));
    }
    #[test]
    fn failed_window_cleanup_preserves_existing_editors_only() {
        assert!(!discard_failed_window(false, false));
        assert!(discard_failed_window(true, false));
        assert!(discard_failed_window(false, true));
        assert!(discard_failed_window(true, true));
    }
    #[test]
    fn lease_blocks_until_dropped() {
        let busy = Busy::default();
        let copy = busy.clone();
        let lease = busy.acquire().unwrap();
        assert!(copy.acquire().is_err());
        drop(lease);
        assert!(copy.acquire().is_ok());
    }
}

#[cfg(test)]
mod placement_scale_tests {
    use super::*;
    #[test]
    fn invalid_destination_scale_is_never_used_for_geometry() {
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0, 0.0] {
            assert!(!valid_scale(value));
            assert!(fit_client(560., value, 1920, 16).is_none());
        }
        for value in [1.0, 1.25, 1.5, 2.0] {
            assert!(valid_scale(value));
            assert!(fit_client(560., value, 1920, 16).is_some());
        }
    }
}
