//! Explicit process launches with a monitor-specific initial-position hint.
//! Windows may ignore the hint for existing instances or apps that choose
//! their own placement. A bounded fallback only considers an unambiguous
//! ordinary window of the newly created process; never move unrelated windows.
//! STARTUPINFO: https://learn.microsoft.com/windows/win32/api/processthreadsapi/ns-processthreadsapi-startupinfow
use opensill_core::Rect;
use std::path::Path;

fn origin(work: Rect) -> Option<(i32, i32)> {
    if work.width == 0 || work.height == 0 {
        return None;
    }
    Some((
        work.x.checked_add((work.width / 8).min(48) as i32)?,
        work.y.checked_add((work.height / 8).min(48) as i32)?,
    ))
}

pub fn position(
    app: &tauri::AppHandle,
    monitor: Option<tauri::window::Monitor>,
) -> Option<(i32, i32)> {
    let monitor = crate::utility::placement_monitor(app, monitor)?;
    origin(crate::utility::checked_monitor_work(&monitor).ok()?)
}

pub fn powershell(
    cwd: Option<&Path>,
    args: &[&str],
    position: Option<(i32, i32)>,
    current: impl Fn() -> Result<(), String>,
) -> Result<(), String> {
    current()?;
    let root = std::env::var_os("SystemRoot").ok_or("SystemRoot unavailable")?;
    let exe = std::path::PathBuf::from(root).join("System32/WindowsPowerShell/v1.0/powershell.exe");
    spawn(&exe, cwd, args, true, position, current)
}

// Quote an argument using the Windows CRT/CommandLineToArgvW convention.
// Backslashes preceding a quote or the closing delimiter must be doubled.
// Work on UTF-16 to preserve native paths without lossy conversion.
#[cfg(any(windows, test))]
fn quote(arg: &[u16], out: &mut Vec<u16>) {
    let slash = b'\\' as u16;
    let double = b'"' as u16;
    out.push(double);
    let mut pending = 0;
    for &c in arg {
        if c == slash {
            pending += 1;
            continue;
        }
        let count = if c == double {
            pending * 2 + 1
        } else {
            pending
        };
        out.extend(std::iter::repeat(slash).take(count));
        out.push(c);
        pending = 0;
    }
    out.extend(std::iter::repeat(slash).take(pending * 2));
    out.push(double);
}
#[cfg(any(windows, test))]
pub(crate) fn command_line(exe: &[u16], args: &[&str]) -> Result<Vec<u16>, String> {
    if exe.is_empty() || exe.contains(&0) || exe.contains(&(b'"' as u16)) {
        return Err("Invalid executable name".into());
    }
    let mut out = Vec::new();
    quote(exe, &mut out);
    for arg in args {
        if arg.contains('\0') {
            return Err("Argument contains NUL".into());
        }
        out.push(b' ' as u16);
        let units: Vec<_> = arg.encode_utf16().collect();
        if units.is_empty() || units.iter().any(|&u| matches!(u, 9 | 32 | 34)) {
            quote(&units, &mut out);
        } else {
            out.extend_from_slice(&units);
        }
        if out.len() >= 32767 {
            return Err("Windows command line too long".into());
        }
    }
    if out.len() >= 32767 {
        return Err("Windows command line too long".into());
    }
    out.push(0);
    Ok(out)
}

#[derive(Debug, PartialEq, Eq)]
struct SpawnIdentity {
    exe: crate::local_path::ExecutableIdentity,
    cwd: Option<std::path::PathBuf>,
}
impl SpawnIdentity {
    fn read(exe: &Path, cwd: Option<&Path>) -> Result<Self, String> {
        Ok(Self {
            exe: crate::local_path::review_executable(exe)?,
            cwd: cwd.map(crate::local_path::checked_directory).transpose()?,
        })
    }
    fn check(
        &self,
        exe: &Path,
        cwd: Option<&Path>,
        current: impl Fn() -> Result<(), String>,
    ) -> Result<(), String> {
        current()?;
        if &Self::read(exe, cwd)? != self {
            return Err("Launch executable or working directory changed; retry".into());
        }
        current()
    }
}
pub fn spawn(
    exe: &Path,
    cwd: Option<&Path>,
    args: &[&str],
    console: bool,
    position: Option<(i32, i32)>,
    current: impl Fn() -> Result<(), String>,
) -> Result<(), String> {
    spawn_inner(exe, cwd, args, console, position, None, current)
}
/// The explicit program approval has already hashed the executable before
/// the modal dialog. Rehash it exactly once at the final creation boundary,
/// not in every inexpensive lifecycle check.
pub fn spawn_approved(
    exe: &Path,
    approval: &crate::local_path::ExecutableApproval,
    args: &[&str],
    position: Option<(i32, i32)>,
    current: impl Fn() -> Result<(), String>,
) -> Result<(), String> {
    spawn_inner(
        exe,
        Some(&approval.identity.directory),
        args,
        false,
        position,
        Some(approval),
        current,
    )
}
#[cfg(windows)]
fn spawn_inner(
    exe: &Path,
    cwd: Option<&Path>,
    args: &[&str],
    console: bool,
    position: Option<(i32, i32)>,
    approval: Option<&crate::local_path::ExecutableApproval>,
    current: impl Fn() -> Result<(), String>,
) -> Result<(), String> {
    use std::{os::windows::ffi::OsStrExt, ptr::null};
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{
            CreateProcessW, CREATE_NEW_CONSOLE, PROCESS_INFORMATION, STARTF_USEPOSITION,
            STARTUPINFOW,
        },
    };
    current()?;
    let reviewed = SpawnIdentity::read(exe, cwd)?;
    if approval.is_some_and(|approved| approved.identity != reviewed.exe) {
        return Err("Executable changed; review again".into());
    }
    let mut application: Vec<u16> = exe.as_os_str().encode_wide().collect();
    let mut line = command_line(&application, args)?;
    application.push(0);
    let directory = match cwd {
        Some(p) => {
            let mut value: Vec<u16> = p.as_os_str().encode_wide().collect();
            if value.contains(&0) {
                return Err("Directory contains NUL".into());
            }
            value.push(0);
            Some(value)
        }
        None => None,
    };
    let mut startup: STARTUPINFOW = unsafe { std::mem::zeroed() };
    startup.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
    if let Some((x, y)) = position {
        startup.dwFlags = STARTF_USEPOSITION;
        startup.dwX = x as u32;
        startup.dwY = y as u32;
    }
    let mut process: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let flags = if console { CREATE_NEW_CONSOLE } else { 0 };
    // Explicit executable, mutable command line, no inherited handles and
    // no shell. The child owns its lifetime; retain its process handle only
    // while a bounded GUI placement worker needs to verify its identity.
    let target = if !console {
        position.and_then(placement::target_at)
    } else {
        None
    };
    let input_baseline = if target.is_some() {
        placement::last_input()
    } else {
        None
    };
    reviewed.check(exe, cwd, &current)?;
    if let Some(approval) = approval {
        approval.check(exe)?;
        reviewed.check(exe, cwd, &current)?;
    }
    let ok = unsafe {
        CreateProcessW(
            application.as_ptr(),
            line.as_mut_ptr(),
            null(),
            null(),
            0,
            flags,
            null(),
            directory.as_ref().map_or(null(), |p| p.as_ptr()),
            &startup,
            &mut process,
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    unsafe {
        CloseHandle(process.hThread);
    }
    // Keep an owned process handle during bounded GUI placement. A process
    // that delegates to an existing instance is never followed.
    use std::os::windows::io::FromRawHandle;
    let handle = unsafe { std::os::windows::io::OwnedHandle::from_raw_handle(process.hProcess) };
    if !console {
        if let (Some(target), Some(baseline)) = (target, input_baseline) {
            placement::schedule(handle, process.dwProcessId, target, baseline);
            return Ok(());
        }
    }
    drop(handle);
    Ok(())
}
#[cfg(not(windows))]
fn spawn_inner(
    _: &Path,
    _: Option<&Path>,
    _: &[&str],
    _: bool,
    _: Option<(i32, i32)>,
    _: Option<&crate::local_path::ExecutableApproval>,
    current: impl Fn() -> Result<(), String>,
) -> Result<(), String> {
    current()?;
    Err("Windows adapter only".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn revoked_process_launch_never_attempts_native_creation() {
        assert_eq!(
            spawn(Path::new("missing.exe"), None, &[], false, None, || Err(
                "revoked".into()
            ))
            .unwrap_err(),
            "revoked"
        );
    }
    #[test]
    fn spawn_identity_rechecks_caller_after_validating_local_paths() {
        let d = tempfile::tempdir().unwrap();
        let exe = d.path().join("tool.exe");
        std::fs::write(&exe, b"fixture").unwrap();
        let reviewed = SpawnIdentity::read(&exe, Some(d.path())).unwrap();
        let checks = std::cell::Cell::new(0);
        assert_eq!(
            reviewed
                .check(&exe, Some(d.path()), || {
                    checks.set(checks.get() + 1);
                    if checks.get() == 2 {
                        Err("revoked".into())
                    } else {
                        Ok(())
                    }
                })
                .unwrap_err(),
            "revoked"
        );
        let other = d.path().join("other");
        std::fs::create_dir(&other).unwrap();
        assert!(reviewed
            .check(&exe, Some(&other), || Ok(()))
            .unwrap_err()
            .contains("changed"));
        std::fs::remove_file(&exe).unwrap();
        assert!(reviewed.check(&exe, Some(d.path()), || Ok(())).is_err());
    }
    #[test]
    fn placement_uses_physical_work_area_including_negative_coordinates() {
        assert_eq!(
            origin(Rect {
                x: -1920,
                y: -1080,
                width: 1920,
                height: 1040
            }),
            Some((-1872, -1032))
        );
        assert_eq!(
            origin(Rect {
                x: 0,
                y: 0,
                width: 16,
                height: 8
            }),
            Some((2, 1))
        );
        assert_eq!(
            origin(Rect {
                x: 0,
                y: 0,
                width: 0,
                height: 800
            }),
            None
        );
        assert_eq!(
            origin(Rect {
                x: i32::MAX,
                y: 0,
                width: 100,
                height: 800
            }),
            None
        );
    }
    #[test]
    fn quotes_empty_unicode_quotes_and_trailing_backslashes() {
        let exe: Vec<_> = r"C:\Program Files\tool.exe".encode_utf16().collect();
        let line = command_line(
            &exe,
            &[
                "",
                "Привет",
                r#"a"b"#,
                r"C:\my folder\",
                "-EncodedCommand",
                "YWJj",
            ],
        )
        .unwrap();
        assert_eq!(line.last(), Some(&0));
        assert_eq!(
            String::from_utf16(&line[..line.len() - 1]).unwrap(),
            r#""C:\Program Files\tool.exe" "" Привет "a\"b" "C:\my folder\\" -EncodedCommand YWJj"#
        );
        assert!(command_line(&exe, &["a\0b"]).is_err());
        assert!(command_line(&exe, &[&"a".repeat(32767)]).is_err());
    }
}

// Some GUI applications ignore STARTF_USEPOSITION. A bounded, process-owned
// fallback moves only an unambiguous ordinary window, without activation or
// resizing. Existing instances, elevated/blocked windows, splash/tool windows,
// minimized/maximized windows, and missing monitors are left alone.
#[cfg(windows)]
mod placement {
    use std::{
        os::windows::io::{AsRawHandle, OwnedHandle},
        sync::atomic::{AtomicUsize, Ordering},
        time::{Duration, Instant},
    };
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT, WAIT_TIMEOUT},
        Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITORINFOEXW,
            MONITOR_DEFAULTTONULL,
        },
        System::Threading::WaitForSingleObject,
        UI::{
            Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
            WindowsAndMessaging::*,
        },
    };
    static ACTIVE: AtomicUsize = AtomicUsize::new(0);
    struct Slot;
    impl Drop for Slot {
        fn drop(&mut self) {
            ACTIVE.fetch_sub(1, Ordering::AcqRel);
        }
    }
    pub(super) fn last_input() -> Option<u32> {
        let mut info = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        if unsafe { GetLastInputInfo(&mut info) } == 0 {
            None
        } else {
            Some(info.dwTime)
        }
    }
    pub(super) fn target_at(point: (i32, i32)) -> Option<super::PlacementTarget> {
        let monitor = unsafe {
            MonitorFromPoint(
                POINT {
                    x: point.0,
                    y: point.1,
                },
                MONITOR_DEFAULTTONULL,
            )
        };
        if monitor.is_null() {
            return None;
        }
        let mut info: MONITORINFOEXW = unsafe { std::mem::zeroed() };
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if unsafe {
            GetMonitorInfoW(
                monitor,
                (&mut info as *mut MONITORINFOEXW).cast::<MONITORINFO>(),
            )
        } == 0
        {
            return None;
        }
        let rect = |r: RECT| [r.left, r.top, r.right, r.bottom];
        let bounds = rect(info.monitorInfo.rcMonitor);
        let work = rect(info.monitorInfo.rcWork);
        if bounds[2] <= bounds[0]
            || bounds[3] <= bounds[1]
            || work[2] <= work[0]
            || work[3] <= work[1]
        {
            return None;
        }
        Some(super::PlacementTarget {
            point,
            handle: monitor as isize,
            device: info.szDevice,
            bounds,
            work,
        })
    }
    pub(super) fn schedule(
        process: OwnedHandle,
        pid: u32,
        target: super::PlacementTarget,
        baseline: u32,
    ) {
        if ACTIVE
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < 4).then_some(n + 1)
            })
            .is_err()
        {
            return;
        }
        let slot = Slot;
        // The owned handle and slot are also dropped if thread creation fails.
        let _ = std::thread::Builder::new()
            .name("launch-placement".into())
            .spawn(move || {
                let _slot = slot;
                place(process, pid, target, baseline);
            });
    }
    struct Search {
        pid: u32,
        first: HWND,
        count: u32,
    }
    unsafe extern "system" fn collect(hwnd: HWND, param: LPARAM) -> i32 {
        let search = unsafe { &mut *(param as *mut Search) };
        let mut pid = 0;
        unsafe {
            if GetWindowThreadProcessId(hwnd, &mut pid) == 0
                || pid != search.pid
                || IsWindowVisible(hwnd) == 0
                || IsIconic(hwnd) != 0
                || IsZoomed(hwnd) != 0
                || !GetWindow(hwnd, GW_OWNER).is_null()
                || GetWindowTextLengthW(hwnd) <= 0
            {
                return 1;
            }
            let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
            let exstyle = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if exstyle & WS_EX_TOOLWINDOW != 0
                || (style & WS_CAPTION == 0
                    && style & WS_THICKFRAME == 0
                    && exstyle & WS_EX_APPWINDOW == 0)
            {
                return 1;
            }
            let mut r: RECT = std::mem::zeroed();
            if GetWindowRect(hwnd, &mut r) == 0
                || i64::from(r.right) - i64::from(r.left) < 160
                || i64::from(r.bottom) - i64::from(r.top) < 100
            {
                return 1;
            }
            search.count = search.count.saturating_add(1);
            search.first = hwnd;
        }
        1
    }
    fn candidate(pid: u32) -> Option<(HWND, RECT)> {
        let mut search = Search {
            pid,
            first: std::ptr::null_mut(),
            count: 0,
        };
        unsafe {
            if EnumWindows(Some(collect), (&mut search as *mut Search) as LPARAM) == 0
                || search.count != 1
            {
                return None;
            }
            let mut rect: RECT = std::mem::zeroed();
            if GetWindowRect(search.first, &mut rect) == 0 {
                return None;
            }
            Some((search.first, rect))
        }
    }
    fn place(process: OwnedHandle, pid: u32, target: super::PlacementTarget, baseline: u32) {
        if pid == 0 {
            return;
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut previous = None;
        while Instant::now() < deadline {
            // Do not compete with subsequent user interaction or placement.
            if last_input() != Some(baseline) {
                return;
            }
            if unsafe { WaitForSingleObject(process.as_raw_handle(), 0) } != WAIT_TIMEOUT {
                return;
            }
            if target_at(target.point).as_ref() != Some(&target) {
                return;
            }
            if let Some((hwnd, rect)) = candidate(pid) {
                let key = (hwnd, rect.left, rect.top, rect.right, rect.bottom);
                if previous == Some(key) {
                    unsafe {
                        // Confirm the same HWND/PID and monitor immediately
                        // before issuing a non-activating move request.
                        if WaitForSingleObject(process.as_raw_handle(), 0) != WAIT_TIMEOUT
                            || crate::foreground::window_pid(hwnd as isize) != Some(pid)
                        {
                            return;
                        }
                        if MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL) as isize == target.handle
                        {
                            return;
                        }
                        let [left, top, right, bottom] = target.work;
                        let width = i64::from(right) - i64::from(left);
                        let height = i64::from(bottom) - i64::from(top);
                        let w = i64::from(rect.right) - i64::from(rect.left);
                        let h = i64::from(rect.bottom) - i64::from(rect.top);
                        if let Some((x, y)) = super::move_origin(left, top, width, height, w, h) {
                            if last_input() != Some(baseline)
                                || candidate(pid)
                                    .map(|(h, r)| (h, r.left, r.top, r.right, r.bottom))
                                    != Some(key)
                                || WaitForSingleObject(process.as_raw_handle(), 0) != WAIT_TIMEOUT
                                || crate::foreground::window_pid(hwnd as isize) != Some(pid)
                                || target_at(target.point).as_ref() != Some(&target)
                            {
                                return;
                            }
                            let _ = SetWindowPos(
                                hwnd,
                                std::ptr::null_mut(),
                                x,
                                y,
                                0,
                                0,
                                SWP_NOSIZE
                                    | SWP_NOZORDER
                                    | SWP_NOACTIVATE
                                    | SWP_NOOWNERZORDER
                                    | SWP_ASYNCWINDOWPOS,
                            );
                        }
                    }
                    return;
                }
                previous = Some(key);
            } else {
                previous = None;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}
/// Snapshot the actual native monitor before process creation. A handle or
/// coordinate alone can be reused after a display reconfiguration.
#[cfg(any(windows, test))]
#[derive(Clone, Debug, PartialEq, Eq)]
struct PlacementTarget {
    point: (i32, i32),
    handle: isize,
    device: [u16; 32],
    bounds: [i32; 4],
    work: [i32; 4],
}
#[cfg(any(windows, test))]
fn move_origin(
    left: i32,
    top: i32,
    width: i64,
    height: i64,
    window_width: i64,
    window_height: i64,
) -> Option<(i32, i32)> {
    if width <= 0 || height <= 0 || window_width <= 0 || window_height <= 0 {
        return None;
    }
    let x = i64::from(left) + (width - window_width).clamp(0, 48);
    let y = i64::from(top) + (height - window_height).clamp(0, 48);
    Some((i32::try_from(x).ok()?, i32::try_from(y).ok()?))
}
#[cfg(test)]
mod placement_tests {
    use super::*;
    #[test]
    fn target_identity_includes_work_area_and_display_device() {
        let target = PlacementTarget {
            point: (-1800, 40),
            handle: 10,
            device: [0; 32],
            bounds: [-1920, 0, 0, 1080],
            work: [-1920, 0, 0, 1040],
        };
        let mut next = target.clone();
        assert_eq!(next, target);
        next.device[0] = 1;
        assert_ne!(next, target);
        next = target.clone();
        next.work[3] = 1000;
        assert_ne!(next, target);
        next = target.clone();
        next.handle = 11;
        assert_ne!(next, target);
        next = target.clone();
        next.bounds[2] = 100;
        assert_ne!(next, target);
    }
    #[test]
    fn moving_a_new_window_does_not_resize_or_overflow_the_origin() {
        assert_eq!(
            move_origin(-1920, -100, 1920, 1040, 800, 600),
            Some((-1872, -52))
        );
        assert_eq!(move_origin(100, 50, 400, 300, 390, 299), Some((110, 51)));
        assert_eq!(move_origin(100, 50, 400, 300, 800, 600), Some((100, 50)));
        assert_eq!(move_origin(0, 0, 0, 300, 1, 1), None);
        assert_eq!(move_origin(i32::MAX, 0, 200, 200, 10, 10), None);
    }
}
