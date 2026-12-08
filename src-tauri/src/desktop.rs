use serde::Serialize;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
#[derive(Clone, Default, Serialize)]
pub struct Metrics {
    pub cpu: f32,
    pub memory_used: u64,
    pub memory_total: u64,
}
#[derive(Clone, Default)]
pub struct Desktop(Arc<Mutex<Option<Metrics>>>);
fn sample(cpu: f32, memory_used: u64, memory_total: u64) -> Option<Metrics> {
    if !cpu.is_finite()
        || !(0.0..=100.0).contains(&cpu)
        || memory_total == 0
        || memory_used > memory_total
    {
        return None;
    }
    Some(Metrics {
        cpu,
        memory_used,
        memory_total,
    })
}
impl Desktop {
    pub fn start(&self, app: tauri::AppHandle) {
        let state = self.clone();
        std::thread::spawn(move || {
            let mut system = sysinfo::System::new();
            let mut active = false;
            while crate::ensure_running(&app).is_ok() {
                if !crate::displays::demand(&app).metrics {
                    if active {
                        *state.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
                        active = false;
                    }
                    std::thread::sleep(Duration::from_secs(1));
                    continue;
                }
                // CPU usage is a delta. Establish a new baseline after
                // idle time rather than reporting a long-period average.
                system.refresh_cpu_usage();
                if active {
                    system.refresh_memory();
                    let next = sample(
                        system.global_cpu_usage(),
                        system.used_memory(),
                        system.total_memory(),
                    );
                    *state.0.lock().unwrap_or_else(|e| e.into_inner()) = next;
                }
                active = true;
                std::thread::sleep(Duration::from_secs(2));
            }
        });
    }
    pub fn metrics(&self) -> Option<Metrics> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}
fn launch(
    id: &str,
    position: Option<(i32, i32)>,
    current: impl Fn() -> Result<(), String>,
) -> Result<(), String> {
    current()?;
    let root = std::env::var_os("SystemRoot").ok_or("SystemRoot unavailable")?;
    let name = match id {
        "explorer" => "explorer.exe",
        "notepad" => "System32/notepad.exe",
        "calculator" => "System32/calc.exe",
        "task_manager" => "System32/Taskmgr.exe",
        _ => return Err("Unknown application".into()),
    };
    crate::launch::spawn(
        &std::path::PathBuf::from(root).join(name),
        None,
        &[],
        false,
        position,
        current,
    )
}

use opensill_core::settings::QuickApp;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;
#[derive(Clone, Serialize)]
pub struct LaunchLabel {
    pub id: String,
    pub name: String,
    pub review_token: String,
}
#[derive(Serialize)]
pub struct QuickAppView {
    #[serde(flatten)]
    pub item: QuickApp,
    pub review_token: String,
}
#[derive(Serialize)]
pub struct QuickAppsView {
    pub items: Vec<QuickAppView>,
    pub token: String,
}
// Tokens cover the actual label and executable, not just an editable ID.
fn review_token<T: Serialize + ?Sized>(value: &T) -> String {
    use sha2::{Digest, Sha256};
    format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(value).expect("serializable quick app data"))
    )
}
fn check_list(items: &[QuickApp], expected: &str) -> Result<(), String> {
    if review_token(items) != expected {
        return Err("Pinned list changed; reload and review".into());
    }
    Ok(())
}
fn check_pin(item: &QuickApp, expected: Option<&str>) -> Result<(), String> {
    if expected != Some(review_token(item).as_str()) {
        return Err("Pinned app changed; refresh and review".into());
    }
    Ok(())
}
pub fn labels(settings: &opensill_core::settings::Settings) -> Vec<LaunchLabel> {
    settings
        .quick_apps
        .iter()
        .map(|a| LaunchLabel {
            id: a.id.clone(),
            name: a.name.clone(),
            review_token: review_token(a),
        })
        .collect()
}
fn local_exe(path: &std::path::Path) -> bool {
    crate::local_path::executable_directory(path).is_ok()
}
#[tauri::command]
pub fn quick_apps(app: AppHandle, window: tauri::WebviewWindow) -> Result<QuickAppsView, String> {
    crate::require_utility_label(window.label(), "utility-desktop")?;
    crate::require_current_window(&app, &window)?;
    let prefs = app.state::<crate::settings::Preferences>().shared().0;
    Ok(QuickAppsView {
        token: review_token(&prefs.quick_apps),
        items: prefs
            .quick_apps
            .iter()
            .map(|item| QuickAppView {
                item: item.clone(),
                review_token: review_token(item),
            })
            .collect(),
    })
}
#[tauri::command]
pub async fn choose_quick_app(
    app: AppHandle,
    window: tauri::WebviewWindow,
) -> Result<Option<String>, String> {
    crate::require_utility(&app, &window, "utility-desktop")?;
    tauri::async_runtime::spawn_blocking(move || {
        crate::require_utility(&app, &window, "utility-desktop")?;
        let Some(p) = app
            .dialog()
            .file()
            .add_filter("Windows executable", &["exe"])
            .blocking_pick_file()
        else {
            return Ok(None);
        };
        let path = p.into_path().map_err(|e| e.to_string())?;
        if !local_exe(&path) {
            return Err("Choose a local executable".into());
        }
        crate::require_utility(&app, &window, "utility-desktop")?;
        Ok(Some(
            path.to_str()
                .ok_or("Unsupported executable path encoding")?
                .to_owned(),
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}
// Normalize ordinary Windows path spellings, not filesystem identities.
// A legacy pin keeps its original ID; aliases/junctions are not deduplicated.
fn pin_path_key(path: &str) -> String {
    path.replace('/', "\\").to_ascii_lowercase()
}
fn same_pin_path(a: &QuickApp, b: &QuickApp) -> bool {
    a.id == b.id || pin_path_key(&a.executable) == pin_path_key(&b.executable)
}
fn insert_pin(items: &mut Vec<QuickApp>, item: QuickApp) -> Result<(), String> {
    if items.iter().any(|a| same_pin_path(a, &item)) {
        return Err("Executable is already pinned; use Edit on that entry".into());
    }
    if items.len() >= 30 {
        return Err("Pinned app limit reached; remove an entry first".into());
    }
    items.push(item);
    Ok(())
}
fn make_pin(name: String, executable: String) -> Result<QuickApp, String> {
    use sha2::{Digest, Sha256};
    if !opensill_core::reviewable_confirmation(&name)
        || !opensill_core::reviewable_confirmation(&executable)
    {
        return Err("Pinned app label or path contains hidden characters".into());
    }
    let digest = Sha256::digest(pin_path_key(&executable).as_bytes());
    let item = QuickApp {
        id: format!("app-{digest:x}"),
        name: name.trim().to_owned(),
        executable,
    };
    item.validate()?;
    Ok(item)
}
fn update_pin(items: &mut [QuickApp], id: &str, mut item: QuickApp) -> Result<(), String> {
    let index = items
        .iter()
        .position(|a| a.id == id)
        .ok_or("Pinned app no longer exists")?;
    if items
        .iter()
        .enumerate()
        .any(|(i, a)| i != index && same_pin_path(a, &item))
    {
        return Err("Executable is already pinned; edit that entry instead".into());
    }
    if pin_path_key(&items[index].executable) == pin_path_key(&item.executable) {
        item.id = items[index].id.clone();
    }
    items[index] = item;
    Ok(())
}
#[tauri::command]
pub async fn edit_quick_app(
    app: AppHandle,
    window: tauri::WebviewWindow,
    id: String,
    name: String,
    executable: String,
    expected_list: String,
) -> Result<(), String> {
    crate::require_utility(&app, &window, "utility-desktop")?;
    tauri::async_runtime::spawn_blocking(move || {
        if !local_exe(std::path::Path::new(&executable)) {
            return Err("Executable not found or unsupported".into());
        }
        let item = make_pin(name, executable)?;
        crate::require_utility(&app, &window, "utility-desktop")?;
        app.state::<crate::settings::Preferences>()
            .try_update_checked(
                |s| {
                    check_list(&s.quick_apps, &expected_list)?;
                    update_pin(&mut s.quick_apps, &id, item)
                },
                || crate::require_utility(&app, &window, "utility-desktop"),
            )
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn add_quick_app(
    app: AppHandle,
    window: tauri::WebviewWindow,
    name: String,
    executable: String,
    expected_list: String,
) -> Result<(), String> {
    crate::require_utility(&app, &window, "utility-desktop")?;
    tauri::async_runtime::spawn_blocking(move || {
        if !local_exe(std::path::Path::new(&executable)) {
            return Err("Executable not found or unsupported".into());
        }
        let item = make_pin(name, executable)?;
        crate::require_utility(&app, &window, "utility-desktop")?;
        app.state::<crate::settings::Preferences>()
            .try_update_checked(
                |s| {
                    check_list(&s.quick_apps, &expected_list)?;
                    insert_pin(&mut s.quick_apps, item)
                },
                || crate::require_utility(&app, &window, "utility-desktop"),
            )
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn remove_quick_app(
    app: AppHandle,
    window: tauri::WebviewWindow,
    id: String,
    expected_list: String,
) -> Result<(), String> {
    crate::require_utility(&app, &window, "utility-desktop")?;
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<crate::settings::Preferences>()
            .try_update_checked(
                |s| {
                    check_list(&s.quick_apps, &expected_list)?;
                    let i = s
                        .quick_apps
                        .iter()
                        .position(|a| a.id == id)
                        .ok_or("Pinned app no longer exists")?;
                    s.quick_apps.remove(i);
                    Ok(())
                },
                || crate::require_utility(&app, &window, "utility-desktop"),
            )
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn move_quick_app(
    app: AppHandle,
    window: tauri::WebviewWindow,
    id: String,
    direction: i8,
    expected_list: String,
) -> Result<(), String> {
    crate::require_utility(&app, &window, "utility-desktop")?;
    if !matches!(direction, -1 | 1) {
        return Err("Invalid move direction".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<crate::settings::Preferences>()
            .try_update_checked(
                |s| {
                    check_list(&s.quick_apps, &expected_list)?;
                    move_pin(&mut s.quick_apps, &id, direction)
                },
                || crate::require_utility(&app, &window, "utility-desktop"),
            )
    })
    .await
    .map_err(|e| e.to_string())?
}
fn move_pin(items: &mut [QuickApp], id: &str, direction: i8) -> Result<(), String> {
    if !matches!(direction, -1 | 1) {
        return Err("Invalid move direction".into());
    }
    let i = items
        .iter()
        .position(|a| a.id == id)
        .ok_or("Pinned app no longer exists")?;
    let j = i
        .checked_add_signed(isize::from(direction))
        .filter(|&j| j < items.len())
        .ok_or("Pinned app is already at the list boundary")?;
    items.swap(i, j);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pin_limit_does_not_mutate_existing_order() {
        let mut items: Vec<_> = (0..30)
            .map(|i| QuickApp {
                id: format!("app-{i}"),
                name: format!("App {i}"),
                executable: format!("C:/app-{i}.exe"),
            })
            .collect();
        let before = items.clone();
        let extra = QuickApp {
            id: "app-extra".into(),
            name: "Extra".into(),
            executable: "C:/extra.exe".into(),
        };
        assert!(insert_pin(&mut items, extra.clone()).is_err());
        assert_eq!(items, before);
        items.pop();
        insert_pin(&mut items, extra.clone()).unwrap();
        assert_eq!(items.last(), Some(&extra));
    }
    #[test]
    fn metrics_are_unavailable_until_valid_sample() {
        let state = Desktop::default();
        assert!(state.metrics().is_none());
        for (cpu, used, total) in [(0.0, 0, 0), (f32::NAN, 0, 1), (101.0, 1, 1), (1.0, 2, 1)] {
            assert!(sample(cpu, used, total).is_none());
        }
        assert!(sample(0.0, 0, 1024).is_some());
        *state.0.lock().unwrap() = sample(35.0, 512, 1024);
        assert_eq!(state.metrics().unwrap().cpu, 35.0);
    }
    #[test]
    fn reviewed_pin_and_list_reject_replacement_and_reorder() {
        let a = QuickApp {
            id: "app-a".into(),
            name: "Editor".into(),
            executable: "C:/a.exe".into(),
        };
        let b = QuickApp {
            id: "app-b".into(),
            name: "Other".into(),
            executable: "C:/b.exe".into(),
        };
        let token = review_token(&a);
        let list = vec![a.clone(), b.clone()];
        let revision = review_token(&list);
        assert!(check_pin(&a, Some(&token)).is_ok());
        assert!(check_pin(&a, None).is_err());
        let mut changed = a.clone();
        changed.executable = b.executable.clone();
        assert!(check_pin(&changed, Some(&token)).is_err());
        changed = a.clone();
        changed.name = "Renamed".into();
        assert!(check_pin(&changed, Some(&token)).is_err());
        assert!(check_list(&list, &revision).is_ok());
        assert!(check_list(&[b.clone(), a.clone()], &revision).is_err());
        assert!(check_list(&[a], &revision).is_err());
        assert!(check_list(&[], &revision).is_err());
    }
    #[test]
    fn editing_pin_preserves_position_and_rejects_duplicate_destination() {
        let a = make_pin("First".into(), "C:/first.exe".into()).unwrap();
        let b = make_pin("Second".into(), "C:/second.exe".into()).unwrap();
        let mut items = [a.clone(), b.clone()];
        let revision = review_token(&items);
        let old_pin = review_token(&a);
        let renamed = make_pin("  Renamed  ".into(), a.executable.clone()).unwrap();
        update_pin(&mut items, &a.id, renamed).unwrap();
        assert_eq!(items[0].name, "Renamed");
        assert_eq!(items[0].id, a.id);
        assert!(check_pin(&items[0], Some(&old_pin)).is_err());
        assert!(check_list(&items, &revision).is_err());
        assert!(update_pin(&mut items, &a.id, b.clone()).is_err());
        assert_eq!(items[0].name, "Renamed");
        let replacement = make_pin("Replacement".into(), "C:/third.exe".into()).unwrap();
        update_pin(&mut items, &a.id, replacement.clone()).unwrap();
        assert_eq!(items[0].id, replacement.id);
        assert_eq!(items[1].id, b.id);
        assert!(update_pin(&mut items, &a.id, a.clone()).is_err());
    }
    #[test]
    fn equivalent_windows_path_spelling_does_not_replace_existing_pin() {
        let mut old = make_pin("Original".into(), "C:/Tools/editor.exe".into()).unwrap();
        old.id = "app-legacy".into();
        let same = make_pin("New".into(), r"c:\TOOLS\EDITOR.EXE".into()).unwrap();
        let mut items = vec![old.clone()];
        assert!(insert_pin(&mut items, same.clone()).is_err());
        assert_eq!(items, vec![old.clone()]);
        update_pin(&mut items, &old.id, same).unwrap();
        assert_eq!(items[0].id, old.id);
        assert_eq!(items[0].name, "New");
        assert!(make_pin("bad\u{202e}".into(), "C:/tool.exe".into()).is_err());
        assert!(make_pin("Name".into(), "C:/bad\u{202e}.exe".into()).is_err());
    }
    #[test]
    fn move_pin_rejects_stale_or_invalid_moves() {
        let make = |id: &str| QuickApp {
            id: id.into(),
            name: id.into(),
            executable: "C:/app.exe".into(),
        };
        let mut items = [make("a"), make("b")];
        assert!(move_pin(&mut items, "a", -1).is_err());
        assert!(move_pin(&mut items, "b", 1).is_err());
        assert!(move_pin(&mut items, "missing", 1).is_err());
        assert!(move_pin(&mut items, "a", 0).is_err());
        assert_eq!(items[0].id, "a");
        move_pin(&mut items, "a", 1).unwrap();
        assert_eq!(items[0].id, "b");
        move_pin(&mut items, "a", -1).unwrap();
        assert_eq!(items[0].id, "a");
    }
}
pub fn launch_configured(
    app: &AppHandle,
    id: &str,
    expected_pin: Option<&str>,
    position: Option<(i32, i32)>,
    current: impl Fn() -> Result<(), String>,
) -> Result<(), String> {
    current()?;
    if id == "terminal" {
        let prefs = app.state::<crate::settings::Preferences>().shared().0;
        // The desktop terminal has no selected path. Honor the configured
        // working directory or explicitly use home, not OpenSill's cwd.
        let cwd = if prefs.terminal_directory.is_empty() {
            app.path().home_dir().map_err(|e| e.to_string())?
        } else {
            std::path::PathBuf::from(&prefs.terminal_directory)
        };
        if !crate::local_path::existing(&cwd) || !cwd.is_dir() {
            return Err("Terminal directory is unavailable; update Settings".into());
        }
        let reviewed = crate::local_path::checked_directory(&cwd)?;
        return crate::launch::powershell(Some(&cwd), &["-NoLogo", "-NoProfile"], position, || {
            current()?;
            if app
                .state::<crate::settings::Preferences>()
                .shared()
                .0
                .terminal_directory
                != prefs.terminal_directory
                || crate::local_path::checked_directory(&cwd)? != reviewed
            {
                return Err("Terminal directory changed; retry".into());
            }
            Ok(())
        });
    }
    if !id.starts_with("app-") {
        return launch(id, position, current);
    }
    let prefs = app.state::<crate::settings::Preferences>().shared().0;
    let item = prefs
        .quick_apps
        .iter()
        .find(|a| a.id == id)
        .ok_or("Pinned app no longer exists")?;
    check_pin(item, expected_pin)?;
    item.validate()?;
    let path = std::path::Path::new(&item.executable);
    let cwd = crate::local_path::executable_directory(path)?;
    crate::launch::spawn(path, Some(&cwd), &[], false, position, || {
        current()?;
        let live = app.state::<crate::settings::Preferences>().shared().0;
        let item = live
            .quick_apps
            .iter()
            .find(|a| a.id == id)
            .ok_or("Pinned app no longer exists")?;
        check_pin(item, expected_pin)
    })
}
