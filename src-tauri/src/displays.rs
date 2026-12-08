//! Reconcile panel windows on topology/work-area changes, on the UI thread.
use crate::settings::Preferences;
use opensill_core::{
    settings::{edge_rect, Mode},
    Rect,
};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};
use std::{sync::Mutex, time::Instant};
#[path = "monitor_identity.rs"]
mod identity;
use identity::{monitor_labels, unique_active_device_id, MonitorIdentity};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelStatus {
    Pending,
    Creating,
    Disabled,
    HiddenByFocus,
    InvalidWorkArea,
    InventoryUnavailable,
    Collapsed,
    Visible,
    OverlayFallback,
    Error(String),
}

impl PanelStatus {
    fn visible(&self) -> bool {
        matches!(self, Self::Visible | Self::OverlayFallback)
    }
    fn reachable(&self) -> bool {
        self.visible() || matches!(self, Self::Collapsed)
    }
    fn pending(&self) -> bool {
        matches!(self, Self::Pending | Self::Creating)
    }
    // Diagnostic reports exclude raw native error messages.
    pub(crate) fn diagnostic_label(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Creating => "creating",
            Self::Disabled => "disabled",
            Self::HiddenByFocus => "hidden by focus",
            Self::InvalidWorkArea => "invalid work area",
            Self::InventoryUnavailable => "monitor inventory unavailable",
            Self::Collapsed => "collapsed",
            Self::Visible => "visible",
            Self::OverlayFallback => "visible (reservation unavailable; overlay)",
            Self::Error(_) => "error",
        }
    }
}

impl Serialize for PanelStatus {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Error(message) => serializer.serialize_str(&format!("error: {message}")),
            _ => serializer.serialize_str(self.diagnostic_label()),
        }
    }
}

#[derive(Clone, Serialize)]
pub struct DisplayInfo {
    pub id: String,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub work_x: i32,
    pub work_y: i32,
    pub work_width: u32,
    pub work_height: u32,
    pub scale: f64,
    pub focused: bool,
    pub panel_status: PanelStatus,
}
/// Poll only the shared data that has a consumer on a connected display
/// or in the open Desktop utility. Collapsed/autohide panels remain
/// consumers so expanding them does not have to cold-start native audio.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct WidgetDemand {
    pub audio: bool,
    pub media: bool,
    pub metrics: bool,
    pub selection: bool,
}
fn widget_demand<'a>(
    prefs: &opensill_core::settings::Settings,
    ids: impl IntoIterator<Item = &'a str>,
    desktop: bool,
) -> WidgetDemand {
    let mut result = WidgetDemand {
        audio: desktop,
        media: false,
        metrics: desktop,
        selection: false,
    };
    for id in ids {
        let profile = prefs.profile(id);
        if !profile.enabled {
            continue;
        }
        result.audio |= profile.show_call || profile.show_media;
        result.media |= profile.show_media;
        result.metrics |= profile.show_metrics;
        result.selection |= profile.show_context && profile.prefer_selection;
    }
    result
}
fn inventory_demand(
    prefs: &opensill_core::settings::Settings,
    displays: &[DisplayInfo],
    desktop: bool,
) -> WidgetDemand {
    // Hidden-by-focus, failed and not-yet-created panels have no consumer.
    // Keep collapsed edge strips warm for immediate expansion.
    widget_demand(
        prefs,
        displays
            .iter()
            .filter(|d| d.panel_status.reachable())
            .map(|d| d.id.as_str()),
        desktop,
    )
}
pub(crate) fn demand(app: &AppHandle) -> WidgetDemand {
    let prefs = app.state::<Preferences>().shared().0;
    // Query the utility before taking the display lock. Native visibility
    // queries may synchronize with the UI thread.
    let desktop = app
        .get_webview_window("utility-desktop")
        .is_some_and(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(true));
    let state = app.state::<DisplayState>();
    let displays = state.displays.lock().unwrap_or_else(|e| e.into_inner());
    inventory_demand(&prefs, &displays, desktop)
}
#[derive(Default)]
pub struct DisplayState {
    reconciling: Mutex<()>,
    topology_epoch: AtomicU64,
    last_focus: Mutex<Option<(i32, i32)>>,
    displays: Mutex<Vec<DisplayInfo>>,
    identities: Mutex<HashMap<(u64, String, i32, i32, u32, u32), (Instant, Option<String>)>>,
    ambiguous_hardware: Mutex<HashSet<String>>,
    creating: Mutex<HashSet<String>>,
    failed: Mutex<HashMap<String, (Instant, String)>>,
    expanded: Mutex<HashSet<String>>,
    keyboard_reveal: Mutex<HashMap<String, Instant>>,
    recovery_opening: AtomicBool,
    recovery_attempt: Mutex<Option<Instant>>,
}
impl DisplayState {
    pub(crate) fn topology_generation(&self) -> u64 {
        self.topology_epoch.load(Ordering::Acquire)
    }
    pub fn list(&self) -> Vec<DisplayInfo> {
        self.displays
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
    pub fn focused(&self, id: &str) -> bool {
        self.displays
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|d| d.id == id && d.focused)
    }
    pub fn usable(&self, id: &str) -> bool {
        self.displays
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|d| d.id == id && d.panel_status.visible())
    }
    fn reachable(&self, id: &str) -> bool {
        self.displays
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|d| d.id == id && d.panel_status.reachable())
    }
    fn request_keyboard_reveal(&self, id: &str) {
        self.keyboard_reveal
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.to_owned(), Instant::now());
    }
    fn keyboard_revealing(&self, id: &str) -> bool {
        let mut requests = self
            .keyboard_reveal
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        requests.retain(|_, at| at.elapsed() < Duration::from_secs(2));
        requests.contains_key(id)
    }
    fn topology_changed(&self) {
        // Revoke the old inventory immediately, even when reconciliation is
        // queued behind another native window operation.
        {
            let mut displays = self.displays.lock().unwrap_or_else(|e| e.into_inner());
            self.topology_epoch.fetch_add(1, Ordering::AcqRel);
            invalidate(&mut displays);
        }
        self.identities
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }
    // A missed native notification must revoke the old review epoch before
    // repositioning or showing a window on a different physical layout.
    fn begin_inventory(&self, epoch: u64, mut next: Vec<DisplayInfo>) -> Option<u64> {
        let mut current = self.displays.lock().unwrap_or_else(|e| e.into_inner());
        if self.topology_generation() != epoch {
            return None;
        }
        if physical_topology_changed(&current, &next) {
            let next_epoch = self
                .topology_epoch
                .fetch_add(1, Ordering::AcqRel)
                .wrapping_add(1);
            invalidate(&mut next);
            *current = next;
            Some(next_epoch)
        } else {
            Some(epoch)
        }
    }

    fn publish_inventory(&self, epoch: u64, inventory: Vec<DisplayInfo>) -> Option<u64> {
        let mut current = self.displays.lock().unwrap_or_else(|e| e.into_inner());
        if self.topology_epoch.load(Ordering::Acquire) != epoch {
            return None;
        }
        // Periodic reconciliation is also a fallback when a device event
        // was missed. Physical geometry, DPI or identity changes revoke
        // pending context reviews even without a native topology broadcast.
        let published = if physical_topology_changed(&current, &inventory) {
            self.topology_epoch
                .fetch_add(1, Ordering::AcqRel)
                .wrapping_add(1)
        } else {
            epoch
        };
        *current = inventory;
        Some(published)
    }
    // Keep known monitor IDs for the settings editor, but never authorize
    // context or target actions from an inventory we cannot currently verify.
    fn invalidate_inventory(&self) {
        let mut displays = self.displays.lock().unwrap_or_else(|e| e.into_inner());
        if displays
            .iter()
            .any(|d| d.panel_status != PanelStatus::InventoryUnavailable)
        {
            self.topology_epoch.fetch_add(1, Ordering::AcqRel);
        }
        invalidate(&mut displays);
    }
    fn unavailable(&self, app: &AppHandle) {
        self.invalidate_inventory();
        self.expanded
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.keyboard_reveal
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        // Keep the windows alive for recovery, but do not leave private
        // content or a shell reservation on an unverified virtual desktop.
        for (label, panel) in app.webview_windows() {
            if label.starts_with("panel-") {
                app.state::<crate::panel_context::KeyboardContext>()
                    .clear(&label);
                let _ = panel.set_focusable(false);
                #[cfg(windows)]
                if let Ok(hwnd) = panel.hwnd() {
                    crate::appbar::remove(hwnd.0 as isize);
                }
                let _ = panel.hide();
            }
        }
        if !app
            .state::<crate::Lifecycle>()
            .tray_ready
            .load(Ordering::Acquire)
        {
            self.request_recovery(app);
        }
    }
    fn identity(&self, epoch: u64, name: &str, x: i32, y: i32, w: u32, h: u32) -> Option<String> {
        let key = (epoch, name.to_owned(), x, y, w, h);
        let mut ids = self.identities.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, id)) = ids.get(&key) {
            if at.elapsed() < Duration::from_secs(1) {
                return id.clone();
            }
        }
        ids.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(30));
        if ids.len() > 128 {
            ids.clear();
        }
        let id = hardware_identity(Rect {
            x,
            y,
            width: w,
            height: h,
        });
        ids.insert(key, (Instant::now(), id.clone()));
        id
    }
    fn creation_status(&self, id: &str) -> PanelStatus {
        if self
            .creating
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(id)
        {
            return PanelStatus::Creating;
        }
        self.failed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .map(|(_, e)| PanelStatus::Error(e.clone()))
            .unwrap_or(PanelStatus::Pending)
    }
    fn schedule(&self, app: &AppHandle, id: &str) {
        if app
            .state::<crate::Lifecycle>()
            .quitting
            .load(Ordering::Acquire)
        {
            return;
        }
        if self
            .failed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(5))
        {
            return;
        }
        if !self
            .creating
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.to_owned())
        {
            return;
        }
        let handle = app.clone();
        let id = id.to_owned();
        // Window creation must not block a Windows event callback or synchronous IPC.
        tauri::async_runtime::spawn(async move {
            let builder_app = handle.clone();
            let label = id.clone();
            let result = tauri::async_runtime::spawn_blocking(move || {
                if builder_app
                    .state::<crate::Lifecycle>()
                    .quitting
                    .load(Ordering::Acquire)
                    || builder_app.get_webview_window(&label).is_some()
                {
                    return Ok(());
                }
                WebviewWindowBuilder::new(
                    &builder_app,
                    &label,
                    WebviewUrl::App("index.html".into()),
                )
                .title("OpenSill")
                .decorations(false)
                .shadow(false)
                .resizable(false)
                .skip_taskbar(true)
                .always_on_top(true)
                .focusable(false)
                .focused(false)
                .visible(false)
                .transparent(true)
                .build()
                .map(|_| ())
                .map_err(|e| e.to_string())
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|v| v);
            let state = handle.state::<DisplayState>();
            state
                .creating
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            let mut failed = state.failed.lock().unwrap_or_else(|e| e.into_inner());
            match result {
                Ok(()) => {
                    failed.remove(&id);
                }
                Err(e) => {
                    eprintln!("Create panel {id}: {e}");
                    failed.insert(id, (Instant::now(), e));
                }
            }
            drop(failed);
            let next = handle.clone();
            let _ = handle.run_on_main_thread(move || {
                let _ = reconcile(&next);
            });
        });
    }
    fn request_recovery(&self, app: &AppHandle) {
        if app
            .state::<crate::Lifecycle>()
            .quitting
            .load(Ordering::Acquire)
            || app
                .get_webview_window("utility-settings")
                .is_some_and(|w| w.is_visible().unwrap_or(false))
        {
            return;
        }
        let mut last = self
            .recovery_attempt
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|at| at.elapsed() < Duration::from_secs(5))
            || self.recovery_opening.swap(true, Ordering::AcqRel)
        {
            return;
        }
        *last = Some(Instant::now());
        drop(last);
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            let result = crate::show_settings_at(handle.clone(), None).await;
            handle
                .state::<DisplayState>()
                .recovery_opening
                .store(false, Ordering::Release);
            if let Err(e) = result {
                eprintln!("Recovery settings: {e}");
            }
        });
    }
    fn focus(&self) -> Option<(i32, i32)> {
        let mut last = self.last_focus.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(p) = foreground_monitor_point() {
            *last = Some(p);
        }
        (*last).or_else(cursor_point)
    }
}
pub fn reconcile(app: &AppHandle) -> tauri::Result<()> {
    if app
        .state::<crate::Lifecycle>()
        .quitting
        .load(Ordering::Acquire)
    {
        return Ok(());
    }
    let state = app.state::<DisplayState>();
    // Native shell calls can dispatch nested Windows messages. Never
    // reconcile the same inventory or AppBar entries recursively.
    let Ok(_reconciling) = state.reconciling.try_lock() else {
        return Ok(());
    };
    let epoch = state.topology_epoch.load(Ordering::Acquire);
    let monitors = match app.available_monitors() {
        Ok(monitors) => monitors,
        Err(e) => {
            state.unavailable(app);
            return Err(e);
        }
    };
    // A transient empty enumeration during sleep/docking must not destroy all windows.
    if monitors.is_empty() {
        state.unavailable(app);
        return Ok(());
    }
    let settings = app.state::<Preferences>().shared().0;
    let on_display = |p: (i32, i32)| {
        monitors.iter().any(|m| {
            in_rect(
                p.0,
                p.1,
                Rect {
                    x: m.position().x,
                    y: m.position().y,
                    width: m.size().width,
                    height: m.size().height,
                },
            )
        })
    };
    let focus = state
        .focus()
        .filter(|p| on_display(*p))
        .or_else(|| cursor_point().filter(|p| on_display(*p)))
        .or_else(|| {
            app.primary_monitor()
                .ok()
                .flatten()
                .map(|m| (m.position().x, m.position().y))
        })
        .or_else(|| monitors.first().map(|m| (m.position().x, m.position().y)));
    let mut inventory = Vec::new();
    let cursor = cursor_point();
    let mut desired = HashSet::new();
    let mut monitors = monitors;
    monitors.sort_by_key(|m| (m.position().x, m.position().y));
    let identities: Vec<_> = monitors
        .iter()
        .map(|monitor| {
            let name = monitor.name().map(|n| n.as_str()).unwrap_or("unknown");
            MonitorIdentity {
                hardware: state.identity(
                    epoch,
                    name,
                    monitor.position().x,
                    monitor.position().y,
                    monitor.size().width,
                    monitor.size().height,
                ),
                name: name.to_owned(),
                x: monitor.position().x,
                y: monitor.position().y,
            }
        })
        .collect();
    let labels = {
        let mut ambiguous = state
            .ambiguous_hardware
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        monitor_labels(&identities, &mut ambiguous)
    };
    let Some(labels) = labels else {
        state.unavailable(app);
        return Ok(());
    };
    let next_topology = monitors
        .iter()
        .zip(&labels)
        .map(|(monitor, label)| {
            let position = monitor.position();
            let size = monitor.size();
            DisplayInfo {
                id: label.clone(),
                name: monitor
                    .name()
                    .map(|name| name.as_str())
                    .unwrap_or("unknown")
                    .to_owned(),
                x: position.x,
                y: position.y,
                width: size.width,
                height: size.height,
                work_x: position.x,
                work_y: position.y,
                work_width: 0,
                work_height: 0,
                scale: monitor.scale_factor(),
                focused: false,
                panel_status: PanelStatus::InventoryUnavailable,
            }
        })
        .collect();
    let Some(epoch) = state.begin_inventory(epoch, next_topology) else {
        return Ok(());
    };

    for (monitor, label) in monitors.into_iter().zip(labels) {
        let fallback = monitor.name().map(|n| n.as_str()).unwrap_or("unknown");
        let area = monitor.work_area();
        let full_monitor = Rect {
            x: monitor.position().x,
            y: monitor.position().y,
            width: monitor.size().width,
            height: monitor.size().height,
        };
        let mut work = checked_work_area(
            full_monitor,
            Rect {
                x: area.position.x,
                y: area.position.y,
                width: area.size.width,
                height: area.size.height,
            },
        );
        // A monitor enumeration can contain stale or mismatched work-area
        // geometry after docking, DPI changes or shell reservation updates.
        // Never position a panel outside its validated physical monitor.
        #[cfg(windows)]
        if work.is_none() {
            work = live_work_area(full_monitor);
        }
        let profile = settings.profile(&label);
        let in_focus = focus
            .map(|(x, y)| {
                i64::from(x) >= i64::from(monitor.position().x)
                    && i64::from(y) >= i64::from(monitor.position().y)
                    && i64::from(x)
                        < i64::from(monitor.position().x) + i64::from(monitor.size().width)
                    && i64::from(y)
                        < i64::from(monitor.position().y) + i64::from(monitor.size().height)
            })
            .unwrap_or(true);
        let visible = settings.mode != Mode::FollowFocus || in_focus;
        let panel = app.get_webview_window(&label);
        let reserve = profile.enabled && visible && profile.reserve_space && !profile.autohide;
        #[cfg(windows)]
        if !reserve {
            if let Some(hwnd) = panel.as_ref().and_then(|panel| panel.hwnd().ok()) {
                if crate::appbar::remove(hwnd.0 as isize) {
                    // The initial monitor snapshot still excludes our old
                    // reservation. Ask Windows again before placing an overlay.
                    work = live_work_area(full_monitor);
                }
            }
        }
        // A zero-size work area communicates unavailable geometry to the
        // settings editor without inventing a usable placement.
        let reported_work = work.unwrap_or(Rect {
            x: full_monitor.x,
            y: full_monitor.y,
            width: 0,
            height: 0,
        });
        inventory.push(DisplayInfo {
            id: label.clone(),
            name: fallback.to_owned(),
            x: full_monitor.x,
            y: full_monitor.y,
            width: full_monitor.width,
            height: full_monitor.height,
            work_x: reported_work.x,
            work_y: reported_work.y,
            work_width: reported_work.width,
            work_height: reported_work.height,
            scale: monitor.scale_factor(),
            focused: in_focus,
            panel_status: if profile.enabled {
                PanelStatus::Pending
            } else {
                PanelStatus::Disabled
            },
        });
        if !profile.enabled {
            continue;
        }
        desired.insert(label.clone());
        let Some(info) = inventory.last_mut() else {
            continue;
        };
        let Some((work, full)) = work.and_then(|work| {
            edge_rect(
                work,
                monitor.scale_factor(),
                profile.thickness,
                profile.edge,
            )
            .map(|rect| (work, rect))
        }) else {
            // A disconnected or temporarily unusable work area must not leave
            // an existing always-on-top panel or reserved shell space behind.
            if let Some(panel) = app.get_webview_window(&label) {
                app.state::<crate::panel_context::KeyboardContext>()
                    .clear(&label);
                let _ = panel.set_focusable(false);
                #[cfg(windows)]
                if let Ok(hwnd) = panel.hwnd() {
                    crate::appbar::remove(hwnd.0 as isize);
                }
                let _ = panel.hide();
            }
            info.panel_status = PanelStatus::InvalidWorkArea;
            continue;
        };
        let Some(panel) = panel else {
            state.schedule(app, &label);
            info.panel_status = state.creation_status(&label);
            continue;
        };
        let active = panel.is_focused().unwrap_or(false);
        let mut r = full;
        let mut overlay_fallback = false;
        let mut collapsed = false;
        {
            let mut expanded = state.expanded.lock().unwrap_or_else(|e| e.into_inner());
            if profile.autohide && visible {
                let strip =
                    edge_rect(work, monitor.scale_factor(), 6, profile.edge).unwrap_or(full);
                let (rect, open) = opensill_core::settings::autohide_geometry(
                    full,
                    strip,
                    expanded.contains(&label),
                    active || state.keyboard_revealing(&label),
                    cursor,
                );
                r = rect;
                collapsed = !open;
                if open {
                    expanded.insert(label.clone());
                } else {
                    expanded.remove(&label);
                }
            } else {
                expanded.remove(&label);
            }
        }
        #[cfg(windows)]
        if let Ok(hwnd) = panel.hwnd() {
            let handle = hwnd.0 as isize;
            if reserve {
                let thickness = edge_rect(
                    full_monitor,
                    monitor.scale_factor(),
                    profile.thickness,
                    profile.edge,
                )
                .map(|rect| {
                    if matches!(
                        profile.edge,
                        opensill_core::settings::Edge::Top | opensill_core::settings::Edge::Bottom
                    ) {
                        rect.height
                    } else {
                        rect.width
                    }
                })
                .unwrap_or(1);
                match crate::appbar::reserve(handle, full_monitor, profile.edge, thickness) {
                    Ok(rect) => r = rect,
                    Err(_) => {
                        crate::appbar::remove(handle);
                        overlay_fallback = true;
                        if let Some((refreshed, overlay)) =
                            live_work_area(full_monitor).and_then(|area| {
                                edge_rect(
                                    area,
                                    monitor.scale_factor(),
                                    profile.thickness,
                                    profile.edge,
                                )
                                .map(|rect| (area, rect))
                            })
                        {
                            info.work_x = refreshed.x;
                            info.work_y = refreshed.y;
                            info.work_width = refreshed.width;
                            info.work_height = refreshed.height;
                            r = overlay;
                        } else {
                            info.work_width = 0;
                            info.work_height = 0;
                            info.panel_status = PanelStatus::InvalidWorkArea;
                            app.state::<crate::panel_context::KeyboardContext>()
                                .clear(&label);
                            let _ = panel.set_focusable(false);
                            let _ = panel.hide();
                            continue;
                        }
                    }
                }
            }
        } else if reserve {
            overlay_fallback = true;
        }
        let position = PhysicalPosition::new(r.x, r.y);
        let size = PhysicalSize::new(r.width, r.height);
        let applied = (|| -> tauri::Result<()> {
            if panel.outer_position().ok() != Some(position) {
                panel.set_position(position)?;
            }
            if panel.inner_size().ok() != Some(size) {
                panel.set_size(size)?;
            }
            if visible && !panel.is_visible().unwrap_or(false) {
                panel.show()?;
            }
            if collapsed {
                app.state::<crate::panel_context::KeyboardContext>()
                    .clear(&label);
                panel.set_focusable(false)?;
            }
            if !visible {
                app.state::<crate::panel_context::KeyboardContext>()
                    .clear(&label);
                panel.set_focusable(false)?;
                if panel.is_visible().unwrap_or(false) {
                    panel.hide()?;
                }
            }
            Ok(())
        })();
        if applied.is_err() {
            // Shell reservation is useful only when the panel actually occupies
            // its assigned position. Do not retain an invisible dead strip or
            // a previously frozen keyboard target after failed positioning.
            app.state::<crate::panel_context::KeyboardContext>()
                .clear(&label);
            let _ = panel.set_focusable(false);
            #[cfg(windows)]
            if let Ok(hwnd) = panel.hwnd() {
                crate::appbar::remove(hwnd.0 as isize);
            }
            let _ = panel.hide();
        }
        info.panel_status = match applied {
            Ok(()) => {
                if visible && collapsed {
                    PanelStatus::Collapsed
                } else if visible && overlay_fallback {
                    PanelStatus::OverlayFallback
                } else if visible {
                    PanelStatus::Visible
                } else {
                    PanelStatus::HiddenByFocus
                }
            }
            Err(e) => PanelStatus::Error(e.to_string()),
        };
    }
    // A dock/resume event can arrive during window positioning. Do not
    // destroy windows from the obsolete topology or reauthorize its context.
    if state.topology_epoch.load(Ordering::Acquire) != epoch {
        return Ok(());
    }
    // If tray installation failed, keep settings reachable even when every
    // profile is disabled or all panel creations failed. Do not revive a
    // disabled/disconnected panel with potentially private contextual content.
    let tray_ready = app
        .state::<crate::Lifecycle>()
        .tray_ready
        .load(Ordering::Acquire);
    if needs_recovery(tray_ready, inventory.iter().map(|d| &d.panel_status)) {
        // A failed previous placement can leave a hidden settings window.
        // Its existence alone is not a usable recovery route.
        if !app
            .get_webview_window("utility-settings")
            .is_some_and(|w| w.is_visible().unwrap_or(false))
        {
            state.request_recovery(app);
            // Avoid destroying the last native window before recovery opens.
            // Disabled panels suppress context while waiting.
            for (label, panel) in app.webview_windows() {
                if label.starts_with("panel-") {
                    app.state::<crate::panel_context::KeyboardContext>()
                        .clear(&label);
                    let _ = panel.set_focusable(false);
                    #[cfg(windows)]
                    if let Ok(hwnd) = panel.hwnd() {
                        crate::appbar::remove(hwnd.0 as isize);
                    }
                    let _ = panel.hide();
                    desired.insert(label);
                }
            }
        }
    }
    state
        .expanded
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|id| desired.contains(id));
    state
        .keyboard_reveal
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|id, at| desired.contains(id) && at.elapsed() < Duration::from_secs(2));
    state
        .failed
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|id, _| desired.contains(id));
    let Some(published_epoch) = state.publish_inventory(epoch, inventory) else {
        return Ok(());
    };
    for (label, panel) in app.webview_windows() {
        if state.topology_epoch.load(Ordering::Acquire) != published_epoch {
            break;
        }
        if label.starts_with("panel-") && !desired.contains(&label) {
            // Destroy is fallible. Revoke the retained target and hide the
            // obsolete window first, even if the native destroy fails.
            app.state::<crate::panel_context::KeyboardContext>()
                .clear(&label);
            let _ = panel.set_focusable(false);
            let _ = panel.hide();
            #[cfg(windows)]
            if let Ok(hwnd) = panel.hwnd() {
                crate::appbar::remove(hwnd.0 as isize);
            }
            if let Err(e) = panel.destroy() {
                eprintln!("Remove panel {label}: {e}");
            }
        }
    }
    Ok(())
}

/// Work areas and panel visibility can change because of our own AppBar
/// or focus/autohide; they do not represent a new physical topology.
fn physical_topology_changed(old: &[DisplayInfo], new: &[DisplayInfo]) -> bool {
    if old.is_empty() {
        return false;
    }
    if old.len() != new.len() {
        return true;
    }
    old.iter().any(|a| {
        !new.iter().any(|b| {
            a.id == b.id
                && a.name == b.name
                && a.x == b.x
                && a.y == b.y
                && a.width == b.width
                && a.height == b.height
                && a.scale.to_bits() == b.scale.to_bits()
        })
    })
}
fn invalidate(displays: &mut [DisplayInfo]) {
    for d in displays {
        d.focused = false;
        d.panel_status = PanelStatus::InventoryUnavailable;
    }
}
pub(crate) fn checked_work_area(full: Rect, work: Rect) -> Option<Rect> {
    (work.width > 0
        && work.height > 0
        && work.x >= full.x
        && work.y >= full.y
        && i64::from(work.x) + i64::from(work.width) <= i64::from(full.x) + i64::from(full.width)
        && i64::from(work.y) + i64::from(work.height) <= i64::from(full.y) + i64::from(full.height))
    .then_some(work)
}
#[cfg(windows)]
fn live_work_area(full: Rect) -> Option<Rect> {
    use windows_sys::Win32::{
        Foundation::{POINT, RECT},
        Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONULL},
    };
    let monitor = unsafe {
        MonitorFromPoint(
            POINT {
                x: full.x,
                y: full.y,
            },
            MONITOR_DEFAULTTONULL,
        )
    };
    if monitor.is_null() {
        return None;
    }
    let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
        return None;
    }
    let rect = |r: RECT| {
        Some(Rect {
            x: r.left,
            y: r.top,
            width: u32::try_from(i64::from(r.right) - i64::from(r.left)).ok()?,
            height: u32::try_from(i64::from(r.bottom) - i64::from(r.top)).ok()?,
        })
    };
    if rect(info.rcMonitor)? != full {
        return None;
    }
    checked_work_area(full, rect(info.rcWork)?)
}
fn needs_recovery<'a>(tray_ready: bool, statuses: impl Iterator<Item = &'a PanelStatus>) -> bool {
    !tray_ready && !statuses.into_iter().any(|s| s.reachable() || s.pending())
}
#[cfg(test)]
mod recovery_tests {
    use super::*;

    #[test]
    fn only_successfully_visible_panels_can_expose_context() {
        let state = DisplayState::default();
        use PanelStatus::*;
        for (status, visible, reachable) in [
            (Pending, false, false),
            (Creating, false, false),
            (Disabled, false, false),
            (HiddenByFocus, false, false),
            (InvalidWorkArea, false, false),
            (InventoryUnavailable, false, false),
            (Error("failure".into()), false, false),
            (Collapsed, false, true),
            (Visible, true, true),
            (OverlayFallback, true, true),
        ] {
            *state.displays.lock().unwrap() = vec![DisplayInfo {
                id: "panel-a".into(),
                name: "Monitor".into(),
                x: -1920,
                y: 0,
                width: 1920,
                height: 1080,
                work_x: -1920,
                work_y: 0,
                work_width: 1920,
                work_height: 1040,
                scale: 1.,
                focused: true,
                panel_status: status,
            }];
            assert_eq!(state.usable("panel-a"), visible);
            assert_eq!(state.reachable("panel-a"), reachable);
            assert!(!state.usable("panel-b"));
        }
    }
    #[test]
    fn typed_panel_status_preserves_ui_labels_and_sanitizes_errors() {
        use PanelStatus::*;
        for (status, label) in [
            (Pending, "pending"),
            (Creating, "creating"),
            (Disabled, "disabled"),
            (HiddenByFocus, "hidden by focus"),
            (InvalidWorkArea, "invalid work area"),
            (InventoryUnavailable, "monitor inventory unavailable"),
            (Collapsed, "collapsed"),
            (Visible, "visible"),
            (
                OverlayFallback,
                "visible (reservation unavailable; overlay)",
            ),
        ] {
            assert_eq!(
                serde_json::to_value(&status).unwrap(),
                serde_json::Value::String(label.into())
            );
            assert_eq!(status.diagnostic_label(), label);
        }
        let failure = Error("private path".into());
        assert_eq!(failure.diagnostic_label(), "error");
        assert_eq!(
            serde_json::to_value(&failure).unwrap(),
            serde_json::Value::String("error: private path".into())
        );
        assert!(!failure.reachable());
    }
    #[test]
    fn unavailable_inventory_revokes_context_but_preserves_display_identity() {
        let state = DisplayState::default();
        let display = DisplayInfo {
            id: "panel-a".into(),
            name: "Monitor".into(),
            x: -1920,
            y: 0,
            width: 1920,
            height: 1080,
            work_x: -1920,
            work_y: 0,
            work_width: 1920,
            work_height: 1040,
            scale: 1.,
            focused: true,
            panel_status: PanelStatus::Visible,
        };
        *state.displays.lock().unwrap() = vec![display.clone()];
        assert!(state.usable("panel-a") && state.focused("panel-a"));
        state.invalidate_inventory();
        assert!(!state.usable("panel-a") && !state.focused("panel-a"));
        let known = state.list();
        assert_eq!(known.len(), 1);
        assert_eq!(known[0].id, "panel-a");
        assert_eq!((known[0].x, known[0].work_height), (-1920, 1040));
        *state.displays.lock().unwrap() = vec![display];
        assert!(state.usable("panel-a") && state.focused("panel-a"));
    }
    #[test]
    fn topology_change_revokes_old_inventory_and_rejects_late_publication() {
        let state = DisplayState::default();
        let display = DisplayInfo {
            id: "panel-a".into(),
            name: "Monitor".into(),
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            work_x: 0,
            work_y: 0,
            work_width: 1920,
            work_height: 1040,
            scale: 1.,
            focused: true,
            panel_status: PanelStatus::Visible,
        };
        let epoch = state.topology_epoch.load(Ordering::Acquire);
        assert_eq!(
            state.publish_inventory(epoch, vec![display.clone()]),
            Some(epoch)
        );
        state.topology_changed();
        assert!(!state.usable("panel-a"));
        assert!(state
            .publish_inventory(epoch, vec![display.clone()])
            .is_none());
        assert!(state
            .publish_inventory(state.topology_generation(), vec![display])
            .is_some());
        assert!(state.usable("panel-a"));
    }
    #[test]
    fn topology_is_revoked_before_native_panel_changes() {
        let state = DisplayState::default();
        let display = DisplayInfo {
            id: "panel-a".into(),
            name: "Monitor".into(),
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            work_x: 0,
            work_y: 0,
            work_width: 1920,
            work_height: 1040,
            scale: 1.0,
            focused: true,
            panel_status: PanelStatus::Visible,
        };
        let epoch = state.topology_generation();
        assert_eq!(
            state.publish_inventory(epoch, vec![display.clone()]),
            Some(epoch)
        );
        assert_eq!(
            state.begin_inventory(epoch, vec![display.clone()]),
            Some(epoch)
        );
        assert!(state.usable("panel-a"));
        let mut moved = display.clone();
        moved.x = -1920;
        let new_epoch = state.begin_inventory(epoch, vec![moved.clone()]).unwrap();
        assert_ne!(new_epoch, epoch);
        assert!(!state.usable("panel-a"));
        assert!(!state.focused("panel-a"));
        assert!(state.publish_inventory(epoch, vec![display]).is_none());
        assert_eq!(
            state.publish_inventory(new_epoch, vec![moved]),
            Some(new_epoch)
        );
        assert!(state.usable("panel-a"));
    }

    #[test]
    fn polling_revokes_reviews_on_missed_topology_or_dpi_events() {
        let state = DisplayState::default();
        let mut display = DisplayInfo {
            id: "panel-a".into(),
            name: "Monitor".into(),
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            work_x: 0,
            work_y: 0,
            work_width: 1920,
            work_height: 1040,
            scale: 1.,
            focused: true,
            panel_status: PanelStatus::Visible,
        };
        let epoch = state.topology_generation();
        assert_eq!(
            state.publish_inventory(epoch, vec![display.clone()]),
            Some(epoch)
        );
        display.focused = false;
        display.work_height = 1000;
        display.panel_status = PanelStatus::Collapsed;
        assert_eq!(
            state.publish_inventory(epoch, vec![display.clone()]),
            Some(epoch)
        );
        display.scale = 1.5;
        let next = state
            .publish_inventory(epoch, vec![display.clone()])
            .unwrap();
        assert_ne!(next, epoch);
        assert!(state
            .publish_inventory(epoch, vec![display.clone()])
            .is_none());
        display.x = -1920;
        let moved = state
            .publish_inventory(next, vec![display.clone()])
            .unwrap();
        assert_ne!(moved, next);
        state.invalidate_inventory();
        let unavailable = state.topology_generation();
        assert_ne!(unavailable, moved);
        state.invalidate_inventory();
        assert_eq!(state.topology_generation(), unavailable);
        assert!(state
            .publish_inventory(moved, vec![display.clone()])
            .is_none());
        assert_eq!(
            state.publish_inventory(unavailable, vec![display]),
            Some(unavailable)
        );
    }
    #[test]
    fn physical_topology_comparison_ignores_enumeration_order_but_not_removed_or_replaced_displays()
    {
        let a = DisplayInfo {
            id: "panel-a".into(),
            name: "Monitor".into(),
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            work_x: 0,
            work_y: 0,
            work_width: 1920,
            work_height: 1040,
            scale: 1.,
            focused: true,
            panel_status: PanelStatus::Visible,
        };
        let mut b = a.clone();
        b.id = "panel-b".into();
        b.x = -1920;
        assert!(!physical_topology_changed(
            &[a.clone(), b.clone()],
            &[b.clone(), a.clone()]
        ));
        assert!(physical_topology_changed(
            &[a.clone(), b.clone()],
            &[a.clone()]
        ));
        b.id = "panel-c".into();
        assert!(physical_topology_changed(&[a.clone()], &[b]));
    }
    #[test]
    fn refreshed_work_area_must_belong_to_same_physical_display() {
        let full = Rect {
            x: -1920,
            y: -100,
            width: 1920,
            height: 1080,
        };
        let valid = Rect {
            x: -1920,
            y: -100,
            width: 1920,
            height: 1040,
        };
        assert_eq!(checked_work_area(full, valid), Some(valid));
        assert!(checked_work_area(full, Rect { x: -1921, ..valid }).is_none());
        assert!(checked_work_area(full, Rect { height: 0, ..valid }).is_none());
        assert!(checked_work_area(
            full,
            Rect {
                height: 1081,
                ..valid
            }
        )
        .is_none());
    }
    #[test]
    fn fallback_requires_no_usable_or_pending_panel_and_no_tray() {
        use PanelStatus::*;
        assert!(!needs_recovery(
            true,
            [Disabled, Error("creation failed".into())].iter()
        ));
        assert!(!needs_recovery(false, [Disabled, Creating].iter()));
        assert!(!needs_recovery(false, [Collapsed].iter()));
        assert!(!Collapsed.visible());
        assert!(Collapsed.reachable());
        assert!(!needs_recovery(false, [OverlayFallback].iter()));
        assert!(needs_recovery(false, [HiddenByFocus, Disabled].iter()));
        assert!(needs_recovery(
            false,
            [InvalidWorkArea, Error("creation failed".into())].iter()
        ));
    }
}

pub fn start(app: AppHandle) {
    // Fallback periodic reconciliation; at most one pending UI callback.
    let pending = Arc::new(AtomicBool::new(false));
    let events = crate::display_listener::start();
    std::thread::spawn(move || loop {
        if crate::ensure_running(&app).is_err() {
            break;
        }
        let prefs = app.state::<Preferences>().shared().0;
        let fast = matches!(prefs.mode, Mode::FollowFocus | Mode::Hybrid)
            || prefs.default_profile.autohide
            || prefs.profiles.values().any(|p| p.autohide);
        let wait = Duration::from_millis(if fast { 250 } else { 1500 });
        match events.recv_timeout(wait) {
            Ok(true) => app.state::<DisplayState>().topology_changed(),
            Ok(false) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => std::thread::sleep(wait),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        }
        if crate::ensure_running(&app).is_err() {
            break;
        }
        if pending.swap(true, Ordering::AcqRel) {
            continue;
        }
        let handle = app.clone();
        let guard = pending.clone();
        if app
            .run_on_main_thread(move || {
                if let Err(error) = reconcile(&handle) {
                    eprintln!("Panel reconciliation: {error}");
                }
                guard.store(false, Ordering::Release);
            })
            .is_err()
        {
            break;
        }
    });
}

#[cfg(windows)]
fn foreground_monitor_point() -> Option<(i32, i32)> {
    use windows_sys::Win32::{
        Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        },
        UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
    };
    unsafe {
        let w = GetForegroundWindow();
        if w.is_null() {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(w, &mut pid);
        // Utility windows should not cause a different panel to disappear.
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        // Win32 chooses the monitor with greatest intersection, or the nearest
        // monitor if the foreground window is outside the virtual desktop.
        let monitor = MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST);
        if monitor.is_null() {
            return None;
        }
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        let r = info.rcMonitor;
        if r.right <= r.left || r.bottom <= r.top {
            return None;
        }
        Some((r.left, r.top))
    }
}
#[cfg(not(windows))]
fn foreground_monitor_point() -> Option<(i32, i32)> {
    None
}

#[cfg(windows)]
fn hardware_identity(expected: Rect) -> Option<String> {
    use windows_sys::Win32::{
        Foundation::POINT,
        Graphics::Gdi::{
            EnumDisplayDevicesW, GetMonitorInfoW, MonitorFromPoint, DISPLAY_DEVICEW,
            DISPLAY_DEVICE_ACTIVE, MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONULL,
        },
        UI::WindowsAndMessaging::EDD_GET_DEVICE_INTERFACE_NAME,
    };
    const MAX_DEVICES: u32 = 64;
    unsafe {
        let monitor = MonitorFromPoint(
            POINT {
                x: expected.x,
                y: expected.y,
            },
            MONITOR_DEFAULTTONULL,
        );
        if monitor.is_null() {
            return None;
        }
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(
            monitor,
            (&mut info as *mut MONITORINFOEXW).cast::<MONITORINFO>(),
        ) == 0
        {
            return None;
        }
        let bounds = info.monitorInfo.rcMonitor;
        if bounds.left != expected.x
            || bounds.top != expected.y
            || i64::from(bounds.right) - i64::from(bounds.left) != i64::from(expected.width)
            || i64::from(bounds.bottom) - i64::from(bounds.top) != i64::from(expected.height)
        {
            return None;
        }
        // A GDI source can have more than one monitor device (e.g. clone mode).
        // The first enumeration entry alone is not proof of a physical identity.
        let mut active = Vec::new();
        for index in 0..MAX_DEVICES {
            let mut display: DISPLAY_DEVICEW = std::mem::zeroed();
            display.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
            if EnumDisplayDevicesW(
                info.szDevice.as_ptr(),
                index,
                &mut display,
                EDD_GET_DEVICE_INTERFACE_NAME,
            ) == 0
            {
                return unique_active_device_id(active);
            }
            if display.StateFlags & DISPLAY_DEVICE_ACTIVE != 0 {
                let end = display.DeviceID.iter().position(|&c| c == 0)?;
                active.push(String::from_utf16(&display.DeviceID[..end]).ok()?);
            }
        }
        // An incomplete enumeration cannot establish uniqueness.
        None
    }
}
#[cfg(not(windows))]
fn hardware_identity(_: Rect) -> Option<String> {
    None
}

fn in_rect(x: i32, y: i32, r: Rect) -> bool {
    i64::from(x) >= i64::from(r.x)
        && i64::from(y) >= i64::from(r.y)
        && i64::from(x) < i64::from(r.x) + i64::from(r.width)
        && i64::from(y) < i64::from(r.y) + i64::from(r.height)
}
#[cfg(windows)]
fn cursor_point() -> Option<(i32, i32)> {
    use windows_sys::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};
    let mut p = POINT { x: 0, y: 0 };
    if unsafe { GetCursorPos(&mut p) } == 0 {
        None
    } else {
        Some((p.x, p.y))
    }
}
#[cfg(not(windows))]
fn cursor_point() -> Option<(i32, i32)> {
    None
}
fn keyboard_panel_order(
    inventory: &[DisplayInfo],
    label: &str,
    point: Option<(i32, i32)>,
) -> (bool, bool, String) {
    let display = inventory.iter().find(|d| d.id == label);
    let contains = display.is_some_and(|d| {
        point.is_some_and(|(x, y)| {
            in_rect(
                x,
                y,
                Rect {
                    x: d.x,
                    y: d.y,
                    width: d.width,
                    height: d.height,
                },
            )
        })
    });
    (
        !contains,
        !display.is_some_and(|d| d.focused),
        label.to_owned(),
    )
}
pub fn keyboard_focus(app: &AppHandle) {
    let point = cursor_point();
    if app
        .state::<crate::Lifecycle>()
        .quitting
        .load(Ordering::Acquire)
    {
        return;
    }
    let state = app.state::<DisplayState>();
    if state.reconciling.try_lock().is_err() {
        return;
    }
    let inventory = state.list();
    let mut panels: Vec<_> = app
        .webview_windows()
        .into_iter()
        .filter(|(label, w)| {
            label.starts_with("panel-") && state.reachable(label) && w.is_visible().unwrap_or(false)
        })
        .collect();
    panels.sort_by_key(|(label, _)| keyboard_panel_order(&inventory, label, point));
    if let Some((label, panel)) = panels.into_iter().next() {
        // A collapsed strip is reachable by hotkey, but it is not an
        // interactive context surface. Expand it before granting focus.
        state.request_keyboard_reveal(&label);
        let _ = reconcile(app);
        if !state.usable(&label) {
            return;
        }
        app.state::<crate::panel_context::KeyboardContext>()
            .capture(app, &label);
        if panel.set_focusable(true).is_err() || panel.set_focus().is_err() {
            app.state::<crate::panel_context::KeyboardContext>()
                .clear(&label);
            let _ = panel.set_focusable(false);
        }
        let _ = reconcile(app);
    } else {
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            let _ = crate::show_settings_at(handle, None).await;
        });
    }
}

#[cfg(test)]
mod keyboard_reveal_tests {
    use super::*;
    #[test]
    fn reveal_request_is_specific_and_expires() {
        let state = DisplayState::default();
        state.request_keyboard_reveal("panel-a");
        assert!(state.keyboard_revealing("panel-a"));
        assert!(!state.keyboard_revealing("panel-b"));
        state
            .keyboard_reveal
            .lock()
            .unwrap()
            .insert("panel-a".into(), Instant::now() - Duration::from_secs(3));
        assert!(!state.keyboard_revealing("panel-a"));
        assert!(state.keyboard_reveal.lock().unwrap().is_empty());
    }
}

#[cfg(test)]
mod demand_tests {
    use super::*;
    use opensill_core::settings::{Profile, Settings};
    #[test]
    fn only_reachable_panels_keep_workers_active() {
        let prefs = Settings::default();
        let make = |status: PanelStatus| DisplayInfo {
            id: "panel-a".into(),
            name: "Monitor".into(),
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            work_x: 0,
            work_y: 0,
            work_width: 1920,
            work_height: 1040,
            scale: 1.,
            focused: false,
            panel_status: status,
        };
        use PanelStatus::*;
        for status in [
            Pending,
            Creating,
            Disabled,
            HiddenByFocus,
            InvalidWorkArea,
            Error("unavailable".into()),
            InventoryUnavailable,
        ] {
            assert_eq!(
                inventory_demand(&prefs, &[make(status.clone())], false),
                WidgetDemand::default(),
                "{status:?}"
            );
        }
        for status in [Visible, Collapsed, OverlayFallback] {
            let value = inventory_demand(&prefs, &[make(status)], false);
            assert!(value.audio && value.media && value.selection);
        }
        assert_eq!(
            inventory_demand(&prefs, &[make(Disabled)], true),
            WidgetDemand {
                audio: true,
                media: false,
                metrics: true,
                selection: false
            }
        );
    }
    #[test]
    fn no_connected_consumers_means_no_polling() {
        let prefs = Settings::default();
        assert_eq!(widget_demand(&prefs, [], false), WidgetDemand::default());
        assert_eq!(
            widget_demand(&prefs, [], true),
            WidgetDemand {
                audio: true,
                media: false,
                metrics: true,
                selection: false
            }
        );
        assert_eq!(
            widget_demand(&prefs, ["panel-a"], false),
            WidgetDemand {
                audio: true,
                media: true,
                metrics: false,
                selection: true
            }
        );
    }
    #[test]
    fn selection_requires_a_connected_enabled_selection_consumer() {
        let mut prefs = Settings::default();
        prefs.default_profile.prefer_selection = false;
        assert!(!widget_demand(&prefs, ["panel-a"], false).selection);
        prefs.default_profile.prefer_selection = true;
        prefs.default_profile.show_context = false;
        assert!(!widget_demand(&prefs, ["panel-a"], true).selection);
        prefs.mode = Mode::Hybrid;
        prefs.profiles.insert("panel-b".into(), Profile::default());
        assert!(!widget_demand(&prefs, ["panel-a"], false).selection);
        assert!(widget_demand(&prefs, ["panel-a", "panel-b"], false).selection);
        prefs.profiles.get_mut("panel-b").unwrap().enabled = false;
        assert!(!widget_demand(&prefs, ["panel-a", "panel-b"], false).selection);
    }
    #[test]
    fn independent_profiles_only_request_enabled_connected_widgets() {
        let mut prefs = Settings::default();
        prefs.mode = Mode::Independent;
        prefs.default_profile.show_call = false;
        prefs.default_profile.show_media = false;
        prefs.default_profile.show_context = false;
        prefs.profiles.insert(
            "panel-a".into(),
            Profile {
                show_call: true,
                show_media: false,
                show_metrics: true,
                prefer_selection: false,
                ..Default::default()
            },
        );
        prefs.profiles.insert(
            "panel-b".into(),
            Profile {
                enabled: false,
                ..Default::default()
            },
        );
        prefs.profiles.insert(
            "panel-c".into(),
            Profile {
                show_call: false,
                show_media: true,
                ..Default::default()
            },
        );
        assert_eq!(
            widget_demand(&prefs, ["panel-b"], false),
            WidgetDemand::default()
        );
        assert_eq!(
            widget_demand(&prefs, ["panel-a", "panel-b"], false),
            WidgetDemand {
                audio: true,
                media: false,
                metrics: true,
                selection: false
            }
        );
        assert_eq!(
            widget_demand(&prefs, ["panel-a", "panel-c"], false),
            WidgetDemand {
                audio: true,
                media: true,
                metrics: true,
                selection: true
            }
        );
        prefs.mode = Mode::Mirrored;
        assert_eq!(
            widget_demand(&prefs, ["panel-a", "panel-c"], false),
            WidgetDemand::default()
        );
    }
}

#[cfg(test)]
mod keyboard_order_tests {
    use super::*;
    #[test]
    fn cursor_monitor_wins_then_focused_monitor_then_stable_label() {
        let a = DisplayInfo {
            id: "panel-a".into(),
            name: "A".into(),
            x: -1920,
            y: 0,
            width: 1920,
            height: 1080,
            work_x: -1920,
            work_y: 0,
            work_width: 1920,
            work_height: 1040,
            scale: 1.,
            focused: false,
            panel_status: PanelStatus::Visible,
        };
        let mut b = a.clone();
        b.id = "panel-b".into();
        b.x = 0;
        b.focused = true;
        let inventory = [a, b];
        let key = |id, point| keyboard_panel_order(&inventory, id, point);
        assert!(key("panel-a", Some((-1, 20))) < key("panel-b", Some((-1, 20))));
        assert!(key("panel-b", Some((0, 20))) < key("panel-a", Some((0, 20))));
        assert!(key("panel-b", None) < key("panel-a", None));
        assert!(key("panel-b", Some((4000, 20))) < key("panel-a", Some((4000, 20))));
    }
}
