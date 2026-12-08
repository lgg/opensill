//! Bounded response reading shared by explicitly authorized network actions.
//! The caller can revoke publication and further reads between chunks.
//! A blocking socket read still obeys its configured HTTP timeout.
use std::io::{self, Read};
pub(crate) fn read_checked(
    mut reader: impl Read,
    limit: usize,
    current: impl Fn() -> Result<(), String>,
) -> Result<Vec<u8>, String> {
    let mut output = Vec::new();
    let mut buffer = [0u8; 8192];
    loop {
        current()?;
        let available = limit.saturating_sub(output.len());
        let want = buffer.len().min(available.saturating_add(1));
        let result = reader.read(&mut buffer[..want]);
        current()?;
        match result {
            Ok(0) => return Ok(output),
            Ok(n) if n > available => return Err("Response exceeds size limit".into()),
            Ok(n) => output.extend_from_slice(&buffer[..n]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err("Cannot read response".into()),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_budget_and_empty_response_are_allowed_but_extra_bytes_are_not() {
        assert_eq!(read_checked(&b"abc"[..], 3, || Ok(())).unwrap(), b"abc");
        assert_eq!(read_checked(&b""[..], 0, || Ok(())).unwrap(), b"");
        assert!(read_checked(&b"abcd"[..], 3, || Ok(()))
            .unwrap_err()
            .contains("size limit"));
        assert!(read_checked(&b"x"[..], 0, || Ok(())).is_err());
    }
    #[test]
    fn revocation_after_read_prevents_return_or_additional_reads() {
        struct Source<'a>(&'a std::cell::Cell<u32>);
        impl Read for Source<'_> {
            fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
                self.0.set(self.0.get() + 1);
                out[0] = 1;
                Ok(1)
            }
        }
        let calls = std::cell::Cell::new(0);
        let result = read_checked(Source(&calls), 10, || {
            if calls.get() == 0 {
                Ok(())
            } else {
                Err("revoked".into())
            }
        });
        assert_eq!(result.unwrap_err(), "revoked");
        assert_eq!(calls.get(), 1);
        assert_eq!(
            read_checked(Source(&calls), 10, || Err("revoked".into())).unwrap_err(),
            "revoked"
        );
        assert_eq!(calls.get(), 1);
    }
    #[test]
    fn retries_interrupted_reads_and_hides_raw_io_errors() {
        struct Source(u8);
        impl Read for Source {
            fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
                self.0 += 1;
                match self.0 {
                    1 => Err(io::Error::from(io::ErrorKind::Interrupted)),
                    2 => {
                        out[0] = 7;
                        Ok(1)
                    }
                    _ => Err(io::Error::other("private endpoint")),
                }
            }
        }
        assert_eq!(
            read_checked(Source(0), 100, || Ok(())).unwrap_err(),
            "Cannot read response"
        );
    }
}
