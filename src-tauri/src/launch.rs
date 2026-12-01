//! Explicit process launches with a monitor-specific initial-position hint.
//! Windows may ignore the hint for existing instances or apps that choose
//! their own placement. Never move an unrelated window to emulate success.
//! STARTUPINFO: https://learn.microsoft.com/windows/win32/api/processthreadsapi/ns-processthreadsapi-startupinfow
use std::path::Path;
use opensill_core::Rect;

fn origin(work:Rect)->Option<(i32,i32)>{
    if work.width==0||work.height==0{return None;}
    Some((work.x.checked_add((work.width/8).min(48) as i32)?,
        work.y.checked_add((work.height/8).min(48) as i32)?))
}

pub fn position(app:&tauri::AppHandle,monitor:Option<tauri::window::Monitor>)->Option<(i32,i32)>{
    let monitor=monitor.and_then(|m|{
        let p=m.position();let s=m.size();
        app.monitor_from_point(f64::from(p.x)+f64::from(s.width)/2.,
            f64::from(p.y)+f64::from(s.height)/2.).ok().flatten()
    }).or_else(||crate::utility::anchor(app,None))?;
    let a=monitor.work_area();
    origin(Rect{x:a.position.x,y:a.position.y,width:a.size.width,height:a.size.height})
}

pub fn powershell(cwd:Option<&Path>,args:&[&str],position:Option<(i32,i32)>)->Result<(),String>{
    let root=std::env::var_os("SystemRoot").ok_or("SystemRoot unavailable")?;
    let exe=std::path::PathBuf::from(root).join("System32/WindowsPowerShell/v1.0/powershell.exe");
    spawn(&exe,cwd,args,true,position)
}

// Quote an argument using the Windows CRT/CommandLineToArgvW convention.
// Backslashes preceding a quote or the closing delimiter must be doubled.
// Work on UTF-16 to preserve native paths without lossy conversion.
#[cfg(any(windows,test))]
fn quote(arg:&[u16],out:&mut Vec<u16>){
    let slash=b'\\' as u16;let double=b'"' as u16;
    out.push(double);
    let mut pending=0;
    for &c in arg{
        if c==slash{pending+=1;continue;}
        let count=if c==double{pending*2+1}else{pending};
        out.extend(std::iter::repeat(slash).take(count));
        out.push(c);pending=0;
    }
    out.extend(std::iter::repeat(slash).take(pending*2));
    out.push(double);
}
#[cfg(any(windows,test))]
fn command_line(exe:&[u16],args:&[&str])->Result<Vec<u16>,String>{
    if exe.is_empty()||exe.contains(&0)||exe.contains(&(b'"' as u16)){
        return Err("Invalid executable name".into());
    }
    let mut out=Vec::new();quote(exe,&mut out);
    for arg in args{
        if arg.contains('\0'){return Err("Argument contains NUL".into());}
        out.push(b' ' as u16);
        let units:Vec<_>=arg.encode_utf16().collect();
        if units.is_empty()||units.iter().any(|&u|matches!(u,9|32|34)){quote(&units,&mut out);}
        else{out.extend_from_slice(&units);}
        if out.len()>=32767{return Err("Windows command line too long".into());}
    }
    if out.len()>=32767{return Err("Windows command line too long".into());}
    out.push(0);Ok(out)
}

#[cfg(windows)]
pub fn spawn(exe:&Path,cwd:Option<&Path>,args:&[&str],console:bool,position:Option<(i32,i32)>)->Result<(),String>{
    use std::{os::windows::ffi::OsStrExt,ptr::null};
    use windows_sys::Win32::{Foundation::CloseHandle,System::Threading::{
        CreateProcessW,CREATE_NEW_CONSOLE,STARTF_USEPOSITION,STARTUPINFOW,PROCESS_INFORMATION}};
    if !exe.is_absolute(){return Err("Executable must be an absolute path".into());}
    let mut application:Vec<u16>=exe.as_os_str().encode_wide().collect();
    let mut line=command_line(&application,args)?;
    application.push(0);
    let directory=match cwd{
        Some(p)=>{
            let mut value:Vec<u16>=p.as_os_str().encode_wide().collect();
            if value.contains(&0){return Err("Directory contains NUL".into());}
            value.push(0);Some(value)
        }
        None=>None,
    };
    let mut startup:STARTUPINFOW=unsafe{std::mem::zeroed()};
    startup.cb=std::mem::size_of::<STARTUPINFOW>() as u32;
    if let Some((x,y))=position{
        startup.dwFlags=STARTF_USEPOSITION;
        startup.dwX=x as u32;startup.dwY=y as u32;
    }
    let mut process:PROCESS_INFORMATION=unsafe{std::mem::zeroed()};
    let flags=if console{CREATE_NEW_CONSOLE}else{0};
    // Explicit executable, mutable command line, no inherited handles and
    // no shell. Close both handles immediately; the child owns its lifetime.
    let ok=unsafe{CreateProcessW(application.as_ptr(),line.as_mut_ptr(),null(),null(),0,
        flags,null(),directory.as_ref().map_or(null(),|p|p.as_ptr()),&startup,&mut process)};
    if ok==0{return Err(std::io::Error::last_os_error().to_string());}
    unsafe{CloseHandle(process.hThread);CloseHandle(process.hProcess);}
    Ok(())
}
#[cfg(not(windows))]
pub fn spawn(_: &Path,_:Option<&Path>,_:&[&str],_:bool,_:Option<(i32,i32)>)->Result<(),String>{
    Err("Windows adapter only".into())
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn placement_uses_physical_work_area_including_negative_coordinates(){
        assert_eq!(origin(Rect{x:-1920,y:-1080,width:1920,height:1040}),Some((-1872,-1032)));
        assert_eq!(origin(Rect{x:0,y:0,width:16,height:8}),Some((2,1)));
        assert_eq!(origin(Rect{x:0,y:0,width:0,height:800}),None);
        assert_eq!(origin(Rect{x:i32::MAX,y:0,width:100,height:800}),None);
    }
    #[test]fn quotes_empty_unicode_quotes_and_trailing_backslashes(){
        let exe:Vec<_>=r"C:\Program Files\tool.exe".encode_utf16().collect();
        let line=command_line(&exe,&["", "Привет",r#"a"b"#,r"C:\my folder\", "-EncodedCommand", "YWJj"]).unwrap();
        assert_eq!(line.last(),Some(&0));
        assert_eq!(String::from_utf16(&line[..line.len()-1]).unwrap(),
            r#""C:\Program Files\tool.exe" "" Привет "a\"b" "C:\my folder\\" -EncodedCommand YWJj"#);
        assert!(command_line(&exe,&["a\0b"]).is_err());
        assert!(command_line(&exe,&[&"a".repeat(32767)]).is_err());
    }
}
