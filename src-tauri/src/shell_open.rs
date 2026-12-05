//! Open a validated URL/folder/document with the Windows user's association.
//! SEE_MASK_HMONITOR passes a native destination hint without forcing a
//! browser executable, bypassing a browser picker, or moving an existing
//! Explorer/browser window. The association handler may ignore this hint.
//! https://learn.microsoft.com/windows/win32/api/shellapi/ns-shellapi-shellexecuteinfow
use std::{ffi::OsString, path::PathBuf};
type ReviewResult = Result<(), String>;
enum Target {
    Url(String),
    Folder(PathBuf),
    Reveal(PathBuf),
    Document { path: PathBuf, reviewed: PathBuf },
}
impl Target {
    fn checked(&self) -> Result<OsString, String> {
        match self {
            Self::Url(value) => Ok(opensill_core::safe_http_url(value)?.into()),
            Self::Folder(path) => {
                if !crate::local_path::existing(&path) || !path.is_dir() {
                    return Err("Local directory is unavailable".into());
                }
                Ok(path.as_os_str().to_owned())
            }
            Self::Reveal(path) => {
                if !crate::local_path::existing(&path) || !path.is_file() {
                    return Err("File no longer available locally".into());
                }
                let parent = path.parent().ok_or("No parent directory")?;
                if !crate::local_path::existing(parent) || !parent.is_dir() {
                    return Err("Local parent directory unavailable".into());
                }
                Ok(path.as_os_str().to_owned())
            }
            Self::Document { path, reviewed } => {
                if crate::local_path::checked_document(path)? != *reviewed {
                    return Err("Document target changed; retry".into());
                }
                Ok(path.as_os_str().to_owned())
            }
        }
    }
    fn identity(&self) -> Result<(OsString, Option<PathBuf>, Option<PathBuf>), String> {
        let value = self.checked()?;
        let resolved = match self {
            Self::Url(_) => None,
            Self::Folder(path) | Self::Reveal(path) | Self::Document { path, .. } => {
                Some(crate::local_path::canonical_local(path)?)
            }
        };
        let parent = match self {
            Self::Reveal(path) => Some(crate::local_path::checked_directory(
                path.parent().ok_or("No parent directory")?,
            )?),
            _ => None,
        };
        Ok((value, resolved, parent))
    }
}
/// Recheck the reviewed native identity and caller at the actual side
/// effect boundary. Once the OS association starts it cannot be recalled.
fn check_dispatch(
    target: &Target,
    reviewed: &(OsString, Option<PathBuf>, Option<PathBuf>),
    current: impl Fn() -> ReviewResult,
) -> ReviewResult {
    current()?;
    if &target.identity()? != reviewed {
        return Err("Shell target changed; review again".into());
    }
    current()
}
pub fn url(
    value: String,
    position: Option<(i32, i32)>,
    current: impl Fn() -> ReviewResult + Send + 'static,
) -> ReviewResult {
    dispatch(Target::Url(value), position, current)
}
pub fn folder(
    path: PathBuf,
    position: Option<(i32, i32)>,
    current: impl Fn() -> ReviewResult + Send + 'static,
) -> ReviewResult {
    dispatch(Target::Folder(path), position, current)
}
pub fn document(
    path: PathBuf,
    reviewed: PathBuf,
    position: Option<(i32, i32)>,
    current: impl Fn() -> ReviewResult + Send + 'static,
) -> ReviewResult {
    dispatch(Target::Document { path, reviewed }, position, current)
}
pub fn reveal(
    path: PathBuf,
    position: Option<(i32, i32)>,
    current: impl Fn() -> ReviewResult + Send + 'static,
) -> ReviewResult {
    dispatch(Target::Reveal(path), position, current)
}

#[cfg(windows)]
fn dispatch(
    target: Target,
    position: Option<(i32, i32)>,
    current: impl Fn() -> ReviewResult + Send + 'static,
) -> ReviewResult {
    use std::{
        sync::{
            atomic::{AtomicBool, AtomicUsize, Ordering},
            mpsc, Arc,
        },
        time::Duration,
    };
    current()?;
    let reviewed = target.identity()?;
    current()?;
    // Shell/DDE/association handlers may block. Do not accumulate unlimited
    // detached threads or attempt to terminate an in-process COM call.
    static ACTIVE: AtomicUsize = AtomicUsize::new(0);
    struct Slot;
    impl Drop for Slot {
        fn drop(&mut self) {
            ACTIVE.fetch_sub(1, Ordering::AcqRel);
        }
    }
    if ACTIVE
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
            (n < 2).then_some(n + 1)
        })
        .is_err()
    {
        return Err("Windows association handlers are busy; retry after they return".into());
    }
    let slot = Slot;
    let (tx, rx) = mpsc::sync_channel(1);
    let expired = Arc::new(AtomicBool::new(false));
    let worker_expired = expired.clone();
    std::thread::Builder::new()
        .name("shell-association".into())
        .spawn(move || {
            let _slot = slot;
            let live = || {
                if worker_expired.load(Ordering::Acquire) {
                    return Err("Shell launch expired before dispatch".into());
                }
                current()
            };
            let recheck = || check_dispatch(&target, &reviewed, &live);
            let reveal = matches!(&target, Target::Reveal(_));
            let result =
                recheck().and_then(|_| native_open(reviewed.0.clone(), position, reveal, &recheck));
            let _ = tx.send(result);
        })
        .map_err(|e| e.to_string())?;
    match rx.recv_timeout(Duration::from_secs(15)) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            expired.store(true, Ordering::Release);
            Err("Windows association did not respond; an already dispatched launch may still complete. Check before retrying.".into())
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            Err("Windows association worker failed; check before retrying".into())
        }
    }
}
#[cfg(not(windows))]
fn dispatch(
    target: Target,
    _: Option<(i32, i32)>,
    current: impl Fn() -> ReviewResult + Send + 'static,
) -> ReviewResult {
    current()?;
    let reveal = matches!(&target, Target::Reveal(_));
    let reviewed = target.identity()?;
    check_dispatch(&target, &reviewed, &current)?;
    let path = reviewed.0;
    if reveal {
        return open::that_detached(
            std::path::Path::new(&path)
                .parent()
                .ok_or("No parent directory")?,
        )
        .map_err(|e| e.to_string());
    }
    open::that_detached(path).map_err(|e| e.to_string())
}

#[cfg(windows)]
fn native_open(
    value: OsString,
    position: Option<(i32, i32)>,
    reveal: bool,
    current: impl Fn() -> ReviewResult,
) -> ReviewResult {
    use std::{os::windows::ffi::OsStrExt, ptr::null};
    use windows_sys::Win32::{
        Foundation::POINT,
        Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONULL},
        System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
        },
        UI::{
            Shell::{
                ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_HMONITOR, SEE_MASK_NOASYNC,
                SHELLEXECUTEINFOW, SHELLEXECUTEINFOW_0,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    };
    let mut file: Vec<u16> = value.encode_wide().collect();
    if file.is_empty() || file.contains(&0) {
        return Err("Invalid shell target".into());
    }
    file.push(0);
    // Shell extensions can require STA. This is a fresh, short-lived
    // thread; balance every successful initialization (including S_FALSE).
    let hr = unsafe {
        CoInitializeEx(
            null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        )
    };
    if hr < 0 {
        return Err(format!(
            "Shell COM initialization failed (0x{:08x})",
            hr as u32
        ));
    }
    struct Com;
    impl Drop for Com {
        fn drop(&mut self) {
            unsafe {
                CoUninitialize();
            }
        }
    }
    let _com = Com;
    current()?;
    if reveal {
        // A fully qualified PIDL plus cidl=0 selects exactly this item in
        // its parent. Unlike explorer.exe /select, no command-line parsing
        // or comma/quote ambiguity is involved. Explorer owns placement.
        use windows_sys::Win32::UI::Shell::{
            Common::ITEMIDLIST, ILFree, SHOpenFolderAndSelectItems, SHParseDisplayName,
        };
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        let hr = unsafe {
            SHParseDisplayName(
                file.as_ptr(),
                std::ptr::null_mut(),
                &mut pidl,
                0,
                std::ptr::null_mut(),
            )
        };
        struct Pidl(*mut ITEMIDLIST);
        impl Drop for Pidl {
            fn drop(&mut self) {
                if !self.0.is_null() {
                    unsafe {
                        ILFree(self.0);
                    }
                }
            }
        }
        let pidl = Pidl(pidl);
        if hr < 0 || pidl.0.is_null() {
            return Err(format!(
                "Cannot resolve Explorer item (0x{:08x})",
                hr as u32
            ));
        }
        current()?;
        let hr = unsafe { SHOpenFolderAndSelectItems(pidl.0, 0, null(), 0) };
        if hr < 0 {
            return Err(format!("Cannot reveal Explorer item (0x{:08x})", hr as u32));
        }
        return Ok(());
    }
    let verb = [b'o' as u16, b'p' as u16, b'e' as u16, b'n' as u16, 0];
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    // The calling thread has no persistent message loop. Wait for the
    // shell to acknowledge dispatch; preserve ordinary security prompts.
    info.fMask = SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.nShow = SW_SHOWNORMAL;
    if let Some((x, y)) = position {
        let monitor = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL) };
        if !monitor.is_null() {
            info.fMask |= SEE_MASK_HMONITOR;
            info.Anonymous = SHELLEXECUTEINFOW_0 { hMonitor: monitor };
        }
    }
    // No lpParameters, elevation, environment substitution or raw command
    // string. The OS association remains the sole chooser of the handler.
    current()?;
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        return Err(format!(
            "Cannot open with the Windows association: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn revoked_shell_dispatch_never_checks_or_opens_a_target() {
        let target = Target::Url("file:///C:/bad.exe".into());
        let reviewed = (OsString::new(), None, None);
        assert_eq!(
            check_dispatch(&target, &reviewed, || Err("revoked".into())).unwrap_err(),
            "revoked"
        );
        assert_eq!(
            url("https://example.org".into(), None, || Err("revoked".into())).unwrap_err(),
            "revoked"
        );
    }
    #[test]
    fn dispatch_checks_review_again_after_validating_target() {
        let target = Target::Url("https://example.org".into());
        let reviewed = target.identity().unwrap();
        let checks = std::cell::Cell::new(0);
        let result = check_dispatch(&target, &reviewed, || {
            checks.set(checks.get() + 1);
            if checks.get() == 2 {
                Err("revoked".into())
            } else {
                Ok(())
            }
        });
        assert_eq!(result.unwrap_err(), "revoked");
        assert_eq!(checks.get(), 2);
    }
    #[cfg(unix)]
    #[test]
    fn local_folder_alias_retargeting_revokes_shell_identity() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("a");
        let b = d.path().join("b");
        let link = d.path().join("link");
        std::fs::create_dir(&a).unwrap();
        std::fs::create_dir(&b).unwrap();
        std::os::unix::fs::symlink(&a, &link).unwrap();
        let target = Target::Folder(link.clone());
        let reviewed = target.identity().unwrap();
        assert!(check_dispatch(&target, &reviewed, || Ok(())).is_ok());
        std::fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(&b, &link).unwrap();
        assert!(check_dispatch(&target, &reviewed, || Ok(()))
            .unwrap_err()
            .contains("changed"));
    }
    #[test]
    fn url_target_only_accepts_http_and_https() {
        assert_eq!(
            Target::Url("https://example.org".into()).checked().unwrap(),
            OsString::from("https://example.org/")
        );
        for value in [
            "file:///C:/test.exe",
            "ms-settings:",
            "https://user@example.org",
            "https://exam\nple.org",
        ] {
            assert!(Target::Url(value.into()).checked().is_err(), "{value}");
        }
    }
    #[test]
    fn reveal_preserves_exact_unicode_comma_and_space_path() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("отчёт, 2026.txt");
        std::fs::write(&file, b"fixture").unwrap();
        assert_eq!(
            Target::Reveal(file.clone()).checked().unwrap(),
            file.as_os_str()
        );
        assert!(Target::Reveal(dir.path().into()).checked().is_err());
        std::fs::remove_file(&file).unwrap();
        assert!(Target::Reveal(file).checked().is_err());
    }
    #[test]
    fn folder_and_document_targets_revalidate_without_launching() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.txt");
        std::fs::write(&file, b"fixture").unwrap();
        let reviewed = std::fs::canonicalize(&file).unwrap();
        assert_eq!(
            Target::Folder(dir.path().into()).checked().unwrap(),
            dir.path().as_os_str()
        );
        assert!(Target::Folder(file.clone()).checked().is_err());
        assert_eq!(
            Target::Document {
                path: file.clone(),
                reviewed: reviewed.clone()
            }
            .checked()
            .unwrap(),
            file.as_os_str()
        );
        assert!(Target::Document {
            path: file.clone(),
            reviewed: dir.path().into()
        }
        .checked()
        .is_err());
        std::fs::remove_file(&file).unwrap();
        assert!(Target::Document {
            path: file,
            reviewed
        }
        .checked()
        .is_err());
    }
}
