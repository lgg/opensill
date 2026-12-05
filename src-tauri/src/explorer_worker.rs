//! Read-only Explorer selection through the typed ShellWindows COM interfaces.
//! Runs in a bounded native helper, never on the UI thread.
use serde::{Deserialize, Serialize};
use std::{io, path::PathBuf};

const MAX_SELECTION: usize = 100;
const MAX_WINDOWS: i32 = 4096;
const MAX_PATH_UNITS: usize = 32767;
const REQUEST_LIMIT: usize = 128;
const RESPONSE_LIMIT: usize = 256 * 1024;

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct ExplorerContext {
    pub folder: Option<PathBuf>,
    pub paths: Vec<PathBuf>,
    pub total: usize,
}

#[derive(Serialize, Deserialize)]
struct Request {
    hwnd: isize,
    pid: u32,
    include_paths: bool,
}

impl Request {
    fn valid(&self) -> bool {
        self.hwnd != 0 && self.pid != 0
    }

    fn matches_owner(&self, owner: Option<u32>) -> bool {
        self.valid() && owner == Some(self.pid)
    }
}

fn selection_count(count: i32) -> Result<(usize, usize), String> {
    let count = usize::try_from(count).map_err(|_| "Invalid Explorer selection count")?;
    Ok((count, count.min(MAX_SELECTION)))
}

fn validate_context(context: &ExplorerContext, include_paths: bool) -> Result<(), String> {
    if context.paths.len() > MAX_SELECTION
        || context.total < context.paths.len()
        || (!include_paths && (context.total != 0 || !context.paths.is_empty()))
    {
        return Err("Invalid Explorer selection".into());
    }
    let valid_path = |path: &std::path::Path| {
        path.to_str().is_some_and(|s| {
            !s.is_empty() && !s.contains('\0') && s.encode_utf16().count() <= MAX_PATH_UNITS
        })
    };
    if context.folder.as_deref().is_some_and(|p| !valid_path(p))
        || context.paths.iter().any(|p| !valid_path(p))
    {
        return Err("Invalid Explorer path".into());
    }
    Ok(())
}

// Filesystem probes can block on removable media or a retargeted junction.
// Keep them inside the same bounded worker as the COM query.
fn filter_local(
    mut context: ExplorerContext,
    mut allowed: impl FnMut(&std::path::Path, bool) -> bool,
) -> ExplorerContext {
    context.paths.retain(|path| allowed(path, false));
    context.folder = context.folder.filter(|path| allowed(path, true));
    context
}

pub fn serve() -> io::Result<()> {
    crate::worker_ipc::serve(REQUEST_LIMIT, RESPONSE_LIMIT, |request: Request| {
        if !request.valid() {
            return Err(crate::worker_ipc::invalid());
        }
        let result = native_query(&request).and_then(|context| {
            validate_context(&context, request.include_paths)?;
            let context = filter_local(context, |path, directory_only| {
                let Ok(actual) = crate::local_path::canonical_local(path) else {
                    return false;
                };
                if directory_only {
                    actual.is_dir()
                } else {
                    actual.is_file() || actual.is_dir()
                }
            });
            if !request.matches_owner(crate::foreground::window_pid(request.hwnd)) {
                return Err("Explorer window changed during query".into());
            }
            Ok(context)
        });
        Ok(result)
    })
}

pub(crate) fn query(hwnd: isize, pid: u32, include_paths: bool) -> Result<ExplorerContext, String> {
    let request = Request {
        hwnd,
        pid,
        include_paths,
    };
    if !request.matches_owner(crate::foreground::window_pid(hwnd)) {
        return Err("Explorer window unavailable or changed".into());
    }
    #[cfg(windows)]
    {
        use crate::worker_ipc::{Client, TransportError};
        let mut client = Client::<Request, Result<ExplorerContext, String>>::default();
        let context = client
            .request_cancellable(
                "--opensill-explorer-worker",
                request,
                REQUEST_LIMIT,
                RESPONSE_LIMIT,
                std::time::Duration::from_secs(5),
                || crate::foreground::window_pid(hwnd) != Some(pid),
            )
            .map_err(|e| match e {
                TransportError::Timeout => "Explorer query timed out",
                TransportError::Cancelled => "Explorer query cancelled",
                TransportError::Unavailable => "Explorer query unavailable",
            })??;
        validate_context(&context, include_paths)?;
        if crate::foreground::window_pid(hwnd) != Some(pid) {
            return Err("Explorer window changed during query".into());
        }
        Ok(context)
    }
    #[cfg(not(windows))]
    {
        let _ = include_paths;
        Err("Windows adapter only".into())
    }
}

#[cfg(windows)]
fn native_query(request: &Request) -> Result<ExplorerContext, String> {
    let Request {
        hwnd,
        pid,
        include_paths,
    } = *request;
    use windows::{
        core::Interface,
        Win32::{
            System::{
                Com::{
                    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL,
                    COINIT_APARTMENTTHREADED,
                },
                Variant::VARIANT,
            },
            UI::Shell::{
                Folder2, FolderItem, IShellFolderViewDual, IShellWindows, IWebBrowser2,
                ShellWindows,
            },
        },
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, IsWindow};
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe {
                CoUninitialize();
            }
        }
    }
    fn path(item: &FolderItem) -> Result<Option<PathBuf>, String> {
        // SAFETY: this interface is owned by the current initialized COM apartment.
        unsafe {
            if item.IsFileSystem().map_err(|e| e.to_string())?.0 == 0 {
                return Ok(None);
            }
            let value = item.Path().map_err(|e| e.to_string())?;
            if value.len() > MAX_PATH_UNITS || value.contains(&0) {
                return Err("Invalid Explorer path".into());
            }
            let value = String::from_utf16(&value).map_err(|_| "Invalid Explorer path encoding")?;
            Ok((!value.is_empty()).then(|| PathBuf::from(value)))
        }
    }
    let owner = || {
        let mut pid = 0;
        // SAFETY: the HWND is treated as an opaque integer and never dereferenced.
        let thread = unsafe { GetWindowThreadProcessId(hwnd as _, &mut pid) };
        if thread == 0 || pid == 0 || unsafe { IsWindow(hwnd as _) } == 0 {
            None
        } else {
            Some(pid)
        }
    };
    if !request.matches_owner(owner()) {
        return Err("Explorer window changed before query".into());
    }
    if !crate::foreground::window_executable(hwnd).eq_ignore_ascii_case("explorer.exe") {
        return Ok(ExplorerContext::default());
    }
    // SAFETY: initialize COM on this dedicated helper thread; the guard outlives
    // all interface references and balances each successful initialization.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|e| e.to_string())?;
    }
    let _apartment = Apartment;
    let context = unsafe {
        let windows: IShellWindows =
            CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).map_err(|e| e.to_string())?;
        let count = windows.Count().map_err(|e| e.to_string())?;
        if !(0..=MAX_WINDOWS).contains(&count) {
            return Err("Invalid ShellWindows count".into());
        }
        let mut matched = None;
        for index in 0..count {
            // ShellWindows may contain closed or non-Explorer automation entries.
            let entry = match windows.Item(&VARIANT::from(index)) {
                Ok(entry) => entry,
                Err(_) => continue,
            };
            let browser: IWebBrowser2 = match entry.cast() {
                Ok(browser) => browser,
                Err(_) => continue,
            };
            if browser.HWND().map(|value| value.0).ok() != Some(hwnd) {
                continue;
            }
            if matched.is_some() {
                return Err("Ambiguous Explorer window".into());
            }
            matched = Some(browser);
        }
        let Some(browser) = matched else {
            return Ok(ExplorerContext::default());
        };
        let view: IShellFolderViewDual = browser
            .Document()
            .and_then(|document| document.cast())
            .map_err(|e| e.to_string())?;
        let folder: Folder2 = view
            .Folder()
            .and_then(|folder| folder.cast())
            .map_err(|e| e.to_string())?;
        let folder = path(&folder.Self_().map_err(|e| e.to_string())?)?;
        let mut context = ExplorerContext {
            folder,
            ..Default::default()
        };
        if include_paths {
            let items = view.SelectedItems().map_err(|e| e.to_string())?;
            let (total, limit) = selection_count(items.Count().map_err(|e| e.to_string())?)?;
            context.total = total;
            for index in 0..limit {
                let item = items
                    .Item(&VARIANT::from(index as i32))
                    .map_err(|e| e.to_string())?;
                if let Some(path) = path(&item)? {
                    context.paths.push(path);
                }
            }
        }
        if browser.HWND().map(|value| value.0).ok() != Some(hwnd) {
            return Err("Explorer window changed during query".into());
        }
        context
    };
    if owner() != Some(pid) {
        return Err("Explorer window changed during query".into());
    }
    Ok(context)
}

#[cfg(not(windows))]
fn native_query(_: &Request) -> Result<ExplorerContext, String> {
    Err("Windows adapter only".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_selection_preserves_total() {
        assert!(selection_count(-1).is_err());
        assert_eq!(selection_count(0).unwrap(), (0, 0));
        assert_eq!(selection_count(101).unwrap(), (101, 100));
    }
    #[test]
    fn response_validates_mode_counts_and_unicode_paths() {
        let mut context = ExplorerContext {
            folder: Some("C:/тест".into()),
            paths: vec!["C:/тест/文.txt".into()],
            total: 2,
        };
        assert!(validate_context(&context, true).is_ok());
        assert!(validate_context(&context, false).is_err());
        context.total = 0;
        assert!(validate_context(&context, true).is_err());
        context.paths.clear();
        assert!(validate_context(&context, false).is_ok());
        context.folder = Some("bad\0path".into());
        assert!(validate_context(&context, false).is_err());
    }
    #[test]
    fn request_binds_window_to_reviewed_process() {
        let request = Request {
            hwnd: 123,
            pid: 42,
            include_paths: true,
        };
        assert!(request.matches_owner(Some(42)));
        assert!(!request.matches_owner(Some(43)));
        assert!(!request.matches_owner(None));
        let encoded = bincode::serialize(&request).unwrap();
        let decoded: Request = bincode::deserialize(&encoded).unwrap();
        assert_eq!(decoded.hwnd, 123);
        assert!(decoded.matches_owner(Some(42)));
    }

    #[test]
    fn local_filter_preserves_order_and_original_selection_count() {
        let context = ExplorerContext {
            folder: Some("remote-folder".into()),
            paths: vec!["first".into(), "remote-file".into(), "last".into()],
            total: 4,
        };
        let filtered = filter_local(context, |path, directory_only| {
            !directory_only && !path.to_str().unwrap().starts_with("remote")
        });
        assert!(filtered.folder.is_none());
        assert_eq!(
            filtered.paths,
            vec![PathBuf::from("first"), PathBuf::from("last")]
        );
        assert_eq!(filtered.total, 4);
    }

    #[test]
    fn no_window_never_starts_worker() {
        assert!(query(0, 1, true).is_err());
        assert!(query(1, 0, true).is_err());
    }
}
