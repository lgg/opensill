//! Existing local file policy. Reject remote drive roots, device paths and
//! alternate streams before opening. Re-check the canonical target to catch
//! junctions to network shares. This is not a filesystem sandbox or race-proof.
use std::path::{Path, PathBuf};

// Windows interprets these aliases as devices even with extensions.
fn normal_name(name: &str) -> bool {
    if name.is_empty()
        || name.ends_with([' ', '.'])
        || name
            .chars()
            .any(|c| c.is_control() || matches!(c, ':' | '<' | '>' | '"' | '|' | '?' | '*'))
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return false;
    }
    for prefix in ["COM", "LPT"] {
        if let Some(suffix) = stem.strip_prefix(prefix) {
            if matches!(
                suffix,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            ) {
                return false;
            }
        }
    }
    true
}
#[cfg(windows)]
fn drive(path: &Path, allow_verbatim: bool) -> Option<u8> {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    let Component::Prefix(prefix) = parts.next()? else {
        return None;
    };
    let letter = match prefix.kind() {
        Prefix::Disk(c) => c,
        Prefix::VerbatimDisk(c) if allow_verbatim => c,
        _ => return None,
    };
    if !matches!(parts.next(), Some(Component::RootDir)) {
        return None;
    }
    if parts.any(|p| match p {
        Component::Normal(s) => !s.to_str().is_some_and(normal_name),
        Component::ParentDir => true,
        _ => false,
    }) {
        return None;
    }
    Some(letter)
}
#[cfg(windows)]
fn local_drive(letter: u8) -> bool {
    use windows_sys::Win32::{
        Storage::FileSystem::GetDriveTypeW,
        System::WindowsProgramming::{DRIVE_CDROM, DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE},
    };
    let root = [u16::from(letter), b':' as u16, b'\\' as u16, 0];
    matches!(
        unsafe { GetDriveTypeW(root.as_ptr()) },
        DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_CDROM | DRIVE_RAMDISK
    )
}
/// Return the exact canonical path that passed the local-drive check.
pub fn canonical_local(path: &Path) -> Result<PathBuf, String> {
    #[cfg(windows)]
    if !drive(path, false).is_some_and(local_drive) {
        return Err("Choose an unambiguous local absolute path".into());
    }
    #[cfg(not(windows))]
    if !path.is_absolute() {
        return Err("Choose an absolute path".into());
    }
    let actual = std::fs::canonicalize(path).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    if !drive(&actual, true).is_some_and(local_drive) {
        return Err("Resolved path is not a local drive path".into());
    }
    Ok(actual)
}
pub fn existing(path: &Path) -> bool {
    canonical_local(path).is_ok()
}
pub fn checked_directory(path: &Path) -> Result<PathBuf, String> {
    let actual = canonical_local(path)?;
    if !actual.is_dir() {
        return Err("Local directory is unavailable".into());
    }
    Ok(actual)
}
/// Convert a verified canonical local path into ordinary drive syntax for
/// WinRT/Shell APIs that may not accept the verbatim prefix.
fn ordinary_path(canonical: &Path) -> Result<PathBuf, String> {
    #[cfg(windows)]
    let resolved = {
        use std::path::{Component, Prefix};
        let mut parts = canonical.components();
        let Some(Component::Prefix(prefix)) = parts.next() else {
            return Err("Invalid local directory prefix".into());
        };
        let letter = match prefix.kind() {
            Prefix::Disk(c) | Prefix::VerbatimDisk(c) => c,
            _ => return Err("Invalid local directory prefix".into()),
        };
        if !matches!(parts.next(), Some(Component::RootDir)) {
            return Err("Invalid local directory root".into());
        }
        let mut result = PathBuf::from(format!("{}:\\", char::from(letter)));
        for component in parts {
            match component {
                Component::Normal(name) => result.push(name),
                _ => return Err("Invalid directory component".into()),
            }
        }
        result
    };
    #[cfg(not(windows))]
    let resolved = canonical.to_owned();
    Ok(resolved)
}
pub fn resolved_directory(path: &Path) -> Result<PathBuf, String> {
    let canonical = checked_directory(path)?;
    let resolved = ordinary_path(&canonical)?;
    if checked_directory(&resolved)? != canonical {
        return Err("Resolved directory changed; retry".into());
    }
    Ok(resolved)
}
/// The ordinary path must resolve to the same existing regular file as the
/// reviewed alias. This reduces junction retargeting exposure but is not
/// an atomic filesystem lock against concurrent changes.
pub fn resolved_file(path: &Path) -> Result<PathBuf, String> {
    let canonical = canonical_local(path)?;
    if !canonical.is_file() {
        return Err("Local file is unavailable".into());
    }
    let resolved = ordinary_path(&canonical)?;
    if canonical_local(&resolved)? != canonical || !resolved.is_file() {
        return Err("Resolved file changed; retry".into());
    }
    Ok(resolved)
}
#[derive(Debug, PartialEq, Eq)]
pub struct ExecutableIdentity {
    pub target: PathBuf,
    pub directory: PathBuf,
    pub resolved_directory: PathBuf,
}
impl ExecutableIdentity {
    pub fn check(&self, path: &Path) -> Result<(), String> {
        if &review_executable(path)? != self {
            return Err("Executable or working directory changed; review again".into());
        }
        Ok(())
    }
}
/// The original parent can be a remote junction even when the executable's
/// canonical target is local. Check both before using it as a working directory.
/// Also reject .exe aliases to files with a different canonical extension.
pub fn review_executable(path: &Path) -> Result<ExecutableIdentity, String> {
    let exe = |p: &Path| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    if !exe(path) {
        return Err("Choose an existing local .exe file".into());
    }
    let target = canonical_local(path)?;
    if !target.is_file() || !exe(&target) {
        return Err("Executable target is not an .exe file".into());
    }
    let parent = path.parent().ok_or("Executable has no parent directory")?;
    let resolved_directory = checked_directory(parent)?;
    Ok(ExecutableIdentity {
        target,
        directory: parent.to_owned(),
        resolved_directory,
    })
}
pub fn executable_directory(path: &Path) -> Result<PathBuf, String> {
    Ok(review_executable(path)?.directory)
}

/// Explicit modal approval also identifies the executable bytes, not just
/// its name. This catches ordinary updates/replacements while the dialog
/// is open; it is not signing, malware detection or a race-proof sandbox.
/// Keep the ordinary quick-launch path inexpensive.
#[derive(Debug, PartialEq, Eq)]
pub struct ExecutableApproval {
    pub identity: ExecutableIdentity,
    digest: [u8; 32],
}
const MAX_REVIEWED_EXE: u64 = 512 * 1024 * 1024;
fn hash_executable(path: &Path) -> Result<[u8; 32], String> {
    hash_executable_limited(path, MAX_REVIEWED_EXE)
}
fn hash_executable_limited(path: &Path, limit: u64) -> Result<[u8; 32], String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut file =
        std::fs::File::open(path).map_err(|e| format!("Read reviewed executable: {e}"))?;
    let before = file.metadata().map_err(|e| e.to_string())?;
    if !before.is_file() || before.len() > limit {
        return Err("Reviewed executable exceeds 512 MiB or is not a regular file".into());
    }
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut bytes = 0u64;
    loop {
        let n = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        if bytes > limit {
            return Err("Reviewed executable exceeds 512 MiB".into());
        }
        hash.update(&buffer[..n]);
    }
    let after = file.metadata().map_err(|e| e.to_string())?;
    if bytes != before.len()
        || after.len() != before.len()
        || after.modified().ok() != before.modified().ok()
    {
        return Err("Executable changed during review; retry".into());
    }
    Ok(hash.finalize().into())
}
impl ExecutableApproval {
    pub fn check(&self, path: &Path) -> Result<(), String> {
        self.identity.check(path)?;
        if hash_executable(&self.identity.target)? != self.digest {
            return Err("Executable contents changed; review again".into());
        }
        self.identity.check(path)
    }
}
pub fn approve_executable(path: &Path) -> Result<ExecutableApproval, String> {
    let identity = review_executable(path)?;
    let digest = hash_executable(&identity.target)?;
    identity.check(path)?;
    Ok(ExecutableApproval { identity, digest })
}
/// Validate a destination before creating a new file. The caller must use
/// non-clobbering creation; this check does not eliminate filesystem races.
pub fn new_file(path: &Path) -> bool {
    if !path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(normal_name)
    {
        return false;
    }
    #[cfg(windows)]
    if !drive(path, false).is_some_and(local_drive) {
        return false;
    }
    path.parent().is_some_and(|p| existing(p) && p.is_dir())
}
#[cfg(test)]
mod name_tests {
    use super::*;
    #[test]
    fn rejects_aliases_and_ambiguous_names() {
        for n in [
            "NUL.txt",
            "con",
            "AUX .json",
            "COM1.log",
            "LPT²",
            "CONIN$",
            "a.txt:stream",
            "report.",
            "report ",
            "a?b",
            "a\0b",
        ] {
            assert!(!normal_name(n), "{n}");
        }
        for n in ["COM10.txt", "normal.json", "отчёт.json", "conifer.txt"] {
            assert!(normal_name(n), "{n}");
        }
    }
    #[test]
    fn executable_directory_requires_file_and_valid_extension() {
        let dir = tempfile::tempdir().unwrap();
        let executable = dir.path().join("test.EXE");
        std::fs::write(&executable, b"test").unwrap();
        assert_eq!(executable_directory(&executable).unwrap(), dir.path());
        assert!(executable_directory(&dir.path().join("missing.exe")).is_err());
        let folder = dir.path().join("folder.exe");
        std::fs::create_dir(&folder).unwrap();
        assert!(executable_directory(&folder).is_err());
        let document = dir.path().join("file.txt");
        std::fs::write(&document, b"test").unwrap();
        assert!(executable_directory(&document).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn executable_alias_to_document_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("data.txt");
        std::fs::write(&target, b"data").unwrap();
        let alias = dir.path().join("alias.exe");
        std::os::unix::fs::symlink(&target, &alias).unwrap();
        assert!(executable_directory(&alias).is_err());
    }
    #[test]
    fn new_destination_does_not_need_to_exist() {
        let dir = tempfile::tempdir().unwrap();
        assert!(new_file(&dir.path().join("export.json")));
        assert!(!new_file(&dir.path().join("NUL.json")));
        assert!(!new_file(&dir.path().join("missing").join("export.json")));
    }
}
#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn rejects_remote_and_device_syntax() {
        for value in [
            r"\\server\share\a",
            r"//server/share/a",
            r"\\.\C:\a",
            r"\\?\UNC\server\share\a",
            r"C:relative",
            r"C:\a.txt:stream",
            r"\\?\C:\a",
        ] {
            assert!(drive(Path::new(value), false).is_none(), "{value}");
        }
        assert_eq!(drive(Path::new(r"C:\a.txt"), false), Some(b'C'));
        assert_eq!(drive(Path::new(r"\\?\C:\a.txt"), true), Some(b'C'));
    }
}

#[cfg(test)]
mod review_tests {
    use super::*;
    #[test]
    fn checked_directory_and_executable_reject_removed_or_changed_targets() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.exe");
        std::fs::write(&file, b"fixture").unwrap();
        let checked = review_executable(&file).unwrap();
        assert_eq!(checked.target, canonical_local(&file).unwrap());
        assert_eq!(
            checked.resolved_directory,
            checked_directory(dir.path()).unwrap()
        );
        assert!(checked.check(&file).is_ok());
        assert!(checked_directory(&file).is_err());
        let other = dir.path().join("other.exe");
        std::fs::write(&other, b"fixture").unwrap();
        assert!(checked.check(&other).is_err());
        std::fs::remove_file(&file).unwrap();
        assert!(checked.check(&file).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn approval_does_not_authorize_retargeted_executable_or_directory_alias() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first");
        let second = dir.path().join("second");
        std::fs::create_dir(&first).unwrap();
        std::fs::create_dir(&second).unwrap();
        for folder in [&first, &second] {
            std::fs::write(folder.join("tool.exe"), b"fixture").unwrap();
        }
        let alias = dir.path().join("alias");
        symlink(&first, &alias).unwrap();
        let path = alias.join("tool.exe");
        let reviewed = review_executable(&path).unwrap();
        let directory = checked_directory(&alias).unwrap();
        std::fs::remove_file(&alias).unwrap();
        symlink(&second, &alias).unwrap();
        assert_ne!(checked_directory(&alias).unwrap(), directory);
        assert!(reviewed.check(&path).is_err());
    }
}

#[cfg(test)]
mod resolved_directory_tests {
    use super::*;
    #[test]
    fn resolved_file_is_ordinary_existing_and_not_directory() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("input.png");
        std::fs::write(&file, b"fixture").unwrap();
        let actual = resolved_file(&file).unwrap();
        assert_eq!(
            canonical_local(&actual).unwrap(),
            canonical_local(&file).unwrap()
        );
        assert!(resolved_file(dir.path()).is_err());
        assert!(resolved_file(&dir.path().join("missing.png")).is_err());
        #[cfg(windows)]
        assert!(drive(&actual, false).is_some());
    }
    #[cfg(unix)]
    #[test]
    fn resolved_file_uses_target_instead_of_mutable_alias() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("actual.png");
        std::fs::write(&target, b"first").unwrap();
        let alias = dir.path().join("alias.png");
        std::os::unix::fs::symlink(&target, &alias).unwrap();
        let actual = resolved_file(&alias).unwrap();
        std::fs::remove_file(&alias).unwrap();
        let replacement = dir.path().join("other.png");
        std::fs::write(&replacement, b"other").unwrap();
        std::os::unix::fs::symlink(&replacement, &alias).unwrap();
        assert_eq!(std::fs::read(&actual).unwrap(), b"first");
        assert_ne!(resolved_file(&alias).unwrap(), actual);
    }
    #[test]
    fn resolved_directory_is_an_ordinary_local_path_to_the_reviewed_target() {
        let dir = tempfile::tempdir().unwrap();
        let resolved = resolved_directory(dir.path()).unwrap();
        assert_eq!(
            canonical_local(&resolved).unwrap(),
            checked_directory(dir.path()).unwrap()
        );
        assert!(new_file(&resolved.join("output.png")));
        #[cfg(windows)]
        assert!(drive(&resolved, false).is_some());
    }
}

#[cfg(test)]
mod executable_approval_tests {
    use super::*;
    #[test]
    fn approval_rejects_replaced_bytes_at_same_path_and_same_length() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("tool.exe");
        std::fs::write(&path, b"first").unwrap();
        let approved = approve_executable(&path).unwrap();
        assert!(approved.check(&path).is_ok());
        std::fs::write(&path, b"other").unwrap();
        assert!(approved.identity.check(&path).is_ok());
        assert!(approved
            .check(&path)
            .unwrap_err()
            .contains("contents changed"));
        assert!(approve_executable(&path).unwrap().check(&path).is_ok());
    }
    #[test]
    fn approval_has_a_bounded_read_budget() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("large.exe");
        std::fs::write(&path, b"12345").unwrap();
        assert!(hash_executable_limited(&path, 4).is_err());
        assert!(hash_executable_limited(&path, 5).is_ok());
    }
}

pub(crate) fn document_supported(path: &Path) -> bool {
    path.extension().is_some_and(|v| {
        opensill_core::builtins::DOCUMENT_EXTENSIONS
            .iter()
            .any(|e| v.eq_ignore_ascii_case(e))
    })
}
/// A document-looking alias must not bypass the shell launch allowlist.
/// Return the canonical target so the caller can detect a changed alias
/// after the native confirmation. This is not an atomic filesystem lock.
pub(crate) fn checked_document(path: &Path) -> Result<PathBuf, String> {
    if !document_supported(path) {
        return Err("Use Reveal in Explorer for this file type or unavailable file".into());
    }
    let actual = crate::local_path::canonical_local(path)?;
    if !actual.is_file() || !document_supported(&actual) {
        return Err("Document alias points to an unsupported file type or unavailable file".into());
    }
    Ok(actual)
}

#[cfg(test)]
mod document_policy_tests {
    use super::*;
    #[test]
    fn checked_document_requires_existing_allowed_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("report.txt");
        std::fs::write(&file, b"report").unwrap();
        assert_eq!(
            checked_document(&file).unwrap(),
            std::fs::canonicalize(&file).unwrap()
        );
        assert!(checked_document(&dir.path().join("missing.txt")).is_err());
        let executable = dir.path().join("app.exe");
        std::fs::write(&executable, b"test").unwrap();
        assert!(checked_document(&executable).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn document_alias_to_executable_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("run.exe");
        std::fs::write(&target, b"test").unwrap();
        let alias = dir.path().join("report.txt");
        std::os::unix::fs::symlink(&target, &alias).unwrap();
        assert!(checked_document(&alias).is_err());
    }
    #[test]
    fn safe_document_types_are_explicit() {
        assert!(document_supported(Path::new("report.PDF")));
        assert!(document_supported(Path::new("photo.jpeg")));
        for name in [
            "script.ps1",
            "app.exe",
            "shortcut.lnk",
            "run.cmd",
            "report.pdf.exe",
            "document.docm",
            "noextension",
        ] {
            assert!(!document_supported(Path::new(name)));
        }
    }
}
