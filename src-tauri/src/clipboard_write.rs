//! Explicit writes are isolated from capture. The native writer owns a message-only
//! window on a dedicated message-loop thread, so another clipboard application can
//! replace its fully rendered content without waiting for our pipe reader.
use crate::clipboard_formats::{Bundle,MAX_PAYLOAD};
use std::sync::Mutex;
static WRITER:Mutex<Writer>=Mutex::new(Writer::new());
struct Writer{
    #[cfg(windows)]
    client:Option<crate::worker_ipc::Client<Bundle,Result<(),String>>>,
}
impl Writer{
    const fn new()->Self{Self{#[cfg(windows)]client:None}}
    fn write(&mut self,value:Bundle)->Result<(),String>{
        value.validate()?;
        #[cfg(windows)]{
            use crate::worker_ipc::{Client,TransportError};
            let client=self.client.get_or_insert_with(Client::default);
            client.request("--opensill-clipboard-writer",value,MAX_PAYLOAD+4096,4096,std::time::Duration::from_secs(3))
                .map_err(|e|match e{
                    TransportError::Timeout=>"Clipboard write timed out; contents may have changed. Check before retrying.",
                    TransportError::Unavailable|TransportError::Cancelled=>"Clipboard writer unavailable; retry.",
                }.to_string())?
        }
        #[cfg(not(windows))]{let _=value;Err("Windows adapter only".into())}
    }
}
pub fn text(text:String)->Result<(),String>{
    if text.len()>opensill_core::MAX_COPY_TEXT||text.contains('\0'){return Err("Invalid or oversized clipboard text".into());}
    bundle(Bundle::text(&text))
}
pub fn bundle(value:Bundle)->Result<(),String>{
    let mut writer=WRITER.try_lock().map_err(|_|"Another clipboard write is running; retry")?;
    writer.write(value)
}
pub fn native_history(id:&str)->Result<(),String>{
    if id.is_empty()||id.len()>1024{return Err("Invalid Windows history item".into());}
    let _guard=WRITER.try_lock().map_err(|_|"Another clipboard write is running; retry")?;
    crate::winrt_worker::Worker::default().restore(id)
}
#[cfg(windows)]
pub fn serve()->std::io::Result<()>{
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let(tx,rx)=std::sync::mpsc::sync_channel::<Option<isize>>(1);
    std::thread::spawn(move||{
        let class:Vec<u16>="STATIC".encode_utf16().chain(Some(0)).collect();
        unsafe{
            let hwnd=CreateWindowExW(0,class.as_ptr(),std::ptr::null(),0,0,0,0,0,HWND_MESSAGE,std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null());
            if hwnd.is_null(){let _=tx.send(None);return;}
            if tx.send(Some(hwnd as isize)).is_err(){DestroyWindow(hwnd);return;}
            let mut msg:MSG=std::mem::zeroed();
            while GetMessageW(&mut msg,std::ptr::null_mut(),0,0)>0{TranslateMessage(&msg);DispatchMessageW(&msg);}
            DestroyWindow(hwnd);
        }
    });
    let owner=rx.recv_timeout(std::time::Duration::from_secs(2)).ok().flatten().ok_or_else(crate::worker_ipc::invalid)?;
    crate::worker_ipc::serve(MAX_PAYLOAD+4096,4096,|value:Bundle|{
        Ok(crate::clipboard_formats::restore(value,owner))
    })
}
#[cfg(not(windows))]
pub fn serve()->std::io::Result<()>{Err(std::io::Error::new(std::io::ErrorKind::Unsupported,"Windows adapter only"))}
#[cfg(test)]
mod tests{
    #[test]fn rejects_nul_before_native_write(){assert!(super::text("a\0b".into()).is_err());}
}
