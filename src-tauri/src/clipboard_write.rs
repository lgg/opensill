//! Serialize explicit writes within OpenSill. The capture worker never calls this module.
use std::{sync::Mutex,time::Duration};
static WRITER:Mutex<()>=Mutex::new(());
pub fn text(text:String)->Result<(),String>{
    if text.len()>512*1024{return Err("Text exceeds clipboard write limit".into());}
    let _guard=WRITER.lock().map_err(|_|"Clipboard writer unavailable")?;
    let mut last=String::new();
    for delay in [0,30,80]{
        if delay>0{std::thread::sleep(Duration::from_millis(delay));}
        match arboard::Clipboard::new().and_then(|mut c|c.set_text(text.clone())){
            Ok(())=>return Ok(()),
            Err(e)=>last=e.to_string(),
        }
    }
    Err(format!("Clipboard write failed: {last}"))
}
pub fn bundle(value:crate::clipboard_formats::Bundle,owner:isize)->Result<(),String>{
    let _guard=WRITER.lock().map_err(|_|"Clipboard writer unavailable")?;
    crate::clipboard_formats::restore(value,owner)
}
pub fn native_history(id:&str)->Result<(),String>{
    let _guard=WRITER.lock().map_err(|_|"Clipboard writer unavailable")?;
    crate::system_clipboard::restore(id)
}
