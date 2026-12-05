//! Bounded Windows process lifetime containment, not a security sandbox.
use std::{fs::File, io, path::Path};

#[derive(Debug, Clone, Copy)]
pub struct Status(u32);
impl Status {
    pub fn success(self) -> bool {
        self.0 == 0
    }
}

#[cfg(windows)]
mod native {
    use super::*;
    use std::{
        os::windows::{
            ffi::OsStrExt,
            io::{AsRawHandle, FromRawHandle, OwnedHandle},
        },
        ptr::{null, null_mut},
    };
    use windows_sys::Win32::{
        Foundation::{
            SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT, WAIT_OBJECT_0, WAIT_TIMEOUT,
        },
        System::{JobObjects::*, Pipes::CreatePipe, Threading::*},
    };

    fn os_error(operation: &str) -> String {
        format!("{operation}: {}", io::Error::last_os_error())
    }

    fn job() -> Result<OwnedHandle, String> {
        let handle = unsafe { CreateJobObjectW(null(), null()) };
        if handle.is_null() {
            return Err(os_error("Create job"));
        }
        // SAFETY: CreateJobObjectW returned a new owned handle.
        let job = unsafe { OwnedHandle::from_raw_handle(handle) };
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        info.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
        info.BasicLimitInformation.ActiveProcessLimit = 8;
        if unsafe {
            SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&info) as u32,
            )
        } == 0
        {
            return Err(os_error("Set job limits"));
        }
        Ok(job)
    }

    fn pipe() -> Result<(OwnedHandle, OwnedHandle), String> {
        let (mut read, mut write) = (null_mut(), null_mut());
        // Null security attributes create non-inheritable handles.
        if unsafe { CreatePipe(&mut read, &mut write, null(), 0) } == 0 {
            return Err(os_error("Create process pipe"));
        }
        // SAFETY: successful CreatePipe transfers ownership of both handles.
        Ok(unsafe {
            (
                OwnedHandle::from_raw_handle(read),
                OwnedHandle::from_raw_handle(write),
            )
        })
    }

    fn inheritable(handle: HANDLE) -> Result<(), String> {
        if unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) } == 0 {
            return Err(os_error("Set child handle inheritance"));
        }
        Ok(())
    }

    struct Attributes {
        storage: Vec<usize>,
    }
    impl Attributes {
        fn new() -> Result<Self, String> {
            let mut size = 0usize;
            // Windows documents the first call as a sizing query that fails.
            unsafe {
                InitializeProcThreadAttributeList(null_mut(), 2, 0, &mut size);
            }
            if size == 0 || size > 1024 * 1024 {
                return Err("Invalid process attribute size".into());
            }
            let mut storage = vec![0usize; size.div_ceil(std::mem::size_of::<usize>())];
            let list = storage.as_mut_ptr().cast();
            if unsafe { InitializeProcThreadAttributeList(list, 2, 0, &mut size) } == 0 {
                return Err(os_error("Initialize process attributes"));
            }
            Ok(Self { storage })
        }
        fn list(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
            self.storage.as_mut_ptr().cast()
        }
        // SAFETY: caller keeps the referenced values and handles alive until
        // CreateProcessW returns and this attribute list is destroyed.
        unsafe fn set(&mut self, attribute: u32, handles: &[HANDLE]) -> Result<(), String> {
            if unsafe {
                UpdateProcThreadAttribute(
                    self.list(),
                    0,
                    attribute as usize,
                    handles.as_ptr().cast(),
                    std::mem::size_of_val(handles),
                    null_mut(),
                    null_mut(),
                )
            } == 0
            {
                return Err(os_error("Set process attribute"));
            }
            Ok(())
        }
    }
    impl Drop for Attributes {
        fn drop(&mut self) {
            unsafe {
                DeleteProcThreadAttributeList(self.list());
            }
        }
    }

    pub struct Child {
        process: OwnedHandle,
        job: Option<OwnedHandle>,
        pub stdin: Option<File>,
        pub stdout: Option<File>,
    }
    impl Child {
        pub fn spawn(
            exe: &Path,
            args: &[&str],
            cwd: Option<&Path>,
            current: impl Fn() -> Result<(), String>,
        ) -> Result<Self, String> {
            Self::spawn_checked(exe, args, cwd, || Ok(()), current)
        }

        pub fn spawn_checked(
            exe: &Path,
            args: &[&str],
            cwd: Option<&Path>,
            verify_executable: impl FnOnce() -> Result<(), String>,
            current: impl Fn() -> Result<(), String>,
        ) -> Result<Self, String> {
            current()?;
            if !exe.is_absolute() {
                return Err("Contained executable must be an absolute path".into());
            }
            let mut application: Vec<u16> = exe.as_os_str().encode_wide().collect();
            let mut command = crate::launch::command_line(&application, args)?;
            application.push(0);
            let directory = cwd
                .map(|path| {
                    let mut value: Vec<u16> = path.as_os_str().encode_wide().collect();
                    if value.contains(&0) {
                        return Err("Directory contains NUL".to_owned());
                    }
                    value.push(0);
                    Ok(value)
                })
                .transpose()?;
            let job = job()?;
            let (child_input, parent_input) = pipe()?;
            let (parent_output, child_output) = pipe()?;
            let error = std::fs::OpenOptions::new()
                .write(true)
                .open("NUL")
                .map_err(|e| e.to_string())?;
            let handles = [
                child_input.as_raw_handle(),
                child_output.as_raw_handle(),
                error.as_raw_handle(),
            ];
            let jobs = [job.as_raw_handle()];
            let mut attributes = Attributes::new()?;
            // Verify potentially expensive executable approval before marking
            // the standard handles inheritable. Keep that interval short.
            verify_executable()?;
            // Check authorization before enabling inheritance, so callbacks
            // cannot extend the interval during which child handles inherit.
            // The final check still occurs while the child is suspended.
            current()?;
            for handle in handles {
                inheritable(handle)?;
            }
            // Windows 10 supports creation-time job assignment. The explicit
            // handle list prevents this child from inheriting unrelated handles.
            // SAFETY: both arrays and every handle outlive attributes and creation.
            unsafe {
                attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &handles)?;
                attributes.set(PROC_THREAD_ATTRIBUTE_JOB_LIST, &jobs)?;
            }
            let mut startup: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
            startup.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
            startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            startup.StartupInfo.hStdInput = handles[0];
            startup.StartupInfo.hStdOutput = handles[1];
            startup.StartupInfo.hStdError = handles[2];
            startup.lpAttributeList = attributes.list();
            let mut info: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
            let ok = unsafe {
                CreateProcessW(
                    application.as_ptr(),
                    command.as_mut_ptr(),
                    null(),
                    null(),
                    1,
                    CREATE_NO_WINDOW | CREATE_SUSPENDED | EXTENDED_STARTUPINFO_PRESENT,
                    null(),
                    directory.as_ref().map_or(null(), |value| value.as_ptr()),
                    &startup.StartupInfo,
                    &mut info,
                )
            };
            if ok == 0 {
                return Err(os_error("Create contained process"));
            }
            // SAFETY: successful creation returns owned process/thread handles.
            let process = unsafe { OwnedHandle::from_raw_handle(info.hProcess) };
            let thread = unsafe { OwnedHandle::from_raw_handle(info.hThread) };
            drop(attributes);
            drop(child_input);
            drop(child_output);
            drop(error);
            let child = Self {
                process,
                job: Some(job),
                stdin: Some(File::from(parent_input)),
                stdout: Some(File::from(parent_output)),
            };
            let mut member = 0;
            if unsafe { IsProcessInJob(child.process.as_raw_handle(), jobs[0], &mut member) } == 0
                || member == 0
            {
                return Err("Process was not assigned to its job before execution".into());
            }
            // The primary thread has not executed yet. Any error below drops
            // the child, terminating its job and the suspended process.
            current()?;
            if unsafe { ResumeThread(thread.as_raw_handle()) } != 1 {
                return Err("Cannot resume contained process".into());
            }
            Ok(child)
        }

        pub fn try_wait(&mut self) -> io::Result<Option<Status>> {
            match unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) } {
                WAIT_TIMEOUT => Ok(None),
                WAIT_OBJECT_0 => {
                    let mut code = 0;
                    if unsafe { GetExitCodeProcess(self.process.as_raw_handle(), &mut code) } == 0 {
                        Err(io::Error::last_os_error())
                    } else {
                        Ok(Some(Status(code)))
                    }
                }
                _ => Err(io::Error::last_os_error()),
            }
        }

        pub fn finish_descendants(&mut self) {
            drop(self.job.take());
        }

        fn stop(&mut self) {
            if let Some(job) = self.job.take() {
                // Explicit termination also covers a job with another open
                // handle. Closing the job still applies kill-on-close.
                unsafe {
                    TerminateJobObject(job.as_raw_handle(), 1);
                }
                drop(job);
            }
            // Also handle a failed membership check while the child is suspended.
            if matches!(self.try_wait(), Ok(Some(_))) {
                return;
            }
            unsafe {
                TerminateProcess(self.process.as_raw_handle(), 1);
            }
            if unsafe { WaitForSingleObject(self.process.as_raw_handle(), 350) } != WAIT_OBJECT_0 {
                // Drop cannot report an error to its caller. Do not log paths,
                // arguments, process IDs, or claim termination was observed.
                eprintln!("Contained process termination not confirmed");
            }
        }
    }
    impl Drop for Child {
        fn drop(&mut self) {
            self.stop();
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::time::{Duration, Instant};
        fn powershell() -> std::path::PathBuf {
            std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap())
                .join("System32/WindowsPowerShell/v1.0/powershell.exe")
        }

        #[test]
        fn revocation_before_resume_prevents_child_execution() {
            let dir = tempfile::tempdir().unwrap();
            let marker = dir.path().join("started");
            let path = marker.to_str().unwrap().replace('\'', "''");
            let script = format!("Set-Content -LiteralPath '{path}' -Value started");
            let payload = opensill_core::powershell_payload(&script).unwrap();
            let checks = std::cell::Cell::new(0);
            let result = Child::spawn(
                &powershell(),
                &["-NoProfile", "-NonInteractive", "-EncodedCommand", &payload],
                None,
                || {
                    checks.set(checks.get() + 1);
                    if checks.get() == 3 {
                        Err("revoked".into())
                    } else {
                        Ok(())
                    }
                },
            );
            assert!(matches!(result, Err(ref e) if e == "revoked"));
            assert!(!marker.exists());
        }

        #[test]
        fn immediate_descendant_is_terminated_when_root_exits() {
            use std::io::{BufRead, BufReader};
            let script = "$p=Start-Process -NoNewWindow -FilePath powershell.exe -ArgumentList '-NoProfile','-NonInteractive','-Command','Start-Sleep -Seconds 30' -PassThru; [Console]::WriteLine($p.Id)";
            let payload = opensill_core::powershell_payload(script).unwrap();
            let mut child = Child::spawn(
                &powershell(),
                &["-NoProfile", "-NonInteractive", "-EncodedCommand", &payload],
                None,
                || Ok(()),
            )
            .unwrap();
            child.stdin.take();
            let output = child.stdout.take().unwrap();
            let (send, receive) = std::sync::mpsc::sync_channel(1);
            let reader = std::thread::spawn(move || {
                let mut line = String::new();
                let result = BufReader::new(output).read_line(&mut line).map(|_| line);
                let _ = send.send(result);
            });
            let pid: u32 = receive
                .recv_timeout(Duration::from_secs(8))
                .unwrap()
                .unwrap()
                .trim()
                .parse()
                .unwrap();
            let raw = unsafe {
                OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZATION_SYNCHRONIZE,
                    0,
                    pid,
                )
            };
            assert!(!raw.is_null(), "fixture descendant must still be running");
            let descendant = unsafe { OwnedHandle::from_raw_handle(raw) };
            let mut member = 0;
            assert_ne!(
                unsafe {
                    IsProcessInJob(
                        descendant.as_raw_handle(),
                        child.job.as_ref().unwrap().as_raw_handle(),
                        &mut member,
                    )
                },
                0
            );
            assert_ne!(member, 0);
            let deadline = Instant::now() + Duration::from_secs(8);
            loop {
                if let Some(status) = child.try_wait().unwrap() {
                    assert!(status.success());
                    break;
                }
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(20));
            }
            child.finish_descendants();
            assert_eq!(
                unsafe { WaitForSingleObject(descendant.as_raw_handle(), 3000) },
                WAIT_OBJECT_0
            );
            reader.join().unwrap();
        }
    }
}

#[cfg(windows)]
pub use native::Child;

#[cfg(not(windows))]
pub struct Child {
    pub stdin: Option<File>,
    pub stdout: Option<File>,
}
#[cfg(not(windows))]
impl Child {
    pub fn spawn(
        _: &Path,
        _: &[&str],
        _: Option<&Path>,
        _: impl Fn() -> Result<(), String>,
    ) -> Result<Self, String> {
        Err("Process containment is not available on this platform".into())
    }
    pub fn spawn_checked(
        _: &Path,
        _: &[&str],
        _: Option<&Path>,
        _: impl FnOnce() -> Result<(), String>,
        _: impl Fn() -> Result<(), String>,
    ) -> Result<Self, String> {
        Err("Process containment is not available on this platform".into())
    }
    pub fn try_wait(&mut self) -> io::Result<Option<Status>> {
        Err(io::Error::other("Unsupported platform"))
    }
    pub fn finish_descendants(&mut self) {}
}
