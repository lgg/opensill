#[cfg(windows)]
pub fn executable()->String{
    use windows_sys::Win32::{UI::WindowsAndMessaging::{GetForegroundWindow,GetWindowThreadProcessId},System::Threading::{OpenProcess,QueryFullProcessImageNameW,PROCESS_QUERY_LIMITED_INFORMATION},Foundation::CloseHandle};
    unsafe{
        let window=GetForegroundWindow();if window.is_null(){return String::new();}
        let mut pid=0;GetWindowThreadProcessId(window,&mut pid);
        if pid==0||pid==std::process::id(){return String::new();}
        let process=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,0,pid);if process.is_null(){return String::new();}
        let mut buf=vec![0u16;32768];let mut len=buf.len() as u32;
        let ok=QueryFullProcessImageNameW(process,0,buf.as_mut_ptr(),&mut len);CloseHandle(process);
        if ok==0{return String::new();}
        let path=String::from_utf16_lossy(&buf[..len as usize]);
        std::path::Path::new(&path).file_name().unwrap_or_default().to_string_lossy().into()
    }
}
#[cfg(not(windows))]
pub fn executable()->String{String::new()}

#[cfg(windows)]
pub fn explorer_window()->Option<isize>{
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let w=unsafe{GetForegroundWindow()};if w.is_null()||!executable().eq_ignore_ascii_case("explorer.exe"){None}else{Some(w as isize)}
}
#[cfg(not(windows))]
pub fn explorer_window()->Option<isize>{None}
