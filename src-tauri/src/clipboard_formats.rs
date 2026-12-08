//! Bounded clipboard payloads. Raw Windows formats are retained only for opt-in history.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
pub const MAX_PAYLOAD: usize = 8 * 1024 * 1024;
pub const MAX_IMAGE_INPUT: usize = 64 * 1024 * 1024;
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum Format {
    Text,
    Files,
    Dib,
    DibV5,
    Html,
    Rtf,
    Png,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Part {
    pub format: Format,
    pub bytes: Vec<u8>,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum CopyMode {
    #[default]
    Original,
    PlainText,
    Paths,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct Bundle {
    pub parts: Vec<Part>,
}
impl Bundle {
    pub fn validate(&self) -> Result<(), String> {
        if self.parts.is_empty()
            || self.parts.len() > 7
            || self.parts.iter().any(|p| p.bytes.is_empty())
            || self.parts.iter().map(|p| p.bytes.len()).sum::<usize>() > MAX_PAYLOAD
        {
            return Err("Invalid clipboard payload size".into());
        }
        for (i, p) in self.parts.iter().enumerate() {
            if self.parts[..i].iter().any(|x| x.format == p.format) {
                return Err("Duplicate clipboard format".into());
            }
            if p.format == Format::Text && !valid_text(&p.bytes) {
                return Err("Invalid Unicode clipboard text".into());
            }
            if p.format == Format::Files && parse_drop(&p.bytes).is_empty() {
                return Err("Unsupported file drop format".into());
            }
        }
        Ok(())
    }
    pub fn text(s: &str) -> Self {
        let bytes = s
            .encode_utf16()
            .chain(Some(0))
            .flat_map(u16::to_le_bytes)
            .collect();
        Self {
            parts: vec![Part {
                format: Format::Text,
                bytes,
            }],
        }
    }
    pub fn plain_text(&self) -> Option<String> {
        let p = self.parts.iter().find(|p| p.format == Format::Text)?;
        if !valid_text(&p.bytes) {
            return None;
        }
        let units: Vec<_> = p.bytes[..p.bytes.len() - 2]
            .chunks_exact(2)
            .map(|x| u16::from_le_bytes([x[0], x[1]]))
            .collect();
        String::from_utf16(&units).ok()
    }
    pub fn files(&self) -> Vec<PathBuf> {
        self.parts
            .iter()
            .find(|p| p.format == Format::Files)
            .map(|p| parse_drop(&p.bytes))
            .unwrap_or_default()
    }
    /// Restore the original native bundle or copy an explicitly selected
    /// text representation. Never derive clipboard data from a truncated UI
    /// preview, raw HTML/RTF markup or the file-name display.
    pub fn copy_variant(self, mode: CopyMode) -> Result<Self, String> {
        self.validate()?;
        let text = match mode {
            CopyMode::Original => return Ok(self),
            CopyMode::PlainText => self
                .plain_text()
                .filter(|s| !s.is_empty())
                .ok_or("No plain text in this history item")?,
            CopyMode::Paths => {
                let files = self.files();
                if files.is_empty() {
                    return Err("No file paths in this history item".into());
                }
                files
                    .iter()
                    .map(|p| p.to_str().ok_or("Unsupported path encoding"))
                    .collect::<Result<Vec<_>, _>>()?
                    .join("\r\n")
            }
        };
        if text.len() > opensill_core::MAX_COPY_TEXT {
            return Err("Text representation exceeds copy limit".into());
        }
        Ok(Self::text(&text))
    }
    pub fn preview(&self) -> (String, String) {
        let files = self.files();
        if !files.is_empty() {
            return (
                "files".into(),
                display_preview(
                    &files
                        .iter()
                        .map(|p| p.to_string_lossy())
                        .collect::<Vec<_>>()
                        .join("\n"),
                ),
            );
        }
        if self
            .parts
            .iter()
            .any(|p| matches!(p.format, Format::Dib | Format::DibV5 | Format::Png))
        {
            return (
                "image".into(),
                format!(
                    "Image ({} KB)",
                    self.parts.iter().map(|p| p.bytes.len()).sum::<usize>() / 1024
                ),
            );
        }
        let rich = self
            .parts
            .iter()
            .any(|p| matches!(p.format, Format::Html | Format::Rtf));
        (
            if rich { "rich text" } else { "text" }.into(),
            display_preview(&self.plain_text().unwrap_or_else(|| "Formatted text".into())),
        )
    }
}
/// Compact, non-executable list preview only. Never use the normalized
/// display string for restoration or as a substitute for the original data.
pub(crate) fn display_preview(text: &str) -> String {
    let mut out = String::new();
    let mut count = 0;
    for c in text.chars() {
        if opensill_core::hidden_review_char(c) || c.is_control() && !c.is_whitespace() {
            continue;
        }
        if count == 180 {
            out.push('…');
            break;
        }
        out.push(if c.is_whitespace() { ' ' } else { c });
        count += 1;
    }
    out
}
pub(crate) fn valid_text(bytes: &[u8]) -> bool {
    if bytes.len() < 2 || bytes.len() % 2 != 0 || !bytes.ends_with(&[0, 0]) {
        return false;
    }
    // A native Unicode string has one final terminator; do not restore hidden
    // suffixes from a corrupt or externally modified history record.
    char::decode_utf16(
        bytes[..bytes.len() - 2]
            .chunks_exact(2)
            .map(|u| u16::from_le_bytes([u[0], u[1]])),
    )
    .all(|c| matches!(c,Ok(ch) if ch!='\0'))
}
/// Rebuild the validated Unicode DROPFILES payload without allocator
/// padding, arbitrary bytes before pFiles or hidden suffixes after the list.
/// Retain the native POINT/fNC fields. Never reinterpret ANSI data.
pub(crate) fn normalized_drop(data: &[u8]) -> Option<Vec<u8>> {
    let paths = parse_drop(data);
    if paths.is_empty() {
        return None;
    }
    let mut result = vec![0; 20];
    result[..4].copy_from_slice(&20u32.to_le_bytes());
    result[4..16].copy_from_slice(&data[4..16]);
    result[16..20].copy_from_slice(&1u32.to_le_bytes());
    for path in paths {
        let text = path.to_str()?;
        for unit in text.encode_utf16().chain(Some(0)) {
            result.extend_from_slice(&unit.to_le_bytes());
        }
    }
    result.extend_from_slice(&[0, 0]);
    Some(result)
}
pub fn parse_drop(data: &[u8]) -> Vec<PathBuf> {
    // DROPFILES: pFiles DWORD, POINT, fNC BOOL, fWide BOOL.
    if data.len() < 22 {
        return Vec::new();
    }
    let offset = u32::from_le_bytes(data[..4].try_into().unwrap()) as usize;
    let wide = u32::from_le_bytes(data[16..20].try_into().unwrap()) != 0;
    if !wide || offset < 20 || offset >= data.len() || offset % 2 != 0 || data.len() - offset < 4 {
        return Vec::new();
    }
    let units: Vec<u16> = data[offset..]
        .chunks_exact(2)
        .map(|x| u16::from_le_bytes([x[0], x[1]]))
        .collect();
    let mut result = Vec::new();
    let Some(end) = units.windows(2).position(|w| w == [0, 0]) else {
        return Vec::new();
    };
    for s in units[..end].split(|&u| u == 0) {
        if s.is_empty() {
            return Vec::new();
        }
        if result.len() >= 100 || s.len() > 32767 {
            return Vec::new();
        }
        let Ok(s) = String::from_utf16(s) else {
            return Vec::new();
        };
        result.push(PathBuf::from(s));
    }
    result
}
#[cfg(windows)]
pub fn format_id(format: &Format) -> u32 {
    use windows_sys::Win32::System::DataExchange::RegisterClipboardFormatW;
    let name = match format {
        Format::Text => return 13,
        Format::Files => return 15,
        Format::Dib => return 8,
        Format::DibV5 => return 17,
        Format::Html => "HTML Format",
        Format::Rtf => "Rich Text Format",
        Format::Png => "PNG",
    };
    let wide: Vec<_> = name.encode_utf16().chain(Some(0)).collect();
    unsafe { RegisterClipboardFormatW(wide.as_ptr()) }
}
#[cfg(windows)]
struct Allocation(windows_sys::Win32::Foundation::HGLOBAL);
#[cfg(windows)]
impl Drop for Allocation {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                windows_sys::Win32::Foundation::GlobalFree(self.0);
            }
        }
    }
}
#[cfg(windows)]
impl Allocation {
    fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        use windows_sys::Win32::System::Memory::*;
        if bytes.is_empty() {
            return Err("Empty clipboard allocation".into());
        }
        // GlobalSize can exceed the requested length. Do not expose
        // uninitialized allocator padding through SetClipboardData.
        let h = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len()) };
        if h.is_null() {
            return Err("Clipboard allocation failed".into());
        }
        let a = Self(h);
        let size = unsafe { GlobalSize(h) };
        if size < bytes.len() {
            return Err("Clipboard allocation size invalid".into());
        }
        let ptr = unsafe { GlobalLock(h) };
        if ptr.is_null() {
            return Err("Clipboard allocation lock failed".into());
        }
        unsafe {
            let ptr = ptr.cast::<u8>();
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
            std::ptr::write_bytes(ptr.add(bytes.len()), 0, size - bytes.len());
            GlobalUnlock(h);
        }
        Ok(a)
    }
}
/// An absent condition means an explicit, unconditional user copy. A
/// conditional write is permitted only with a known matching native version.
fn version_allows_write(
    expected: Option<&crate::clipboard::Version>,
    actual: Option<&crate::clipboard::Version>,
) -> bool {
    expected.is_none_or(|v| v.sequence != 0 && actual == Some(v))
}
#[cfg(windows)]
pub fn restore_checked(
    bundle: Bundle,
    owner: isize,
    expected_version: Option<crate::clipboard::Version>,
) -> Result<bool, String> {
    use windows_sys::Win32::{Foundation::HWND, System::DataExchange::*};
    bundle.validate()?;
    if owner == 0 {
        return Err("Clipboard owner window unavailable".into());
    }
    struct Lock;
    impl Drop for Lock {
        fn drop(&mut self) {
            unsafe {
                CloseClipboard();
            }
        }
    }
    let mut data = Vec::new();
    // Allocate/copy first, before locking the shared clipboard.
    for p in bundle.parts {
        let id = format_id(&p.format);
        if id == 0 {
            return Err("Clipboard format unavailable".into());
        }
        let normalized;
        let bytes = if p.format == Format::Files {
            normalized = normalized_drop(&p.bytes).ok_or("Unsupported file drop format")?;
            &normalized
        } else {
            &p.bytes
        };
        data.push((id, Allocation::from_bytes(bytes)?));
    }
    for _ in 0..3 {
        if unsafe { OpenClipboard(owner as HWND) } == 0 {
            std::thread::sleep(std::time::Duration::from_millis(40));
            continue;
        }
        let _lock = Lock;
        // Check under the same native clipboard lock as EmptyClipboard.
        // Another owner cannot replace the content between the check and write.
        if expected_version.is_some()
            && !version_allows_write(
                expected_version.as_ref(),
                crate::clipboard::version().as_ref(),
            )
        {
            return Ok(false);
        }
        if unsafe { EmptyClipboard() } == 0 {
            return Err("Cannot replace clipboard".into());
        }
        for (id, a) in &mut data {
            if unsafe { SetClipboardData(*id, a.0) }.is_null() {
                return Err("Clipboard restored only partially".into());
            }
            a.0 = std::ptr::null_mut(); // ownership transferred to system
        }
        return Ok(true);
    }
    Err("Clipboard busy".into())
}
#[cfg(not(windows))]
pub fn restore_checked(
    _: Bundle,
    _: isize,
    _: Option<crate::clipboard::Version>,
) -> Result<bool, String> {
    Err("Windows adapter only".into())
}
#[cfg(all(test, windows))]
mod allocation_tests {
    use super::*;
    #[test]
    fn clipboard_allocation_contains_payload_and_only_zero_padding() {
        use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
        for payload in [&[7u8][..], &[1, 2, 3, 4, 5][..], &[255; 19][..]] {
            let block = Allocation::from_bytes(payload).unwrap();
            let size = unsafe { GlobalSize(block.0) };
            let ptr = unsafe { GlobalLock(block.0) };
            assert!(!ptr.is_null());
            let bytes = unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), size) };
            let matches =
                bytes.starts_with(payload) && bytes[payload.len()..].iter().all(|&b| b == 0);
            unsafe {
                GlobalUnlock(block.0);
            }
            assert!(matches);
        }
        assert!(Allocation::from_bytes(&[]).is_err());
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_preview_is_safe_and_does_not_change_exact_copy() {
        let text = "a\n\u{202e}b\t😀\u{2069}";
        let bundle = Bundle::text(text);
        assert_eq!(bundle.preview(), ("text".into(), "a b 😀".into()));
        assert_eq!(
            bundle
                .clone()
                .copy_variant(CopyMode::PlainText)
                .unwrap()
                .plain_text()
                .as_deref(),
            Some(text)
        );
        let long = "😀".repeat(181);
        assert_eq!(display_preview(&long).chars().count(), 181);
        assert!(display_preview(&long).ends_with('…'));
        assert_eq!(
            display_preview(&display_preview(&long)),
            display_preview(&long)
        );
    }
    #[test]
    fn unicode_roundtrip() {
        let b = Bundle::text("Привет");
        assert_eq!(b.plain_text().as_deref(), Some("Привет"));
        assert!(b.validate().is_ok());
    }
    #[test]
    fn drop_files() {
        let mut bytes = vec![0; 20];
        bytes[0] = 20;
        bytes[16] = 1;
        bytes.extend(
            "C:\\a.png\0C:\\b.txt\0\0"
                .encode_utf16()
                .flat_map(u16::to_le_bytes),
        );
        assert_eq!(parse_drop(&bytes).len(), 2);
        bytes[0] = 255;
        assert!(parse_drop(&bytes).is_empty());
    }
}

#[cfg(test)]
mod malformed_tests {
    use super::*;
    fn drop_bytes(s: &str) -> Vec<u8> {
        let mut b = vec![0; 20];
        b[0] = 20;
        b[16] = 1;
        b.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
        b
    }
    #[test]
    fn normalization_excludes_hidden_allocation_padding_and_keeps_paths_and_point() {
        let mut original = vec![0xAB; 28];
        original[..4].copy_from_slice(&28u32.to_le_bytes());
        original[4..8].copy_from_slice(&(-123i32).to_le_bytes());
        original[8..12].copy_from_slice(&456i32.to_le_bytes());
        original[12..16].copy_from_slice(&1u32.to_le_bytes());
        original[16..20].copy_from_slice(&9u32.to_le_bytes());
        let list = "C:\\файл.txt\0D:\\emoji-😀.png\0\0";
        original.extend(list.encode_utf16().flat_map(u16::to_le_bytes));
        original.extend_from_slice(b"trailing private bytes");
        let clean = normalized_drop(&original).unwrap();
        assert_eq!(&clean[..4], &20u32.to_le_bytes());
        assert_eq!(&clean[4..16], &original[4..16]);
        assert_eq!(&clean[16..20], &1u32.to_le_bytes());
        assert_eq!(clean.len(), 20 + list.encode_utf16().count() * 2);
        assert_eq!(parse_drop(&clean), parse_drop(&original));
        assert_eq!(normalized_drop(&clean), Some(clean));
    }
    #[test]
    fn normalization_rejects_empty_or_malformed_file_lists() {
        assert!(normalized_drop(&drop_bytes("C:\\file.txt\0")).is_none());
        assert!(normalized_drop(&drop_bytes("\0\0")).is_none());
        let mut ansi = drop_bytes("C:\\file.txt\0\0");
        ansi[16] = 0;
        assert!(normalized_drop(&ansi).is_none());
    }
    #[test]
    fn file_list_requires_double_terminator() {
        assert!(parse_drop(&drop_bytes("C:\\a.txt\0")).is_empty());
        assert_eq!(parse_drop(&drop_bytes("C:\\a.txt\0\0")).len(), 1);
    }
    #[test]
    fn rejects_embedded_nul_and_unterminated_text() {
        assert!(!valid_text(&[]));
        assert!(!valid_text(&[1, 0]));
        assert!(valid_text(&[0, 0]));
        assert!(valid_text(&[65, 0, 0, 0]));
        assert!(Bundle::text("a\0b").validate().is_err());
    }
    #[test]
    fn rejects_unpaired_surrogates_without_replacement_text() {
        for bytes in [vec![0, 0xd8, 0, 0], vec![0, 0xdc, 0, 0]] {
            let b = Bundle {
                parts: vec![Part {
                    format: Format::Text,
                    bytes,
                }],
            };
            assert!(b.validate().is_err());
            assert!(b.plain_text().is_none());
        }
        let b = Bundle::text("A😀Б");
        assert!(b.validate().is_ok());
        assert_eq!(b.plain_text().as_deref(), Some("A😀Б"));
    }
    #[test]
    fn payload_validation() {
        let mut b = Bundle::text("value");
        b.parts.push(b.parts[0].clone());
        assert!(b.validate().is_err());
        let bad = Bundle {
            parts: vec![Part {
                format: Format::Text,
                bytes: vec![1, 0],
            }],
        };
        assert!(bad.validate().is_err());
        let big = Bundle {
            parts: vec![Part {
                format: Format::Png,
                bytes: vec![1; MAX_PAYLOAD + 1],
            }],
        };
        assert!(big.validate().is_err());
    }
}

#[derive(Serialize)]
pub struct Detail {
    pub text: String,
    pub files: Vec<String>,
    pub formats: Vec<String>,
    pub thumbnail: Option<String>,
    pub image_error: Option<String>,
    pub can_copy_text: bool,
    pub can_copy_paths: bool,
    pub preview_truncated: bool,
}
const DETAIL_TEXT_LIMIT: usize = 64 * 1024;
fn bounded_detail(mut text: String, mut files: Vec<String>) -> (String, Vec<String>, bool) {
    let mut truncated = false;
    if text.len() > DETAIL_TEXT_LIMIT {
        let mut end = DETAIL_TEXT_LIMIT;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        truncated = true;
    }
    let mut remaining = DETAIL_TEXT_LIMIT;
    let count = files
        .iter()
        .take_while(|path| {
            let size = path.len().saturating_add(2);
            if size > remaining {
                return false;
            }
            remaining -= size;
            true
        })
        .count();
    if count < files.len() {
        files.truncate(count);
        truncated = true;
    }
    (text, files, truncated)
}
impl Bundle {
    /// On-demand detail: never render raw HTML/RTF or decode while holding the native clipboard.
    pub fn detail(&self) -> Detail {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let files: Vec<String> = self
            .files()
            .into_iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let formats = self
            .parts
            .iter()
            .map(|p| format!("{:?}", p.format))
            .collect();
        let mut thumbnail = None;
        let mut image_error = None;
        for format in [Format::Png, Format::DibV5, Format::Dib] {
            if let Some(part) = self.parts.iter().find(|p| p.format == format) {
                match decode_thumbnail(part) {
                    Ok(bytes) => {
                        thumbnail =
                            Some(format!("data:image/png;base64,{}", STANDARD.encode(bytes)));
                        image_error = None;
                        break;
                    }
                    Err(e) => image_error = Some(e),
                }
            }
        }
        let text = self.plain_text().unwrap_or_default();
        let can_copy_text = !text.is_empty() && text.len() <= opensill_core::MAX_COPY_TEXT;
        let can_copy_paths = !files.is_empty()
            && files
                .iter()
                .map(String::len)
                .sum::<usize>()
                .saturating_add(files.len().saturating_sub(1) * 2)
                <= opensill_core::MAX_COPY_TEXT;
        let (text, files, preview_truncated) = bounded_detail(text, files);
        Detail {
            text,
            files,
            formats,
            thumbnail,
            image_error,
            can_copy_text,
            can_copy_paths,
            preview_truncated,
        }
    }
}
fn decode_thumbnail(part: &Part) -> Result<Vec<u8>, String> {
    if part.bytes.len() > MAX_PAYLOAD {
        return Err("Image preview exceeds input limit".into());
    }
    let img = decode_bounded(part, MAX_PAYLOAD, 128 * 1024 * 1024)?;
    let thumb = img.thumbnail(360, 220);
    let bytes = opensill_core::images::encode(
        &image::DynamicImage::ImageRgba8(thumb.to_rgba8()),
        "png",
        100,
    )?;
    if bytes.len() > 512 * 1024 {
        return Err("Image preview exceeds output limit".into());
    }
    Ok(bytes)
}

/// Explicit image actions use native bytes, never an unbounded decoded clipboard image.
pub fn decode_image(part: &Part) -> Result<image::DynamicImage, String> {
    decode_bounded(part, MAX_IMAGE_INPUT, 160 * 1024 * 1024)
}
fn decode_bounded(
    part: &Part,
    input_limit: usize,
    decoded_limit: u64,
) -> Result<image::DynamicImage, String> {
    use image::{
        codecs::{bmp::BmpDecoder, png::PngDecoder},
        DynamicImage, ImageDecoder, Limits,
    };
    use std::io::Cursor;
    if part.bytes.is_empty() || part.bytes.len() > input_limit {
        return Err("Image input exceeds limit".into());
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(decoded_limit);
    fn checked(
        mut decoder: impl ImageDecoder,
        limits: Limits,
        decoded_limit: u64,
    ) -> Result<DynamicImage, String> {
        decoder.set_limits(limits).map_err(|e| e.to_string())?;
        let (w, h) = decoder.dimensions();
        if w == 0
            || h == 0
            || u64::from(w) * u64::from(h) > 40_000_000
            || decoder.total_bytes() > decoded_limit
        {
            return Err("Decoded image exceeds limit".into());
        }
        DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())
    }
    match part.format {
        Format::Png => checked(
            PngDecoder::with_limits(Cursor::new(&part.bytes), limits.clone())
                .map_err(|e| e.to_string())?,
            limits,
            decoded_limit,
        ),
        Format::Dib | Format::DibV5 => checked(
            BmpDecoder::new_without_file_header(Cursor::new(&part.bytes))
                .map_err(|e| e.to_string())?,
            limits,
            decoded_limit,
        ),
        _ => Err("Unsupported image format".into()),
    }
}
#[cfg(test)]
mod detail_tests {
    use super::*;
    #[test]
    fn detail_preview_is_bounded_without_truncating_native_copy() {
        let text = format!("{}世界", "x".repeat(DETAIL_TEXT_LIMIT - 1));
        let bundle = Bundle::text(&text);
        let detail = bundle.detail();
        assert!(detail.preview_truncated && detail.can_copy_text);
        assert_eq!(detail.text.len(), DETAIL_TEXT_LIMIT - 1);
        assert_eq!(
            bundle
                .clone()
                .copy_variant(CopyMode::PlainText)
                .unwrap()
                .plain_text()
                .as_deref(),
            Some(text.as_str())
        );
        let (_, paths, truncated) = bounded_detail(
            String::new(),
            vec!["a".repeat(DETAIL_TEXT_LIMIT - 2), "b".into()],
        );
        assert!(truncated);
        assert_eq!(paths.len(), 1);
    }
    #[test]
    fn png_detail() {
        let bytes =
            opensill_core::images::encode(&image::DynamicImage::new_rgba8(32, 16), "png", 100)
                .unwrap();
        let bundle = Bundle {
            parts: vec![Part {
                format: Format::Png,
                bytes,
            }],
        };
        let detail = bundle.detail();
        assert!(detail
            .thumbnail
            .unwrap()
            .starts_with("data:image/png;base64,"));
    }
    #[test]
    fn broken_image_is_nonfatal() {
        let bundle = Bundle {
            parts: vec![Part {
                format: Format::Dib,
                bytes: vec![1, 2, 3],
            }],
        };
        let detail = bundle.detail();
        assert!(detail.thumbnail.is_none());
        assert!(detail.image_error.is_some());
    }
}

#[cfg(test)]
mod explicit_image_tests {
    use super::*;
    #[test]
    fn common_decoder_enforces_both_input_and_decoded_limits() {
        let bytes =
            opensill_core::images::encode(&image::DynamicImage::new_rgba8(32, 16), "png", 100)
                .unwrap();
        let p = Part {
            format: Format::Png,
            bytes,
        };
        assert!(decode_bounded(&p, p.bytes.len() - 1, 4096).is_err());
        assert!(decode_bounded(&p, p.bytes.len(), 1024).is_err());
        assert!(decode_bounded(&p, p.bytes.len(), 1024 * 1024).is_ok());
    }
    #[test]
    fn explicit_png_decode() {
        let bytes =
            opensill_core::images::encode(&image::DynamicImage::new_rgba8(32, 16), "png", 100)
                .unwrap();
        let img = decode_image(&Part {
            format: Format::Png,
            bytes,
        })
        .unwrap();
        assert_eq!((img.width(), img.height()), (32, 16));
    }
    #[test]
    fn rejects_invalid_image() {
        assert!(decode_image(&Part {
            format: Format::Dib,
            bytes: vec![0; 4]
        })
        .is_err());
        assert!(decode_image(&Part {
            format: Format::Text,
            bytes: vec![1]
        })
        .is_err());
    }
}

/// Try all retained image encodings in preference order. A broken PNG must not
/// prevent an otherwise valid DIB from being used by explicit image tools.
pub fn decode_first_image(bundle: &Bundle) -> Result<image::DynamicImage, String> {
    let mut error = "No clipboard image".to_string();
    for format in [Format::Png, Format::DibV5, Format::Dib] {
        if let Some(part) = bundle.parts.iter().find(|p| p.format == format) {
            match decode_image(part) {
                Ok(img) => return Ok(img),
                Err(e) => error = e,
            }
        }
    }
    Err(error)
}
#[cfg(test)]
mod fallback_tests {
    use super::*;
    #[test]
    fn ignores_broken_preferred_format() {
        // A 1x1 24-bit DIB with a 40-byte BITMAPINFOHEADER and padded BGR row.
        let mut dib = vec![0u8; 44];
        dib[0..4].copy_from_slice(&40u32.to_le_bytes());
        dib[4..8].copy_from_slice(&1i32.to_le_bytes());
        dib[8..12].copy_from_slice(&1i32.to_le_bytes());
        dib[12..14].copy_from_slice(&1u16.to_le_bytes());
        dib[14..16].copy_from_slice(&24u16.to_le_bytes());
        dib[40..44].copy_from_slice(&[0, 0, 255, 0]);
        let b = Bundle {
            parts: vec![
                Part {
                    format: Format::Png,
                    bytes: vec![1, 2, 3],
                },
                Part {
                    format: Format::Dib,
                    bytes: dib,
                },
            ],
        };
        let image = decode_first_image(&b).unwrap();
        assert_eq!((image.width(), image.height()), (1, 1));
    }
}

#[cfg(test)]
mod conditional_write_tests {
    use super::*;
    #[test]
    fn conditional_write_requires_a_known_equal_sequence_and_owner() {
        let a = crate::clipboard::Version {
            sequence: 12,
            owner: "ab".into(),
        };
        let b = crate::clipboard::Version {
            sequence: 13,
            ..a.clone()
        };
        let c = crate::clipboard::Version {
            owner: "cd".into(),
            ..a.clone()
        };
        let zero = crate::clipboard::Version {
            sequence: 0,
            ..a.clone()
        };
        assert!(version_allows_write(None, None));
        assert!(version_allows_write(None, Some(&a)));
        assert!(version_allows_write(Some(&a), Some(&a)));
        assert!(!version_allows_write(Some(&a), Some(&b)));
        assert!(!version_allows_write(Some(&a), Some(&c)));
        assert!(!version_allows_write(Some(&a), None));
        assert!(!version_allows_write(Some(&zero), Some(&zero)));
    }
}

#[cfg(test)]
mod copy_variant_tests {
    use super::*;
    #[test]
    fn plain_text_copy_preserves_line_endings_and_drops_other_formats() {
        let mut b = Bundle::text("a\r\nb\tя");
        b.parts.push(Part {
            format: Format::Html,
            bytes: b"<b>different</b>".to_vec(),
        });
        assert_eq!(b.clone().copy_variant(CopyMode::Original).unwrap(), b);
        assert!(b.detail().can_copy_text);
        let text = b.copy_variant(CopyMode::PlainText).unwrap();
        assert_eq!(text.parts.len(), 1);
        assert_eq!(text.plain_text().as_deref(), Some("a\r\nb\tя"));
    }
    #[test]
    fn paths_are_copied_as_unicode_text_not_a_file_drop() {
        let mut bytes = vec![0u8; 20];
        bytes[..4].copy_from_slice(&20u32.to_le_bytes());
        bytes[16..20].copy_from_slice(&1u32.to_le_bytes());
        bytes.extend(
            "C:\\отчёт, 1.txt\0D:\\second.png\0\0"
                .encode_utf16()
                .flat_map(u16::to_le_bytes),
        );
        let b = Bundle {
            parts: vec![Part {
                format: Format::Files,
                bytes,
            }],
        };
        assert!(b.detail().can_copy_paths);
        assert!(!b.detail().can_copy_text);
        assert!(b.clone().copy_variant(CopyMode::PlainText).is_err());
        let text = b.copy_variant(CopyMode::Paths).unwrap();
        assert!(text.files().is_empty());
        assert_eq!(
            text.plain_text().as_deref(),
            Some("C:\\отчёт, 1.txt\r\nD:\\second.png")
        );
    }
    #[test]
    fn missing_or_oversized_text_is_not_restored_as_an_empty_clipboard() {
        let empty = Bundle::text("");
        assert!(!empty.detail().can_copy_text);
        assert!(empty.copy_variant(CopyMode::PlainText).is_err());
        let large = Bundle::text(&"x".repeat(opensill_core::MAX_COPY_TEXT + 1));
        assert!(!large.detail().can_copy_text);
        assert!(large.copy_variant(CopyMode::PlainText).is_err());
        assert!(Bundle::text("text").copy_variant(CopyMode::Paths).is_err());
    }
}
