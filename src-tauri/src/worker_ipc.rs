//! Bounded length-prefixed binary IPC. A persistent local child performs potentially
//! blocking native queries; it has no UI and is killed on transport failure/timeout.
use bincode::Options;
use serde::{de::DeserializeOwned, Serialize};
use std::io::{self, Read, Write};

fn codec(limit: usize) -> impl Options {
    bincode::DefaultOptions::new()
        .with_fixint_encoding()
        .with_limit(limit as u64)
        .reject_trailing_bytes()
}
pub fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid native worker frame")
}
pub fn write_frame<T: Serialize>(w: &mut impl Write, v: &T, limit: usize) -> io::Result<()> {
    let bytes = codec(limit).serialize(v).map_err(|_| invalid())?;
    if bytes.is_empty() || bytes.len() > limit || bytes.len() > u32::MAX as usize {
        return Err(invalid());
    }
    w.write_all(&(bytes.len() as u32).to_le_bytes())?;
    w.write_all(&bytes)?;
    w.flush()
}
pub fn read_frame<T: DeserializeOwned>(r: &mut impl Read, limit: usize) -> io::Result<T> {
    let mut n = [0; 4];
    // EOF between frames is a normal shutdown. EOF inside a frame is a
    // protocol failure, not a clean shutdown.
    r.read_exact(&mut n[..1])?;
    r.read_exact(&mut n[1..]).map_err(truncated_frame)?;
    let len = u32::from_le_bytes(n) as usize;
    if len == 0 || len > limit {
        return Err(invalid());
    }
    let mut bytes = vec![0; len];
    r.read_exact(&mut bytes).map_err(truncated_frame)?;
    codec(limit).deserialize(&bytes).map_err(|_| invalid())
}
fn truncated_frame(error: io::Error) -> io::Error {
    if error.kind() == io::ErrorKind::UnexpectedEof {
        invalid()
    } else {
        error
    }
}
pub fn serve<Req: DeserializeOwned, Res: Serialize>(
    request_limit: usize,
    response_limit: usize,
    mut run: impl FnMut(Req) -> io::Result<Res>,
) -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let (mut input, mut output) = (stdin.lock(), stdout.lock());
    loop {
        let request = match read_frame(&mut input, request_limit) {
            Ok(r) => r,
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(e) => return Err(e),
        };
        write_frame(&mut output, &run(request)?, response_limit)?;
    }
}
#[cfg(windows)]
mod native {
    use super::*;
    use crate::plugin_job::Child;
    use std::{sync::mpsc, time::Duration};
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum TransportError {
        Timeout,
        Unavailable,
        Cancelled,
    }
    type Task<Req, Res> = (Req, mpsc::SyncSender<io::Result<Res>>);

    struct SessionConfig {
        executable: std::path::PathBuf,
        args: Vec<String>,
        request_limit: usize,
        response_limit: usize,
    }

    impl SessionConfig {
        fn new(
            executable: &std::path::Path,
            args: &[&str],
            request_limit: usize,
            response_limit: usize,
        ) -> Self {
            Self {
                executable: executable.to_owned(),
                args: args.iter().map(|arg| (*arg).to_owned()).collect(),
                request_limit,
                response_limit,
            }
        }

        fn matches(
            &self,
            executable: &std::path::Path,
            args: &[&str],
            request_limit: usize,
            response_limit: usize,
        ) -> bool {
            self.executable == executable
                && self
                    .args
                    .iter()
                    .map(String::as_str)
                    .eq(args.iter().copied())
                && self.request_limit == request_limit
                && self.response_limit == response_limit
        }
    }
    pub struct Client<Req, Res> {
        session: Option<Session<Req, Res>>,
    }
    impl<Req, Res> Default for Client<Req, Res> {
        fn default() -> Self {
            Self { session: None }
        }
    }
    impl<Req, Res> Client<Req, Res>
    where
        Req: Serialize + Send + 'static,
        Res: DeserializeOwned + Send + 'static,
    {
        pub fn request(
            &mut self,
            flag: &str,
            request: Req,
            request_limit: usize,
            response_limit: usize,
            timeout: Duration,
        ) -> Result<Res, TransportError> {
            self.request_cancellable(
                flag,
                request,
                request_limit,
                response_limit,
                timeout,
                || false,
            )
        }
        pub fn request_cancellable(
            &mut self,
            flag: &str,
            request: Req,
            request_limit: usize,
            response_limit: usize,
            timeout: Duration,
            cancel: impl Fn() -> bool,
        ) -> Result<Res, TransportError> {
            let exe = std::env::current_exe().map_err(|_| TransportError::Unavailable)?;
            self.request_with_cancellable(
                &exe,
                &[flag],
                request,
                request_limit,
                response_limit,
                timeout,
                cancel,
            )
        }
        /// Mutating multi-step native operations are checked again after
        /// worker creation, immediately before dispatch. Once queued they
        /// finish (or time out); killing during a commit can lose data.
        pub fn request_preflight(
            &mut self,
            flag: &str,
            request: Req,
            request_limit: usize,
            response_limit: usize,
            timeout: Duration,
            preflight: impl Fn() -> bool,
        ) -> Result<Res, TransportError> {
            let exe = std::env::current_exe().map_err(|_| TransportError::Unavailable)?;
            self.request_with_checks(
                &exe,
                &[flag],
                request,
                request_limit,
                response_limit,
                timeout,
                preflight,
                || false,
            )
        }
        #[cfg(test)]
        fn request_with(
            &mut self,
            exe: &std::path::Path,
            args: &[&str],
            request: Req,
            request_limit: usize,
            response_limit: usize,
            timeout: Duration,
        ) -> Result<Res, TransportError> {
            self.request_with_cancellable(
                exe,
                args,
                request,
                request_limit,
                response_limit,
                timeout,
                || false,
            )
        }
        fn request_with_cancellable(
            &mut self,
            exe: &std::path::Path,
            args: &[&str],
            request: Req,
            request_limit: usize,
            response_limit: usize,
            timeout: Duration,
            cancel: impl Fn() -> bool,
        ) -> Result<Res, TransportError> {
            self.request_with_checks(
                exe,
                args,
                request,
                request_limit,
                response_limit,
                timeout,
                &cancel,
                &cancel,
            )
        }
        fn request_with_checks(
            &mut self,
            exe: &std::path::Path,
            args: &[&str],
            request: Req,
            request_limit: usize,
            response_limit: usize,
            timeout: Duration,
            preflight: impl Fn() -> bool,
            cancel: impl Fn() -> bool,
        ) -> Result<Res, TransportError> {
            let start = std::time::Instant::now();
            if preflight() {
                return Err(TransportError::Cancelled);
            }
            if start.elapsed() >= timeout {
                return Err(TransportError::Timeout);
            }
            // A persistent child is bound to its launch command and framing
            // limits. Never send a request to a different helper's session.
            if self.session.as_ref().is_some_and(|session| {
                !session
                    .config
                    .matches(exe, args, request_limit, response_limit)
            }) {
                self.session.take();
            }
            if self.session.is_none() {
                if start.elapsed() >= timeout {
                    return Err(TransportError::Timeout);
                }
                self.session = Some(
                    Session::new(exe, args, request_limit, response_limit)
                        .map_err(|_| TransportError::Unavailable)?,
                );
            }
            let remaining = timeout.saturating_sub(start.elapsed());
            if remaining.is_zero() {
                self.session.take();
                return Err(TransportError::Timeout);
            }
            let result = self
                .session
                .as_mut()
                .unwrap()
                .request(request, remaining, preflight, cancel);
            if result.is_err() {
                self.session.take();
            }
            result
        }
        pub fn reset(&mut self) {
            self.session.take();
        }
    }
    struct Session<Req, Res> {
        tx: mpsc::SyncSender<Task<Req, Res>>,
        config: SessionConfig,
        // The child's RAII guard terminates its job and closes its handles.
        // Drop the sender first so an idle IPC thread can also exit.
        _child: Child,
    }
    impl<Req, Res> Session<Req, Res>
    where
        Req: Serialize + Send + 'static,
        Res: DeserializeOwned + Send + 'static,
    {
        fn new(
            exe: &std::path::Path,
            args: &[&str],
            request_limit: usize,
            response_limit: usize,
        ) -> Result<Self, String> {
            let mut child = Child::spawn(exe, args, None, || Ok(()))?;
            let (mut input, mut output) = match (child.stdin.take(), child.stdout.take()) {
                (Some(i), Some(o)) => (i, o),
                _ => return Err("Worker pipe unavailable".into()),
            };
            let (tx, rx) = mpsc::sync_channel::<Task<Req, Res>>(1);
            let started = std::thread::Builder::new()
                .name("native-worker-ipc".into())
                .spawn(move || {
                    while let Ok((request, reply)) = rx.recv() {
                        let result = write_frame(&mut input, &request, request_limit)
                            .and_then(|_| read_frame(&mut output, response_limit));
                        let failed = result.is_err();
                        let _ = reply.send(result);
                        if failed {
                            break;
                        }
                    }
                });
            started.map_err(|e| e.to_string())?;
            Ok(Self {
                tx,
                config: SessionConfig::new(exe, args, request_limit, response_limit),
                _child: child,
            })
        }
        fn request(
            &mut self,
            request: Req,
            timeout: Duration,
            preflight: impl Fn() -> bool,
            cancel: impl Fn() -> bool,
        ) -> Result<Res, TransportError> {
            let start = std::time::Instant::now();
            if preflight() {
                return Err(TransportError::Cancelled);
            }
            if start.elapsed() >= timeout {
                return Err(TransportError::Timeout);
            }
            let (tx, rx) = mpsc::sync_channel(1);
            self.tx
                .try_send((request, tx))
                .map_err(|_| TransportError::Unavailable)?;
            loop {
                if cancel() {
                    return Err(TransportError::Cancelled);
                }
                let left = timeout.saturating_sub(start.elapsed());
                if left.is_zero() {
                    return Err(TransportError::Timeout);
                }
                match rx.recv_timeout(left.min(Duration::from_millis(50))) {
                    Ok(Ok(value)) => {
                        return if cancel() {
                            Err(TransportError::Cancelled)
                        } else if start.elapsed() >= timeout {
                            Err(TransportError::Timeout)
                        } else {
                            Ok(value)
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    _ => return Err(TransportError::Unavailable),
                }
            }
        }
    }
    #[cfg(test)]
    mod process_tests {
        use super::*;
        #[test]
        fn session_identity_includes_executable_arguments_and_both_limits() {
            let path = std::path::Path::new("helper.exe");
            let config = SessionConfig::new(path, &["--reader"], 128, 256);
            assert!(config.matches(path, &["--reader"], 128, 256));
            assert!(!config.matches(path, &["--writer"], 128, 256));
            assert!(!config.matches(std::path::Path::new("other.exe"), &["--reader"], 128, 256));
            assert!(!config.matches(path, &["--reader"], 127, 256));
            assert!(!config.matches(path, &["--reader"], 128, 255));
        }

        #[test]
        fn changed_worker_command_cannot_reuse_old_session() {
            let exe = std::path::PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot"))
                .join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
            let mut client = Client::<u32, u32>::default();
            let script = "$i=[Console]::OpenStandardInput(); $o=[Console]::OpenStandardOutput(); $b=New-Object byte[] 8; $n=0; while($n -lt 8){$k=$i.Read($b,$n,8-$n); if($k -le 0){exit 2}; $n+=$k}; $o.Write($b,0,8); $o.Flush(); Start-Sleep -Seconds 30";
            let changed = script.replace("$o.Write($b,0,8)", "$b[4]=43; $o.Write($b,0,8)");
            let args = [
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                script,
            ];
            assert_eq!(
                client.request_with(&exe, &args, 42, 128, 128, Duration::from_secs(5)),
                Ok(42)
            );
            let args = [
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                changed.as_str(),
            ];
            assert_eq!(
                client.request_with(&exe, &args, 42, 128, 128, Duration::from_secs(5)),
                Ok(43)
            );
            client.reset();
        }

        #[test]
        fn preflight_time_is_included_in_request_budget() {
            let mut client = Client::<u32, u32>::default();
            let missing = std::path::Path::new("not-started.exe");
            assert_eq!(
                client.request_with_checks(
                    missing,
                    &[],
                    42,
                    128,
                    128,
                    Duration::from_millis(10),
                    || {
                        std::thread::sleep(Duration::from_millis(30));
                        false
                    },
                    || false
                ),
                Err(TransportError::Timeout)
            );
            assert!(client.session.is_none());
        }
        #[test]
        fn preflight_only_gate_never_kills_a_dispatched_mutation() {
            let exe = std::path::PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot"))
                .join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
            let mut client = Client::<u32, u32>::default();
            let script="$i=[Console]::OpenStandardInput(); $o=[Console]::OpenStandardOutput(); $b=New-Object byte[] 8; $n=0; while($n -lt 8){$k=$i.Read($b,$n,8-$n); if($k -le 0){exit 2}; $n+=$k}; Start-Sleep -Milliseconds 250; $o.Write($b,0,8); $o.Flush()";
            let args = [
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                script,
            ];
            let checks = std::cell::Cell::new(0);
            let result = client.request_with_checks(
                &exe,
                &args,
                42,
                128,
                128,
                Duration::from_secs(5),
                || {
                    checks.set(checks.get() + 1);
                    checks.get() > 2
                },
                || false,
            );
            assert_eq!(result, Ok(42));
            assert_eq!(checks.get(), 2);
            client.reset();
        }
        #[test]
        fn preflight_rechecks_after_start_before_queue() {
            let exe = std::path::PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot"))
                .join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
            let mut client = Client::<u32, u32>::default();
            let checks = std::cell::Cell::new(0);
            let args = [
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Start-Sleep -Seconds 30",
            ];
            assert_eq!(
                client.request_with_checks(
                    &exe,
                    &args,
                    42,
                    128,
                    128,
                    Duration::from_secs(5),
                    || {
                        checks.set(checks.get() + 1);
                        checks.get() == 2
                    },
                    || false
                ),
                Err(TransportError::Cancelled)
            );
            assert_eq!(checks.get(), 2);
            assert!(client.session.is_none());
        }
        #[test]
        fn cancelled_worker_is_discarded_promptly() {
            let exe = std::path::PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot"))
                .join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
            let mut client = Client::<u32, u32>::default();
            let start = std::time::Instant::now();
            let args = [
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Start-Sleep -Seconds 30",
            ];
            assert_eq!(
                client.request_with_cancellable(
                    &exe,
                    &args,
                    42,
                    128,
                    128,
                    Duration::from_secs(30),
                    || start.elapsed() > Duration::from_millis(250)
                ),
                Err(TransportError::Cancelled)
            );
            assert!(client.session.is_none());
            assert!(start.elapsed() < Duration::from_secs(5));
        }
        #[test]
        fn timed_out_worker_is_discarded_and_next_request_recovers() {
            let exe = std::path::PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot"))
                .join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
            let mut client = Client::<u32, u32>::default();
            let start = std::time::Instant::now();
            let args = [
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Start-Sleep -Seconds 30",
            ];
            assert_eq!(
                client.request_with(&exe, &args, 42, 128, 128, Duration::from_millis(250)),
                Err(TransportError::Timeout)
            );
            assert!(client.session.is_none());
            assert!(start.elapsed() < Duration::from_secs(5));
            let script="$i=[Console]::OpenStandardInput(); $o=[Console]::OpenStandardOutput(); $b=New-Object byte[] 8; $n=0; while($n -lt 8){$k=$i.Read($b,$n,8-$n); if($k -le 0){exit 2}; $n+=$k}; $o.Write($b,0,8); $o.Flush()";
            let args = [
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                script,
            ];
            assert_eq!(
                client.request_with(&exe, &args, 42, 128, 128, Duration::from_secs(5)),
                Ok(42)
            );
            client.reset();
            assert!(client.session.is_none());
        }
    }
}
#[cfg(windows)]
pub use native::{Client, TransportError};
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn framed_messages_can_share_stream() {
        let mut bytes = Vec::new();
        write_frame(&mut bytes, &"hello", 100).unwrap();
        write_frame(&mut bytes, &42u32, 100).unwrap();
        let mut input = bytes.as_slice();
        assert_eq!(read_frame::<String>(&mut input, 100).unwrap(), "hello");
        assert_eq!(read_frame::<u32>(&mut input, 100).unwrap(), 42);
        assert!(input.is_empty());
    }
    #[test]
    fn distinguishes_clean_eof_from_partial_frame() {
        assert_eq!(
            read_frame::<u32>(&mut &[][..], 100).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
        for bytes in [&[4][..], &[4, 0, 0][..], &[4, 0, 0, 0, 42][..]] {
            assert_eq!(
                read_frame::<u32>(&mut &bytes[..], 100).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
    }
    #[test]
    fn rejects_truncated_and_oversized() {
        for n in [0u32, 101, u32::MAX] {
            assert!(read_frame::<u32>(&mut n.to_le_bytes().as_slice(), 100).is_err());
        }
        let mut b = Vec::new();
        write_frame(&mut b, &42u32, 100).unwrap();
        b.pop();
        assert!(read_frame::<u32>(&mut b.as_slice(), 100).is_err());
    }
}
