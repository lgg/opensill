//! Existing local file policy. Reject remote drive roots, device paths and
//! alternate streams before opening. Re-check the canonical target to catch
//! junctions to network shares. This is not a filesystem sandbox or race-proof.
use std::path::{Path,PathBuf};

// Windows interprets these aliases as devices even with extensions.
fn normal_name(name:&str)->bool{
    if name.is_empty()||name.ends_with([' ','.'])||name.chars().any(|c|c.is_control()||matches!(c,':'|'<'|'>'|'"'|'|'|'?'|'*')){return false;}
    let stem=name.split('.').next().unwrap_or("").trim_end_matches(' ').to_ascii_uppercase();
    if matches!(stem.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"CONIN$"|"CONOUT$"){return false;}
    for prefix in ["COM","LPT"]{
        if let Some(suffix)=stem.strip_prefix(prefix){
            if matches!(suffix,"1"|"2"|"3"|"4"|"5"|"6"|"7"|"8"|"9"|"¹"|"²"|"³"){return false;}
        }
    }
    true
}
#[cfg(windows)]
fn drive(path:&Path,allow_verbatim:bool)->Option<u8>{
    use std::path::{Component,Prefix};
    let mut parts=path.components();
    let Component::Prefix(prefix)=parts.next()? else{return None;};
    let letter=match prefix.kind(){Prefix::Disk(c)=>c,Prefix::VerbatimDisk(c) if allow_verbatim=>c,_=>return None};
    if !matches!(parts.next(),Some(Component::RootDir)){return None;}
    if parts.any(|p|match p{Component::Normal(s)=>!s.to_str().is_some_and(normal_name),Component::ParentDir=>true,_=>false}){return None;}
    Some(letter)
}
#[cfg(windows)]
fn local_drive(letter:u8)->bool{
    use windows_sys::Win32::{Storage::FileSystem::GetDriveTypeW,System::WindowsProgramming::{DRIVE_FIXED,DRIVE_REMOVABLE,DRIVE_CDROM,DRIVE_RAMDISK}};
    let root=[u16::from(letter),b':' as u16,b'\\' as u16,0];
    matches!(unsafe{GetDriveTypeW(root.as_ptr())},DRIVE_FIXED|DRIVE_REMOVABLE|DRIVE_CDROM|DRIVE_RAMDISK)
}
/// Return the exact canonical path that passed the local-drive check.
pub fn canonical_local(path:&Path)->Result<PathBuf,String>{
    #[cfg(windows)]
    if !drive(path,false).is_some_and(local_drive){return Err("Choose an unambiguous local absolute path".into());}
    #[cfg(not(windows))]
    if !path.is_absolute(){return Err("Choose an absolute path".into());}
    let actual=std::fs::canonicalize(path).map_err(|e|e.to_string())?;
    #[cfg(windows)]
    if !drive(&actual,true).is_some_and(local_drive){return Err("Resolved path is not a local drive path".into());}
    Ok(actual)
}
pub fn existing(path:&Path)->bool{canonical_local(path).is_ok()}
pub fn checked_directory(path:&Path)->Result<PathBuf,String>{
    let actual=canonical_local(path)?;
    if !actual.is_dir(){return Err("Local directory is unavailable".into());}
    Ok(actual)
}
/// Convert a verified canonical local directory into ordinary drive syntax
/// for operations whose returned paths must also be accepted by our UI.
pub fn resolved_directory(path:&Path)->Result<PathBuf,String>{
    let canonical=checked_directory(path)?;
    #[cfg(windows)]
    let resolved={
        use std::path::{Component,Prefix};
        let mut parts=canonical.components();
        let Some(Component::Prefix(prefix))=parts.next()else{return Err("Invalid local directory prefix".into());};
        let letter=match prefix.kind(){Prefix::Disk(c)|Prefix::VerbatimDisk(c)=>c,_=>return Err("Invalid local directory prefix".into())};
        if !matches!(parts.next(),Some(Component::RootDir)){return Err("Invalid local directory root".into());}
        let mut result=PathBuf::from(format!("{}:\\",char::from(letter)));
        for component in parts{
            match component{Component::Normal(name)=>result.push(name),_=>return Err("Invalid directory component".into())}
        }
        result
    };
    #[cfg(not(windows))]
    let resolved=canonical.clone();
    if checked_directory(&resolved)?!=canonical{return Err("Resolved directory changed; retry".into());}
    Ok(resolved)
}
#[derive(Debug,PartialEq,Eq)]
pub struct ExecutableIdentity{pub target:PathBuf,pub directory:PathBuf,pub resolved_directory:PathBuf}
impl ExecutableIdentity{
    pub fn check(&self,path:&Path)->Result<(),String>{
        if &review_executable(path)?!=self{return Err("Executable or working directory changed; review again".into());}
        Ok(())
    }
}
/// The original parent can be a remote junction even when the executable's
/// canonical target is local. Check both before using it as a working directory.
/// Also reject .exe aliases to files with a different canonical extension.
pub fn review_executable(path:&Path)->Result<ExecutableIdentity,String>{
    let exe=|p:&Path|p.extension().is_some_and(|e|e.eq_ignore_ascii_case("exe"));
    if !exe(path){return Err("Choose an existing local .exe file".into());}
    let target=canonical_local(path)?;
    if !target.is_file()||!exe(&target){return Err("Executable target is not an .exe file".into());}
    let parent=path.parent().ok_or("Executable has no parent directory")?;
    let resolved_directory=checked_directory(parent)?;
    Ok(ExecutableIdentity{target,directory:parent.to_owned(),resolved_directory})
}
pub fn executable_directory(path:&Path)->Result<PathBuf,String>{Ok(review_executable(path)?.directory)}
/// Validate a destination before creating a new file. The caller must use
/// non-clobbering creation; this check does not eliminate filesystem races.
pub fn new_file(path:&Path)->bool{
    if !path.file_name().and_then(|n|n.to_str()).is_some_and(normal_name){return false;}
    #[cfg(windows)]
    if !drive(path,false).is_some_and(local_drive){return false;}
    path.parent().is_some_and(|p|existing(p)&&p.is_dir())
}
#[cfg(test)]
mod name_tests{
    use super::*;
    #[test]fn rejects_aliases_and_ambiguous_names(){
        for n in ["NUL.txt","con","AUX .json","COM1.log","LPT²","CONIN$","a.txt:stream","report.","report ","a?b","a\0b"]{assert!(!normal_name(n),"{n}");}
        for n in ["COM10.txt","normal.json","отчёт.json","conifer.txt"]{assert!(normal_name(n),"{n}");}
    }
    #[test]fn executable_directory_requires_file_and_valid_extension(){
        let dir=tempfile::tempdir().unwrap();
        let executable=dir.path().join("test.EXE");std::fs::write(&executable,b"test").unwrap();
        assert_eq!(executable_directory(&executable).unwrap(),dir.path());
        assert!(executable_directory(&dir.path().join("missing.exe")).is_err());
        let folder=dir.path().join("folder.exe");std::fs::create_dir(&folder).unwrap();
        assert!(executable_directory(&folder).is_err());
        let document=dir.path().join("file.txt");std::fs::write(&document,b"test").unwrap();
        assert!(executable_directory(&document).is_err());
    }
    #[cfg(unix)]
    #[test]fn executable_alias_to_document_is_rejected(){
        let dir=tempfile::tempdir().unwrap();let target=dir.path().join("data.txt");
        std::fs::write(&target,b"data").unwrap();let alias=dir.path().join("alias.exe");
        std::os::unix::fs::symlink(&target,&alias).unwrap();
        assert!(executable_directory(&alias).is_err());
    }
    #[test]fn new_destination_does_not_need_to_exist(){
        let dir=tempfile::tempdir().unwrap();
        assert!(new_file(&dir.path().join("export.json")));
        assert!(!new_file(&dir.path().join("NUL.json")));
        assert!(!new_file(&dir.path().join("missing").join("export.json")));
    }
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

#[cfg(test)]
mod review_tests{
    use super::*;
    #[test]fn checked_directory_and_executable_reject_removed_or_changed_targets(){
        let dir=tempfile::tempdir().unwrap();
        let file=dir.path().join("test.exe");std::fs::write(&file,b"fixture").unwrap();
        let checked=review_executable(&file).unwrap();
        assert_eq!(checked.target,canonical_local(&file).unwrap());
        assert_eq!(checked.resolved_directory,checked_directory(dir.path()).unwrap());
        assert!(checked.check(&file).is_ok());
        assert!(checked_directory(&file).is_err());
        let other=dir.path().join("other.exe");std::fs::write(&other,b"fixture").unwrap();
        assert!(checked.check(&other).is_err());
        std::fs::remove_file(&file).unwrap();assert!(checked.check(&file).is_err());
    }
    #[cfg(unix)]
    #[test]fn approval_does_not_authorize_retargeted_executable_or_directory_alias(){
        use std::os::unix::fs::symlink;
        let dir=tempfile::tempdir().unwrap();let first=dir.path().join("first");let second=dir.path().join("second");
        std::fs::create_dir(&first).unwrap();std::fs::create_dir(&second).unwrap();
        for folder in [&first,&second]{std::fs::write(folder.join("tool.exe"),b"fixture").unwrap();}
        let alias=dir.path().join("alias");symlink(&first,&alias).unwrap();
        let path=alias.join("tool.exe");let reviewed=review_executable(&path).unwrap();
        let directory=checked_directory(&alias).unwrap();
        std::fs::remove_file(&alias).unwrap();symlink(&second,&alias).unwrap();
        assert_ne!(checked_directory(&alias).unwrap(),directory);
        assert!(reviewed.check(&path).is_err());
    }
}

#[cfg(test)]
mod resolved_directory_tests{
    use super::*;
    #[test]fn resolved_directory_is_an_ordinary_local_path_to_the_reviewed_target(){
        let dir=tempfile::tempdir().unwrap();
        let resolved=resolved_directory(dir.path()).unwrap();
        assert_eq!(canonical_local(&resolved).unwrap(),checked_directory(dir.path()).unwrap());
        assert!(new_file(&resolved.join("output.png")));
        #[cfg(windows)]
        assert!(drive(&resolved,false).is_some());
    }
}
