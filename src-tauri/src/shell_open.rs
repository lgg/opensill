//! Open a validated URL/folder/document with the Windows user's association.
//! SEE_MASK_HMONITOR passes a native destination hint without forcing a
//! browser executable, bypassing a browser picker, or moving an existing
//! Explorer/browser window. The association handler may ignore this hint.
//! https://learn.microsoft.com/windows/win32/api/shellapi/ns-shellapi-shellexecuteinfow
use std::{ffi::OsString,path::PathBuf};
enum Target{
    Url(String),
    Folder(PathBuf),
    Document{path:PathBuf,reviewed:PathBuf},
}
impl Target{
    fn checked(self)->Result<OsString,String>{
        match self{
            Self::Url(value)=>Ok(opensill_core::safe_http_url(&value)?.into()),
            Self::Folder(path)=>{
                if !crate::local_path::existing(&path)||!path.is_dir(){return Err("Local directory is unavailable".into());}
                Ok(path.into_os_string())
            }
            Self::Document{path,reviewed}=>{
                if crate::files::checked_document(&path)?!=reviewed{return Err("Document target changed; retry".into());}
                Ok(path.into_os_string())
            }
        }
    }
}
pub fn url(value:String,position:Option<(i32,i32)>)->Result<(),String>{dispatch(Target::Url(value),position)}
pub fn folder(path:PathBuf,position:Option<(i32,i32)>)->Result<(),String>{dispatch(Target::Folder(path),position)}
pub fn document(path:PathBuf,reviewed:PathBuf,position:Option<(i32,i32)>)->Result<(),String>{dispatch(Target::Document{path,reviewed},position)}

#[cfg(windows)]
fn dispatch(target:Target,position:Option<(i32,i32)>)->Result<(),String>{
    use std::{sync::{atomic::{AtomicUsize,Ordering},mpsc},time::Duration};
    // Shell/DDE/association handlers may block. Do not accumulate unlimited
    // detached threads or attempt to terminate an in-process COM call.
    static ACTIVE:AtomicUsize=AtomicUsize::new(0);
    struct Slot;
    impl Drop for Slot{fn drop(&mut self){ACTIVE.fetch_sub(1,Ordering::AcqRel);}}
    if ACTIVE.fetch_update(Ordering::AcqRel,Ordering::Acquire,|n|(n<2).then_some(n+1)).is_err(){
        return Err("Windows association handlers are busy; retry after they return".into());
    }
    let slot=Slot;
    let (tx,rx)=mpsc::sync_channel(1);
    std::thread::Builder::new().name("shell-association".into()).spawn(move||{
        let _slot=slot;
        // Recheck local targets on the actual launch thread, after consent.
        let result=target.checked().and_then(|value|native_open(value,position));
        let _=tx.send(result);
    }).map_err(|e|e.to_string())?;
    match rx.recv_timeout(Duration::from_secs(15)){
        Ok(result)=>result,
        Err(mpsc::RecvTimeoutError::Timeout)=>Err("Windows association did not respond; the launch may still complete. Check before retrying.".into()),
        Err(mpsc::RecvTimeoutError::Disconnected)=>Err("Windows association worker failed; check before retrying".into()),
    }
}
#[cfg(not(windows))]
fn dispatch(target:Target,_:Option<(i32,i32)>)->Result<(),String>{
    open::that_detached(target.checked()?).map_err(|e|e.to_string())
}

#[cfg(windows)]
fn native_open(value:OsString,position:Option<(i32,i32)>)->Result<(),String>{
    use std::{os::windows::ffi::OsStrExt,ptr::null};
    use windows_sys::Win32::{
        Foundation::POINT,
        Graphics::Gdi::{MonitorFromPoint,MONITOR_DEFAULTTONULL},
        System::Com::{CoInitializeEx,CoUninitialize,COINIT_APARTMENTTHREADED,COINIT_DISABLE_OLE1DDE},
        UI::{Shell::{ShellExecuteExW,SHELLEXECUTEINFOW,SHELLEXECUTEINFOW_0,SEE_MASK_HMONITOR,SEE_MASK_NOASYNC,SEE_MASK_FLAG_NO_UI},WindowsAndMessaging::SW_SHOWNORMAL},
    };
    let mut file:Vec<u16>=value.encode_wide().collect();
    if file.is_empty()||file.contains(&0){return Err("Invalid shell target".into());}
    file.push(0);
    // Shell extensions can require STA. This is a fresh, short-lived
    // thread; balance every successful initialization (including S_FALSE).
    let hr=unsafe{CoInitializeEx(null(),(COINIT_APARTMENTTHREADED|COINIT_DISABLE_OLE1DDE) as u32)};
    if hr<0{return Err(format!("Shell COM initialization failed (0x{:08x})",hr as u32));}
    struct Com;
    impl Drop for Com{fn drop(&mut self){unsafe{CoUninitialize();}}}
    let _com=Com;
    let verb=[b'o' as u16,b'p' as u16,b'e' as u16,b'n' as u16,0];
    let mut info:SHELLEXECUTEINFOW=unsafe{std::mem::zeroed()};
    info.cbSize=std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    // The calling thread has no persistent message loop. Wait for the
    // shell to acknowledge dispatch; preserve ordinary security prompts.
    info.fMask=SEE_MASK_NOASYNC|SEE_MASK_FLAG_NO_UI;
    info.lpVerb=verb.as_ptr();
    info.lpFile=file.as_ptr();
    info.nShow=SW_SHOWNORMAL;
    if let Some((x,y))=position{
        let monitor=unsafe{MonitorFromPoint(POINT{x,y},MONITOR_DEFAULTTONULL)};
        if !monitor.is_null(){info.fMask|=SEE_MASK_HMONITOR;info.Anonymous=SHELLEXECUTEINFOW_0{hMonitor:monitor};}
    }
    // No lpParameters, elevation, environment substitution or raw command
    // string. The OS association remains the sole chooser of the handler.
    if unsafe{ShellExecuteExW(&mut info)}==0{return Err(format!("Cannot open with the Windows association: {}",std::io::Error::last_os_error()));}
    Ok(())
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn url_target_only_accepts_http_and_https(){
        assert_eq!(Target::Url("https://example.org".into()).checked().unwrap(),OsString::from("https://example.org/"));
        for value in ["file:///C:/test.exe","ms-settings:","https://user@example.org","https://exam\nple.org"]{
            assert!(Target::Url(value.into()).checked().is_err(),"{value}");
        }
    }
    #[test]fn folder_and_document_targets_revalidate_without_launching(){
        let dir=tempfile::tempdir().unwrap();
        let file=dir.path().join("test.txt");std::fs::write(&file,b"fixture").unwrap();
        let reviewed=std::fs::canonicalize(&file).unwrap();
        assert_eq!(Target::Folder(dir.path().into()).checked().unwrap(),dir.path().as_os_str());
        assert!(Target::Folder(file.clone()).checked().is_err());
        assert_eq!(Target::Document{path:file.clone(),reviewed:reviewed.clone()}.checked().unwrap(),file.as_os_str());
        assert!(Target::Document{path:file.clone(),reviewed:dir.path().into()}.checked().is_err());
        std::fs::remove_file(&file).unwrap();
        assert!(Target::Document{path:file,reviewed}.checked().is_err());
    }
}
