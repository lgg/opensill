//! Native clipboard format materialization, privacy checks and bounded payload reads.
//! All native reads happen under one clipboard lock in the supervised helper.
use super::{sequence, with_sequence, CaptureBaseline, CaptureOwner, CaptureStatus, Snapshot};
use crate::clipboard_formats::{Bundle, Format, Part, MAX_PAYLOAD};
use opensill_core::{actions::InputSource, ContextKind};
use serde::{Deserialize, Serialize};

/// Capture retention is independent of the privacy materialization pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum CaptureMode {
    Preview,
    History,
    Image,
}

impl CaptureMode {
    pub(crate) fn for_history(retain: bool) -> Self {
        if retain {
            Self::History
        } else {
            Self::Preview
        }
    }

    fn budget(self) -> usize {
        match self {
            Self::Image => crate::clipboard_formats::MAX_IMAGE_INPUT,
            Self::Preview | Self::History => MAX_PAYLOAD,
        }
    }

    pub(crate) fn timeout(self) -> std::time::Duration {
        std::time::Duration::from_secs(match self {
            Self::Image => 5,
            Self::Preview | Self::History => 2,
        })
    }
}

fn retain_format(format: &Format, mode: CaptureMode, bundle: &Bundle) -> bool {
    if mode == CaptureMode::Image {
        return matches!(format, Format::Png | Format::DibV5 | Format::Dib);
    }
    if matches!(format, Format::Text | Format::Files) {
        return true;
    }
    if mode != CaptureMode::History {
        return false;
    }
    // Still materialize alternate image formats, but retain only the preferred
    // history encoding. Explicit image actions may retain alternatives.
    !matches!(format, Format::Dib | Format::DibV5)
        || !bundle
            .parts
            .iter()
            .any(|part| matches!(part.format, Format::Png | Format::DibV5))
}

// Materialize each advertised supported format once, including formats
// introduced by an earlier renderer. A finite list bounds the number of
// requests; the worker deadline also bounds a non-responsive renderer.
fn materialize_formats(
    formats: &[(Format, u32)],
    mut available: impl FnMut(u32) -> bool,
    mut materialize: impl FnMut(u32) -> Result<(), ()>,
    mut private: impl FnMut() -> Result<bool, ()>,
) -> Result<bool, ()> {
    if formats.iter().any(|(_, id)| *id == 0) {
        return Err(());
    }
    let mut processed = vec![false; formats.len()];
    loop {
        if private()? {
            return Ok(false);
        }
        let next = formats
            .iter()
            .enumerate()
            .find(|(index, (_, id))| !processed[*index] && available(*id));
        let Some((index, (_, id))) = next else {
            return Ok(true);
        };
        materialize(*id)?;
        processed[index] = true;
    }
}

// Called while the native clipboard is locked. No caller receives a partial
// bundle when privacy checks fail, even if text has already been read.
fn capture_parts(
    formats: impl IntoIterator<Item = (Format, u32)>,
    mode: CaptureMode,
    mut read: impl FnMut(u32, usize) -> Result<Option<Vec<u8>>, ()>,
    mut private: impl FnMut() -> Result<bool, ()>,
) -> Result<Option<Bundle>, ()> {
    let mut bundle = Bundle::default();
    let mut remaining = mode.budget();
    if private()? {
        return Ok(None);
    }
    for (format, id) in formats {
        let retained = retain_format(&format, mode, &bundle);
        let limit = if !retained {
            0
        } else if matches!(format, Format::Text | Format::Files) {
            remaining.min(256 * 1024)
        } else {
            remaining
        };
        let payload = read(id, limit)?;
        // Delayed rendering may introduce a privacy marker even when we
        // discard the format's bytes. Recheck before retaining anything.
        if private()? {
            return Ok(None);
        }
        if let Some(mut bytes) = payload {
            if bytes.len() > limit || limit == 0 {
                return Err(());
            }
            if format == Format::Text {
                if bytes.len() % 2 != 0 {
                    continue;
                }
                let Some(i) = bytes.chunks_exact(2).position(|c| c == [0, 0]) else {
                    continue;
                };
                bytes.truncate((i + 1) * 2);
            }
            if format == Format::Files {
                let Some(normalized) = crate::clipboard_formats::normalized_drop(&bytes) else {
                    continue;
                };
                bytes = normalized;
            }
            remaining = remaining.checked_sub(bytes.len()).ok_or(())?;
            bundle.parts.push(Part { format, bytes });
        }
    }
    if private()? {
        return Ok(None);
    }
    Ok(Some(bundle))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum NativeCaptureError {
    Busy,
    Unavailable,
}

#[cfg(windows)]
pub(crate) fn read_bundle(
    baseline: CaptureBaseline,
    mode: CaptureMode,
    excluded: &[String],
) -> Result<(Snapshot, Bundle), NativeCaptureError> {
    use windows_sys::Win32::{
        Foundation::HGLOBAL,
        System::{DataExchange::*, Memory::*},
    };
    struct Lock;
    impl Drop for Lock {
        fn drop(&mut self) {
            unsafe {
                CloseClipboard();
            }
        }
    }

    struct Global(HGLOBAL);
    impl Drop for Global {
        fn drop(&mut self) {
            unsafe {
                GlobalUnlock(self.0);
            }
        }
    }

    fn read(id: u32, limit: usize) -> Result<Option<Vec<u8>>, ()> {
        if id == 0 {
            return Err(());
        }
        if unsafe { IsClipboardFormatAvailable(id) } == 0 {
            return Ok(None);
        }
        // Request even unretained supported formats: delayed rendering can
        // change the privacy markers. A zero budget avoids copying their bytes.
        let h = unsafe { GetClipboardData(id) };
        if h.is_null() {
            return Err(());
        }
        if limit == 0 {
            return Ok(None);
        }
        let n = unsafe { GlobalSize(h) };
        if n == 0 || n > limit {
            return Ok(None);
        }
        let p = unsafe { GlobalLock(h) };
        if p.is_null() {
            return Err(());
        }
        let _g = Global(h);
        Ok(Some(
            unsafe { std::slice::from_raw_parts(p.cast::<u8>(), n) }.to_vec(),
        ))
    }
    let ids = [
        "ExcludeClipboardContentFromMonitorProcessing",
        "CanIncludeInClipboardHistory",
        "CanUploadToCloudClipboard",
    ]
    .map(|s| {
        let w: Vec<_> = s.encode_utf16().chain(Some(0)).collect();
        unsafe { RegisterClipboardFormatW(w.as_ptr()) }
    });
    // A delayed renderer can materialize additional native formats. Check
    // privacy indicators both before and after the content reads.
    let private = || {
        privacy_markers_private(
            ids,
            |id| unsafe { IsClipboardFormatAvailable(id) } != 0,
            |id| read(id, 64),
        )
    };
    let kinds = [
        Format::Text,
        Format::Files,
        Format::Html,
        Format::Rtf,
        Format::Png,
        Format::DibV5,
        Format::Dib,
    ];
    let formats: Vec<_> = kinds
        .into_iter()
        .map(|f| {
            let id = crate::clipboard_formats::format_id(&f);
            (f, id)
        })
        .collect();
    let image_ids =
        [Format::Dib, Format::DibV5, Format::Png].map(|f| crate::clipboard_formats::format_id(&f));
    let name = baseline
        .owner
        .pid
        .map(crate::foreground::process_executable)
        .unwrap_or_default();
    let mut bundle = Bundle::default();
    let image_available;
    let captured_sequence;
    {
        if unsafe { OpenClipboard(std::ptr::null_mut()) } == 0 {
            return Err(NativeCaptureError::Busy);
        }
        let _lock = Lock;
        // The helper may have been queued or started after another copy.
        // Check before requesting any format, including privacy markers,
        // because the requests themselves can advance the sequence.
        if !baseline.matches_initial(sequence(), CaptureOwner::current()) {
            return Err(NativeCaptureError::Busy);
        }
        if excluded_owner(baseline.owner.hwnd, &name, excluded) {
            return Ok((
                with_sequence(Snapshot::empty(CaptureStatus::Excluded), sequence()),
                bundle,
            ));
        }
        if private().map_err(|_| NativeCaptureError::Unavailable)? {
            return Ok((
                with_sequence(Snapshot::empty(CaptureStatus::Private), sequence()),
                bundle,
            ));
        }
        if !materialize_formats(
            &formats,
            |id| unsafe { IsClipboardFormatAvailable(id) } != 0,
            |id| read(id, 0).map(|_| ()),
            &private,
        )
        .map_err(|_| NativeCaptureError::Unavailable)?
        {
            return Ok((
                with_sequence(Snapshot::empty(CaptureStatus::Private), sequence()),
                Bundle::default(),
            ));
        }
        let materialized_sequence = sequence().ok_or(NativeCaptureError::Busy)?;
        bundle = match capture_parts(formats, mode, read, private)
            .map_err(|_| NativeCaptureError::Unavailable)?
        {
            Some(parts) => parts,
            None => {
                return Ok((
                    with_sequence(Snapshot::empty(CaptureStatus::Private), sequence()),
                    Bundle::default(),
                ))
            }
        };
        if !baseline.owner_current() {
            return Err(NativeCaptureError::Busy);
        }
        image_available = image_ids
            .iter()
            .any(|&id| id != 0 && unsafe { IsClipboardFormatAvailable(id) } != 0);
        captured_sequence = sequence();
        if captured_sequence != Some(materialized_sequence) {
            return Err(NativeCaptureError::Busy);
        }
    } // no database, decoding or UI while holding clipboard
    if mode == CaptureMode::Image {
        let mut s = Snapshot::empty(CaptureStatus::Image);
        s.image_available = image_available;
        return Ok((with_sequence(s, captured_sequence), bundle));
    }
    if bundle.parts.is_empty() {
        let mut s = Snapshot::empty(if image_available {
            CaptureStatus::Image
        } else {
            CaptureStatus::UnsupportedFormat
        });
        s.image_available = image_available;
        return Ok((with_sequence(s, captured_sequence), bundle));
    }
    // A malformed text or file-drop format must not suppress other valid formats.
    bundle.parts.retain(|p| match p.format {
        Format::Files => !crate::clipboard_formats::parse_drop(&p.bytes).is_empty(),
        Format::Text => crate::clipboard_formats::valid_text(&p.bytes),
        _ => true,
    });
    if bundle.parts.is_empty() || bundle.validate().is_err() {
        let mut s = Snapshot::empty(CaptureStatus::InvalidFormat);
        s.image_available = image_available;
        return Ok((with_sequence(s, captured_sequence), Bundle::default()));
    }
    let files = bundle.files();
    let mut snapshot = if files.len() == 1 {
        Snapshot::text(files[0].to_string_lossy().into())
    } else if !files.is_empty() {
        Snapshot {
            kind: ContextKind::Empty,
            text: String::new(),
            status: CaptureStatus::Files,
            source: InputSource::Clipboard,
            files: Vec::new(),
            image_available: false,
            sequence: None,
            capture_owner: None,
        }
    } else if let Some(text) = bundle.plain_text() {
        Snapshot::text(text)
    } else {
        Snapshot::empty(CaptureStatus::Rich)
    };
    snapshot.files = files
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    snapshot.image_available = image_available;
    Ok((with_sequence(snapshot, captured_sequence), bundle))
}
#[cfg(not(windows))]
pub(crate) fn read_bundle(
    _: CaptureBaseline,
    _: CaptureMode,
    _: &[String],
) -> Result<(Snapshot, Bundle), NativeCaptureError> {
    Ok((
        Snapshot::empty(CaptureStatus::UnsupportedPlatform),
        Bundle::default(),
    ))
}

// If a non-null owner cannot be identified, do not bypass the configured
// application exclusions. A null owner (e.g. closed source) has no identity
// to check; native privacy markers are still applied above.
fn excluded_owner(owner: isize, name: &str, excluded: &[String]) -> bool {
    !excluded.is_empty()
        && ((owner != 0 && name.is_empty())
            || opensill_core::settings::capture_excludes(excluded, name))
}
// A delayed privacy marker can itself advertise another marker. Check the
// exclusion flag on every iteration and inspect newly advertised flags
// before declaring the clipboard eligible. At most two marker reads occur.
fn privacy_markers_private(
    ids: [u32; 3],
    mut available: impl FnMut(u32) -> bool,
    mut read: impl FnMut(u32) -> Result<Option<Vec<u8>>, ()>,
) -> Result<bool, ()> {
    if ids.contains(&0) {
        return Ok(true);
    }
    let mut processed = [false; 2];
    loop {
        if available(ids[0]) {
            return Ok(true);
        }
        let next =
            (0..processed.len()).find(|&index| !processed[index] && available(ids[index + 1]));
        let Some(index) = next else {
            return Ok(false);
        };
        let data = read(ids[index + 1])?.unwrap_or_default();
        if !privacy_marker_allows(&data) {
            return Ok(true);
        }
        processed[index] = true;
    }
}

fn privacy_marker_allows(data: &[u8]) -> bool {
    data.get(..4).is_some_and(|v| v == [1, 0, 0, 0])
}
#[cfg(test)]
mod privacy_tests {
    use super::*;
    #[test]
    fn unreadable_owner_does_not_bypass_exclusions() {
        let exclusions = vec!["keepass.exe".into()];
        assert!(excluded_owner(1, "", &exclusions));
        assert!(excluded_owner(1, "KeePass.EXE", &exclusions));
        assert!(!excluded_owner(1, "notepad.exe", &exclusions));
        assert!(!excluded_owner(0, "", &exclusions));
        assert!(!excluded_owner(1, "", &[]));
    }
    #[test]
    fn delayed_privacy_marker_can_advertise_an_earlier_marker() {
        use std::cell::Cell;
        let earlier = Cell::new(false);
        let result = privacy_markers_private(
            [1, 2, 3],
            |id| id == 3 || (id == 2 && earlier.get()),
            |id| {
                if id == 3 {
                    earlier.set(true);
                    Ok(Some(vec![1, 0, 0, 0]))
                } else {
                    Ok(Some(vec![0, 0, 0, 0]))
                }
            },
        );
        assert_eq!(result, Ok(true));
    }

    #[test]
    fn delayed_marker_can_advertise_exclusion_or_fail() {
        use std::cell::Cell;
        let exclude = Cell::new(false);
        assert_eq!(
            privacy_markers_private(
                [1, 2, 3],
                |id| id == 3 || (id == 1 && exclude.get()),
                |_| {
                    exclude.set(true);
                    Ok(Some(vec![1, 0, 0, 0]))
                },
            ),
            Ok(true)
        );
        assert_eq!(
            privacy_markers_private([1, 2, 3], |id| id == 3, |_| Err(())),
            Err(())
        );
        assert_eq!(
            privacy_markers_private([1, 2, 3], |id| id != 1, |_| Ok(Some(vec![1, 0, 0, 0]))),
            Ok(false)
        );
    }

    #[test]
    fn fail_closed_marker() {
        assert!(privacy_marker_allows(&[1, 0, 0, 0]));
        for data in [&[][..], &[0, 0, 0, 0], &[2, 0, 0, 0], &[1, 0, 0]] {
            assert!(!privacy_marker_allows(data));
        }
    }
}

#[cfg(test)]
mod capture_tests {
    use super::*;

    #[test]
    fn capture_retention_is_separate_from_format_materialization() {
        let empty = Bundle::default();
        for format in [
            Format::Html,
            Format::Rtf,
            Format::Png,
            Format::DibV5,
            Format::Dib,
        ] {
            assert!(!retain_format(&format, CaptureMode::Preview, &empty));
            assert!(retain_format(&format, CaptureMode::History, &empty));
        }
        assert!(retain_format(&Format::Text, CaptureMode::Preview, &empty));
        assert!(retain_format(&Format::Files, CaptureMode::Preview, &empty));
        let png = Bundle {
            parts: vec![Part {
                format: Format::Png,
                bytes: vec![1],
            }],
        };
        assert!(!retain_format(&Format::Dib, CaptureMode::History, &png));
        assert!(retain_format(&Format::Dib, CaptureMode::Image, &png));
        assert!(!retain_format(&Format::Text, CaptureMode::Image, &png));
    }

    #[test]
    fn newly_advertised_supported_format_is_materialized_before_publication() {
        use std::cell::{Cell, RefCell};
        let newly_available = Cell::new(false);
        let private = Cell::new(false);
        let order = RefCell::new(Vec::new());
        let allowed = materialize_formats(
            &[(Format::Text, 1), (Format::Html, 2)],
            |id| id == 2 || newly_available.get(),
            |id| {
                order.borrow_mut().push(id);
                if id == 2 {
                    newly_available.set(true);
                } else {
                    private.set(true);
                }
                Ok(())
            },
            || Ok(private.get()),
        )
        .unwrap();
        assert!(!allowed);
        assert_eq!(*order.borrow(), vec![2, 1]);
    }

    #[test]
    fn materialization_rejects_unavailable_native_format_id_and_failed_renderer() {
        assert!(
            materialize_formats(&[(Format::Text, 0)], |_| true, |_| Ok(()), || Ok(false)).is_err()
        );
        assert!(
            materialize_formats(&[(Format::Html, 2)], |_| true, |_| Err(()), || Ok(false)).is_err()
        );
    }

    #[test]
    fn late_privacy_marker_discards_already_read_text_in_both_history_modes() {
        use std::cell::Cell;
        for rich in [false, true] {
            let private = Cell::new(false);
            let calls = Cell::new(0);
            let result = capture_parts(
                [(Format::Text, 1), (Format::Html, 2)],
                CaptureMode::for_history(rich),
                |id, limit| {
                    calls.set(calls.get() + 1);
                    if id == 1 {
                        return Ok(Some(vec![65, 0, 0, 0]));
                    }
                    assert_eq!(limit > 0, rich);
                    private.set(true);
                    Ok(None)
                },
                || Ok(private.get()),
            )
            .unwrap();
            assert!(result.is_none());
            assert_eq!(calls.get(), 2);
        }
    }

    #[test]
    fn unreadable_later_format_or_privacy_marker_never_returns_partial_data() {
        for rich in [false, true] {
            let result = capture_parts(
                [(Format::Text, 1), (Format::Html, 2)],
                CaptureMode::for_history(rich),
                |id, _| {
                    if id == 1 {
                        Ok(Some(vec![65, 0, 0, 0]))
                    } else {
                        Err(())
                    }
                },
                || Ok(false),
            );
            assert!(result.is_err());
            let checks = std::cell::Cell::new(0);
            let result = capture_parts(
                [(Format::Text, 1)],
                CaptureMode::for_history(rich),
                |_, _| Ok(Some(vec![65, 0, 0, 0])),
                || {
                    checks.set(checks.get() + 1);
                    if checks.get() >= 2 {
                        Err(())
                    } else {
                        Ok(false)
                    }
                },
            );
            assert!(result.is_err());
        }
    }

    #[test]
    fn clean_capture_materializes_unretained_formats_without_retaining_them() {
        let checks = std::cell::Cell::new(0);
        let result = capture_parts(
            [(Format::Text, 1), (Format::Html, 2)],
            CaptureMode::Preview,
            |id, limit| {
                checks.set(checks.get() + 1);
                if id == 1 {
                    Ok(Some(vec![65, 0, 0, 0]))
                } else {
                    assert_eq!(limit, 0);
                    Ok(None)
                }
            },
            || Ok(false),
        )
        .unwrap()
        .unwrap();
        assert_eq!(result.plain_text().as_deref(), Some("A"));
        assert_eq!(result.parts.len(), 1);
        assert_eq!(checks.get(), 2);
    }
}
