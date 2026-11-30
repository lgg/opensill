//! Existing local file policy. Reject remote drive roots, device paths and
//! alternate streams before opening. Re-check the canonical target to catch
//! junctions to network shares. This is not a filesystem sandbox or race-proof.
use std::path::Path;
#[cfg(windows)]
fn drive(path:&Path,allow_verbatim:bool)->Option<u8>{
    use std::path::{Component,Prefix};
    let mut parts=path.components();
    let Component::Prefix(prefix)=parts.next()? else{return None;};
    let letter=match prefix.kind(){Prefix::Disk(c)=>c,Prefix::VerbatimDisk(c) if allow_verbatim=>c,_=>return None};
    if !matches!(parts.next(),Some(Component::RootDir)){return None;}
    if parts.any(|p|matches!(p,Component::Normal(s) if s.to_string_lossy().contains(':')||s.to_string_lossy().chars().any(char::is_control))){return None;}
    Some(letter)
}
#[cfg(windows)]
fn local_drive(letter:u8)->bool{
    use windows_sys::Win32::{Storage::FileSystem::GetDriveTypeW,System::WindowsProgramming::{DRIVE_FIXED,DRIVE_REMOVABLE,DRIVE_CDROM,DRIVE_RAMDISK}};
    let root=[u16::from(letter),b':' as u16,b'\\' as u16,0];
    matches!(unsafe{GetDriveTypeW(root.as_ptr())},DRIVE_FIXED|DRIVE_REMOVABLE|DRIVE_CDROM|DRIVE_RAMDISK)
}
pub fn existing(path:&Path)->bool{
    #[cfg(windows)]{
        if !drive(path,false).is_some_and(local_drive){return false;}
        std::fs::canonicalize(path).ok().and_then(|p|drive(&p,true)).is_some_and(local_drive)
    }
    #[cfg(not(windows))]{path.is_absolute()&&path.exists()}
}
#[cfg(all(test,windows))]
mod tests{
    use super::*;
    #[test]fn rejects_remote_and_device_syntax(){
        for value in [r"\\server\share\a",r"//server/share/a",r"\\.\C:\a",r"\\?\UNC\server\share\a",r"C:relative",r"C:\a.txt:stream",r"\\?\C:\a"]{
            assert!(drive(Path::new(value),false).is_none(),"{value}");
        }
        assert_eq!(drive(Path::new(r"C:\a.txt"),false),Some(b'C'));
        assert_eq!(drive(Path::new(r"\\?\C:\a.txt"),true),Some(b'C'));
    }
}
