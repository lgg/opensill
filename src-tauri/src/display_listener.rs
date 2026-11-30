//! Hidden top-level window receives Windows topology/power broadcasts, unlike HWND_MESSAGE.
use std::sync::mpsc::{self,Receiver};
pub fn start()->Receiver<()>{
    let(tx,rx)=mpsc::sync_channel(1);
    #[cfg(windows)]
    std::thread::spawn(move||{
        use windows_sys::Win32::{Foundation::{HWND,WPARAM,LPARAM,LRESULT},UI::{Shell::{SetWindowSubclass,RemoveWindowSubclass,DefSubclassProc},WindowsAndMessaging::*}};
        const ID:usize=0x4f54;
        unsafe extern "system" fn notify(hwnd:HWND,msg:u32,w:WPARAM,l:LPARAM,_id:usize,data:usize)->LRESULT{
            if matches!(msg,WM_DISPLAYCHANGE|WM_SETTINGCHANGE|WM_DEVICECHANGE|WM_POWERBROADCAST|WM_DPICHANGED){
                let sender=unsafe{&*(data as *const mpsc::SyncSender<()>)};
                let _=sender.try_send(());
            }
            unsafe{DefSubclassProc(hwnd,msg,w,l)}
        }
        let class:Vec<u16>="STATIC".encode_utf16().chain(Some(0)).collect();
        unsafe{
            let window=CreateWindowExW(WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE,class.as_ptr(),std::ptr::null(),WS_POPUP,0,0,0,0,std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null());
            if window.is_null(){return;}
            // Sender lives on this thread until the subclass is removed.
            if SetWindowSubclass(window,Some(notify),ID,&tx as *const _ as usize)==0{DestroyWindow(window);return;}
            let mut msg:MSG=std::mem::zeroed();
            while GetMessageW(&mut msg,std::ptr::null_mut(),0,0)>0{TranslateMessage(&msg);DispatchMessageW(&msg);}
            RemoveWindowSubclass(window,Some(notify),ID);DestroyWindow(window);
        }
    });
    #[cfg(not(windows))]
    drop(tx);
    rx
}
