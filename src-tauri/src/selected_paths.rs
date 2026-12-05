//! Selected Explorer and clipboard paths, reviewed native views and actions.
use crate::explorer_worker::ExplorerContext;
use crate::files;
use crate::local_path::{checked_document, document_supported};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{AppHandle, Manager};

pub(crate) fn explorer_folder(hwnd: isize, pid: u32) -> Result<Option<PathBuf>, String> {
    Ok(crate::explorer_worker::query(hwnd, pid, false)?.folder)
}

#[derive(Default)]
struct PathSlot {
    source: ExplorerContext,
    revision: u64,
    view: Option<PathContext>,
}

impl PathSlot {
    fn replace(&mut self, source: ExplorerContext) {
        self.source = source;
        self.invalidate_view();
    }

    fn invalidate_view(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.view = None;
    }

    fn matches(&self, token: &str) -> bool {
        self.revision.to_string() == token
    }
}

#[derive(Default)]
pub struct SelectedPaths {
    slot: Mutex<PathSlot>,
    busy: crate::utility::Busy,
}

impl SelectedPaths {
    pub fn clear(&self) {
        self.slot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replace(ExplorerContext::default());
    }

    fn revision(&self) -> Result<u64, String> {
        Ok(self.slot.lock().map_err(|_| "Paths unavailable")?.revision)
    }

    fn replace_at(&self, value: ExplorerContext, expected: u64) -> Result<(), String> {
        let mut slot = self.slot.lock().map_err(|_| "Paths unavailable")?;
        if slot.revision != expected {
            return Err("Paths window closed or selection changed; reopen and choose again".into());
        }
        slot.replace(value);
        Ok(())
    }

    fn begin_view(&self) -> Result<(Vec<PathBuf>, Option<PathBuf>, usize, u64), String> {
        let mut slot = self.slot.lock().map_err(|_| "Paths unavailable")?;
        slot.invalidate_view();
        Ok((
            slot.source.paths.clone(),
            slot.source.folder.clone(),
            slot.source.total,
            slot.revision,
        ))
    }

    fn publish_view(&self, view: PathContext) -> Result<PathContext, String> {
        let mut slot = self.slot.lock().map_err(|_| "Paths unavailable")?;
        if !slot.matches(&view.token) || slot.view.is_some() {
            return Err("File selection changed; reload paths before acting".into());
        }
        slot.view = Some(view.clone());
        Ok(view)
    }

    fn view(&self, expected: &str) -> Result<PathContext, String> {
        let slot = self.slot.lock().map_err(|_| "Paths unavailable")?;
        if !slot.matches(expected) {
            return Err("File selection changed; reload paths before acting".into());
        }
        slot.view
            .clone()
            .ok_or("File selection changed; reload paths before acting".into())
    }

    fn check(&self, expected: &str) -> Result<(), String> {
        let slot = self.slot.lock().map_err(|_| "Paths unavailable")?;
        if !slot.matches(expected) || slot.view.is_none() {
            return Err("File selection changed; reload paths before acting".into());
        }
        Ok(())
    }
}
#[derive(Clone, Serialize)]
pub struct PathItem {
    pub path: String,
    pub name: String,
    pub directory: bool,
    pub image: bool,
    pub document: bool,
}
#[derive(Clone, Serialize)]
pub struct PathContext {
    items: Vec<PathItem>,
    folder: Option<String>,
    omitted: usize,
    token: String,
}
// Use a single resolved target per displayed item. Re-check the actual
// target again before an action opens it; view metadata is not authority.
fn path_item(path: &Path, actual: &Path, file: bool, directory: bool) -> Option<PathItem> {
    if !file && !directory {
        return None;
    }
    Some(PathItem {
        path: path.to_str()?.to_owned(),
        name: path.file_name().unwrap_or_default().to_str()?.to_owned(),
        directory,
        image: file
            && path.extension().is_some_and(|ext| {
                opensill_core::builtins::IMAGE_EXTENSIONS
                    .iter()
                    .any(|allowed| ext.eq_ignore_ascii_case(allowed))
            }),
        document: file && document_supported(path) && document_supported(actual),
    })
}

#[tauri::command]
pub async fn selected_paths(
    app: AppHandle,
    window: tauri::WebviewWindow,
) -> Result<PathContext, String> {
    crate::require_utility_label(window.label(), "utility-paths")?;
    crate::require_current_window(&app, &window)?;
    let (paths, folder, total, revision) = app.state::<SelectedPaths>().begin_view()?;
    tauri::async_runtime::spawn_blocking(move || {
        crate::require_current_window(&app, &window)?;
        let items: Vec<_> = paths
            .iter()
            .filter_map(|path| {
                let actual = crate::local_path::canonical_local(path).ok()?;
                let metadata = std::fs::metadata(&actual).ok()?;
                path_item(path, &actual, metadata.is_file(), metadata.is_dir())
            })
            .collect();
        let omitted = total.saturating_sub(items.len());
        let folder = folder
            .filter(|p| crate::local_path::checked_directory(p).is_ok())
            .and_then(|p| p.to_str().map(str::to_owned));
        let token = revision.to_string();
        crate::require_current_window(&app, &window)?;
        app.state::<SelectedPaths>().publish_view(PathContext {
            items,
            folder,
            omitted,
            token,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
impl PathContext {
    fn item(&self, index: Option<usize>) -> Result<&PathItem, String> {
        index
            .and_then(|i| self.items.get(i))
            .ok_or("Selected file unavailable".into())
    }
    fn folder(&self) -> Result<&str, String> {
        self.folder
            .as_deref()
            .ok_or("No local folder selected".into())
    }
    fn subset(&self, indices: &[usize]) -> Result<Vec<&PathItem>, String> {
        if indices.is_empty() || indices.len() > 100 {
            return Err("Choose 1–100 displayed paths".into());
        }
        let mut seen = std::collections::HashSet::new();
        indices
            .iter()
            .map(|&i| {
                if !seen.insert(i) {
                    return Err("Duplicate path index".into());
                }
                self.item(Some(i))
            })
            .collect()
    }
    fn subset_images(&self, indices: &[usize]) -> Result<Vec<PathBuf>, String> {
        if indices.len() > 20 {
            return Err("Choose 1–20 images".into());
        }
        self.subset(indices)?
            .into_iter()
            .map(|item| {
                if !item.image {
                    return Err("Selected item is not an image".into());
                }
                Ok(PathBuf::from(&item.path))
            })
            .collect()
    }
    fn image_paths(&self, index: Option<usize>) -> Result<Vec<PathBuf>, String> {
        let paths: Vec<_> = match index {
            Some(_) => {
                let item = self.item(index)?;
                if !item.image {
                    return Err("Selected item is not an image".into());
                }
                vec![PathBuf::from(&item.path)]
            }
            None => self
                .items
                .iter()
                .filter(|item| item.image)
                .map(|item| PathBuf::from(&item.path))
                .collect(),
        };
        if !(1..=20).contains(&paths.len()) {
            return Err("Choose 1–20 images".into());
        }
        Ok(paths)
    }
}
/// Dispatch from the native view that was actually displayed. No path strings
/// cross back from the webview, and a reload invalidates all previous rows.
#[tauri::command]
pub async fn selected_path_action(
    app: AppHandle,
    window: tauri::WebviewWindow,
    expected_token: String,
    action: String,
    index: Option<usize>,
) -> Result<String, String> {
    crate::require_utility(&app, &window, "utility-paths")?;
    let monitor = crate::utility::anchor(&app, Some(&window));
    let state = app.state::<SelectedPaths>();
    let lease = state.busy.acquire()?;
    let view = state.view(&expected_token)?;
    tauri::async_runtime::spawn_blocking(move||{
        let _lease=lease;
        let state=app.state::<SelectedPaths>();
        let current=||{crate::require_utility(&app,&window,"utility-paths")?;state.check(&expected_token)};
        current()?;
        match action.as_str(){
            "copy"|"copy_all"|"copy_folder"=>{
                let text=match action.as_str(){
                    "copy"=>view.item(index)?.path.clone(),
                    "copy_folder"=>view.folder()?.to_owned(),
                    _=>{if view.items.is_empty(){return Err("No local paths to copy".into());}view.items.iter().map(|item|item.path.as_str()).collect::<Vec<_>>().join("\n")},
                };
                current()?;crate::clipboard_write::text_checked(text,||current().is_err())?;Ok("Paths copied".into())
            }
            "images"=>{
                let paths=view.image_paths(index)?;
                if files::open_reviewed_images(&app, monitor, paths, &current)? {
                    Ok("Image tools opened".into())
                } else {
                    Ok("Cancelled".into())
                }
            }
            "open_folder"|"terminal"|"reveal"|"open_document"=>{
                let path=if index.is_none()&&matches!(action.as_str(),"open_folder"|"terminal"){view.folder()?}else{view.item(index)?.path.as_str()};
                let position=crate::launch::position(&app,monitor);
                current()?;
                let shell_app=app.clone();let shell_window=window.clone();let shell_token=expected_token.clone();
                let shell_current=move||{crate::require_utility(&shell_app,&shell_window,"utility-paths")?;shell_app.state::<SelectedPaths>().check(&shell_token)};
                match action.as_str(){
                    "terminal"=>crate::terminal_here_local(path,position,&current)?,
                    "reveal"=>crate::reveal_local(path,position,shell_current)?,
                    "open_folder"=>{
                        let path=crate::existing_local_path(path)?;
                        if !path.is_dir(){return Err("Selected folder no longer available".into());}
                        crate::shell_open::folder(path,position,shell_current)?;
                    }
                    "open_document"=>{
                        if !view.item(index)?.document{return Err("Unsupported document type".into());}
                        let path=crate::existing_local_path(path)?;
                        let reviewed=checked_document(&path)?;
                        if !crate::confirm_native(&app,"OpenSill — open document",&format!("Open this file in its default application?\n{}\nResolved target: {}",path.display(),reviewed.display()))?{return Ok("Cancelled".into());}
                        current()?;crate::shell_open::document(path,reviewed,position,shell_current)?;
                    }
                    _=>unreachable!(),
                }
                Ok("Opened".into())
            }
            _=>Err("Unknown selected file action".into()),
        }
    }).await.map_err(|e|e.to_string())?
}
/// An explicit subset is represented by indices into the same native view,
/// not by WebView-supplied filesystem paths.
#[tauri::command]
pub async fn selected_subset_action(
    app: AppHandle,
    window: tauri::WebviewWindow,
    expected_token: String,
    indices: Vec<usize>,
    action: String,
) -> Result<String, String> {
    crate::require_utility(&app, &window, "utility-paths")?;
    let monitor = crate::utility::anchor(&app, Some(&window));
    let state = app.state::<SelectedPaths>();
    let lease = state.busy.acquire()?;
    let view = state.view(&expected_token)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        let state = app.state::<SelectedPaths>();
        let current = || {
            crate::require_utility(&app, &window, "utility-paths")?;
            state.check(&expected_token)
        };
        current()?;
        match action.as_str() {
            "copy" => {
                let text = view
                    .subset(&indices)?
                    .iter()
                    .map(|item| item.path.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                current()?;
                crate::clipboard_write::text_checked(text, || current().is_err())?;
                Ok("Checked paths copied".into())
            }
            "images" => {
                let paths = view.subset_images(&indices)?;
                if files::open_reviewed_images(&app, monitor, paths, &current)? {
                    Ok("Image tools opened".into())
                } else {
                    Ok("Cancelled".into())
                }
            }
            _ => Err("Unknown checked file action".into()),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}
fn show_paths(app: &AppHandle, monitor: Option<tauri::window::Monitor>) -> Result<(), String> {
    crate::utility::show(
        app,
        monitor,
        "utility-paths",
        "paths.html",
        "OpenSill — Selected files",
        640.,
        510.,
        true,
    )
}
pub(crate) async fn explorer_paths(
    app: AppHandle,
    window: tauri::WebviewWindow,
    target_token: String,
    review: crate::actions::ReviewGuard,
) -> Result<(), String> {
    let lease = app.state::<SelectedPaths>().busy.acquire()?;
    let revision = app.state::<SelectedPaths>().revision()?;
    let monitor = crate::utility::anchor(&app, Some(&window));
    let (hwnd, pid) = crate::panel_context::checked_target(&app, &window, Some(&target_token))?;
    if !crate::foreground::window_executable(hwnd).eq_ignore_ascii_case("explorer.exe") {
        return Err("Focus File Explorer and select files or folders".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        review.check(&app, &window)?;
        if crate::foreground::window_pid(hwnd) != Some(pid)
            || crate::panel_context::action_target(&app, &window) != Some(hwnd)
        {
            return Err("Explorer lost focus; retry".into());
        }
        let context = crate::explorer_worker::query(hwnd, pid, true)?;
        review.check(&app, &window)?;
        if crate::foreground::window_pid(hwnd) != Some(pid)
            || crate::panel_context::action_target(&app, &window) != Some(hwnd)
        {
            return Err("Explorer lost focus; retry".into());
        }
        if context.paths.is_empty() && context.folder.is_none() {
            return Err("No local Explorer folder or selection".into());
        }
        app.state::<SelectedPaths>().replace_at(context, revision)?;
        if let Err(e) = show_paths(&app, monitor) {
            app.state::<SelectedPaths>().clear();
            return Err(e);
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}
pub(crate) async fn clipboard_paths(
    app: AppHandle,
    window: tauri::WebviewWindow,
    expected: crate::clipboard::Snapshot,
    review: crate::actions::ReviewGuard,
) -> Result<(), String> {
    let lease = app.state::<SelectedPaths>().busy.acquire()?;
    let revision = app.state::<SelectedPaths>().revision()?;
    let monitor = crate::utility::anchor(&app, Some(&window));
    let clipboard = app.state::<crate::clipboard::ClipboardState>();
    let policy = app
        .state::<crate::settings::Preferences>()
        .shared()
        .0
        .capture_policy();
    clipboard.checked_current(&expected, policy)?;
    let paths = expected.files.clone();
    if paths.is_empty() {
        return Err("No current clipboard files".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        review.check(&app, &window)?;
        let total = paths.len();
        let paths: Vec<_> = paths
            .into_iter()
            .take(100)
            .map(PathBuf::from)
            .filter(|p| {
                crate::local_path::canonical_local(p)
                    .is_ok_and(|actual| actual.is_file() || actual.is_dir())
            })
            .collect();
        if paths.is_empty() {
            return Err("No existing local clipboard items".into());
        }
        review.check(&app, &window)?;
        app.state::<crate::clipboard::ClipboardState>()
            .checked_current(&expected, policy)?;
        app.state::<SelectedPaths>().replace_at(
            ExplorerContext {
                folder: None,
                paths,
                total,
            },
            revision,
        )?;
        if let Err(e) = show_paths(&app, monitor) {
            app.state::<SelectedPaths>().clear();
            return Err(e);
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod revision_tests {
    use super::*;
    #[test]
    fn path_view_uses_resolved_file_type_without_opening_it() {
        let path = Path::new("report.txt");
        let actual = Path::new("payload.exe");
        let view = path_item(path, actual, true, false).unwrap();
        assert_eq!(view.path, "report.txt");
        assert!(!view.document);
        assert!(
            path_item(path, Path::new("actual.pdf"), true, false)
                .unwrap()
                .document
        );
        let image = path_item(Path::new("photo.PNG"), Path::new("photo.png"), true, false).unwrap();
        assert!(image.image && !image.directory);
        let folder = path_item(
            Path::new("folder.png"),
            Path::new("folder.png"),
            false,
            true,
        )
        .unwrap();
        assert!(folder.directory && !folder.image && !folder.document);
        assert!(path_item(path, actual, false, false).is_none());
    }

    #[test]
    fn subset_preserves_explicit_order_and_rejects_duplicate_out_of_range_or_mixed_images() {
        let view = PathContext {
            items: vec![
                PathItem {
                    path: "a.png".into(),
                    name: "a".into(),
                    directory: false,
                    image: true,
                    document: true,
                },
                PathItem {
                    path: "folder".into(),
                    name: "folder".into(),
                    directory: true,
                    image: false,
                    document: false,
                },
                PathItem {
                    path: "b.png".into(),
                    name: "b".into(),
                    directory: false,
                    image: true,
                    document: true,
                },
            ],
            folder: None,
            omitted: 0,
            token: "1".into(),
        };
        assert_eq!(
            view.subset_images(&[2, 0]).unwrap(),
            vec![PathBuf::from("b.png"), PathBuf::from("a.png")]
        );
        assert_eq!(view.subset(&[1, 0]).unwrap()[0].path, "folder");
        for bad in [&[][..], &[0, 0][..], &[3][..], &[usize::MAX][..]] {
            assert!(view.subset(bad).is_err());
        }
        assert!(view.subset_images(&[1, 0]).is_err());
        assert!(view.subset_images(&[0; 21]).is_err());
    }
    #[test]
    fn reload_revokes_old_displayed_paths_and_rejects_late_view() {
        let state = SelectedPaths::default();
        let initial = state.revision().unwrap();
        state
            .replace_at(
                ExplorerContext {
                    paths: vec!["photo.png".into()],
                    total: 1,
                    ..Default::default()
                },
                initial,
            )
            .unwrap();
        let (_, _, _, first) = state.begin_view().unwrap();
        let view = PathContext {
            items: vec![PathItem {
                path: "photo.png".into(),
                name: "photo.png".into(),
                directory: false,
                image: true,
                document: true,
            }],
            folder: None,
            omitted: 0,
            token: first.to_string(),
        };
        state.publish_view(view.clone()).unwrap();
        assert_eq!(
            state
                .view(&view.token)
                .unwrap()
                .image_paths(Some(0))
                .unwrap(),
            vec![PathBuf::from("photo.png")]
        );
        assert!(view.item(Some(1)).is_err());
        assert!(view.folder().is_err());
        let (_, _, _, next) = state.begin_view().unwrap();
        assert!(state.view(&view.token).is_err());
        assert!(state.publish_view(view.clone()).is_err());
        assert!(state.view(&next.to_string()).is_err());
        state.clear();
        assert!(state
            .publish_view(PathContext {
                token: next.to_string(),
                ..view
            })
            .is_err());
    }
    #[test]
    fn path_selection_revision_rejects_late_publication_and_old_actions() {
        let state = SelectedPaths::default();
        let revision = state.revision().unwrap();
        state
            .replace_at(
                ExplorerContext {
                    paths: vec!["one.txt".into()],
                    total: 1,
                    ..Default::default()
                },
                revision,
            )
            .unwrap();
        let token = state.revision().unwrap().to_string();
        assert!(
            state.check(&token).is_err(),
            "unpublished view cannot authorize an action"
        );
        let (_, _, _, revision) = state.begin_view().unwrap();
        let token = revision.to_string();
        let view = PathContext {
            items: vec![],
            folder: None,
            omitted: 1,
            token: token.clone(),
        };
        state.publish_view(view.clone()).unwrap();
        assert!(state.check(&token).is_ok());
        assert!(
            state.publish_view(view).is_err(),
            "one revision must not publish different rows"
        );
        state.clear();
        assert!(state.check(&token).is_err());
        assert!(state
            .replace_at(
                ExplorerContext {
                    paths: vec!["late.txt".into()],
                    total: 1,
                    ..Default::default()
                },
                revision
            )
            .is_err());
        assert!(state.slot.lock().unwrap().source.paths.is_empty());
    }
}
