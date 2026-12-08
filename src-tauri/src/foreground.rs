#[cfg(windows)]
pub fn executable() -> String {
    let w = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    window_executable(w as isize)
}
#[cfg(windows)]
pub fn window_executable(handle: isize) -> String {
    use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::GetWindowThreadProcessId};
    unsafe {
        let window = handle as HWND;
        if window.is_null() {
            return String::new();
        }
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        if pid == 0 || pid == std::process::id() {
            return String::new();
        }
        process_executable(pid)
    }
}
#[cfg(windows)]
pub fn process_executable(pid: u32) -> String {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
        },
    };
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return String::new();
        }
        let mut buf = vec![0u16; 32768];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok == 0 {
            return String::new();
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        std::path::Path::new(&path)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into()
    }
}
#[cfg(not(windows))]
pub fn executable() -> String {
    String::new()
}
#[cfg(not(windows))]
pub fn window_executable(_: isize) -> String {
    String::new()
}

#[cfg(windows)]
pub fn explorer_window() -> Option<isize> {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let w = unsafe { GetForegroundWindow() };
    if w.is_null() || !executable().eq_ignore_ascii_case("explorer.exe") {
        None
    } else {
        Some(w as isize)
    }
}
#[cfg(not(windows))]
pub fn explorer_window() -> Option<isize> {
    None
}

#[cfg(windows)]
pub fn target() -> Option<isize> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };
    let w = unsafe { GetForegroundWindow() };
    if w.is_null() {
        return None;
    }
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(w, &mut pid) };
    if pid == 0 || pid == std::process::id() {
        None
    } else {
        Some(w as isize)
    }
}
#[cfg(not(windows))]
pub fn target() -> Option<isize> {
    None
}
#[cfg(windows)]
pub fn restore_target(target: isize) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, IsWindow, SetForegroundWindow,
    };
    let w = target as windows_sys::Win32::Foundation::HWND;
    unsafe {
        if IsWindow(w) == 0 {
            return false;
        }
        let active = GetForegroundWindow();
        if active == w {
            return true;
        }
        // Never steal focus from an unrelated app after the confirmation dialog.
        let mut pid = 0;
        windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(active, &mut pid);
        if pid != std::process::id() {
            return false;
        }
        if SetForegroundWindow(w) == 0 {
            return false;
        }
        GetForegroundWindow() == w
    }
}
#[cfg(not(windows))]
pub fn restore_target(_: isize) -> bool {
    false
}

#[cfg(windows)]
pub fn window_pid(handle: isize) -> Option<u32> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, IsWindow};
    let w = handle as windows_sys::Win32::Foundation::HWND;
    let mut pid = 0;
    unsafe {
        if IsWindow(w) == 0 || GetWindowThreadProcessId(w, &mut pid) == 0 || pid == 0 {
            return None;
        }
    }
    Some(pid)
}
#[cfg(not(windows))]
pub fn window_pid(_: isize) -> Option<u32> {
    None
}
