use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextKind {
    Empty,
    Text,
    Url,
    Path,
    Json,
}

pub fn classify(text: &str) -> ContextKind {
    let s = text.trim();
    if s.is_empty() {
        return ContextKind::Empty;
    }
    if safe_http_url(s).is_ok() {
        return ContextKind::Url;
    }
    let path = unquote_path(s);
    let b = path.as_bytes();
    if !path.chars().any(char::is_control)
        && ((b.len() >= 3
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && matches!(b[2], b'\\' | b'/'))
            || path.starts_with("\\\\")
            || path.starts_with('/'))
    {
        return ContextKind::Path;
    }
    if matches!(s.as_bytes().first(), Some(b'{') | Some(b'['))
        && serde_json::from_str::<serde_json::Value>(s).is_ok()
    {
        return ContextKind::Json;
    }
    ContextKind::Text
}

/// Explorer's Copy as path includes a matching pair of double quotes.
pub fn unquote_path(s: &str) -> &str {
    let s = s.trim();
    s.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(s)
}

pub fn translation_input_valid(text: &str) -> bool {
    !text.trim().is_empty() && text.len() <= 8000 && !text.contains('\0')
}
pub fn translation_language_valid(target: &str) -> bool {
    !target.is_empty()
        && target.len() <= 16
        && target
            .split('-')
            .all(|p| !p.is_empty() && p.bytes().all(|c| c.is_ascii_alphabetic()))
}
pub fn translation_url(text: &str, target: &str) -> Result<String, String> {
    if !translation_input_valid(text) {
        return Err("Select 1–8000 bytes of text without NUL".into());
    }
    if !translation_language_valid(target) {
        return Err("Invalid language".into());
    }
    let mut url = Url::parse("https://translate.google.com/").map_err(|e| e.to_string())?;
    url.query_pairs_mut()
        .append_pair("sl", "auto")
        .append_pair("tl", target)
        .append_pair("text", text)
        .append_pair("op", "translate");
    Ok(url.to_string())
}

const MAX_HTTP_URL: usize = 32 * 1024;
pub fn safe_http_url(s: &str) -> Result<String, String> {
    let s = s.trim();
    if s.len() > MAX_HTTP_URL || s.chars().any(char::is_control) {
        return Err("Invalid URL length or hidden control character".into());
    }
    let (_, rest) = s
        .split_once("://")
        .ok_or("URL needs an explicit HTTP(S) authority")?;
    if rest
        .split(['/', '?', '#'])
        .next()
        .is_none_or(|a| a.is_empty() || a.contains('@'))
        || s.contains('\\')
    {
        return Err("Invalid URL authority or credentials".into());
    }
    let url = Url::parse(s).map_err(|e| e.to_string())?;
    if !matches!(url.scheme(), "https" | "http")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("Only HTTP(S) URLs without credentials are supported".into());
    }
    // Normalization can expand non-ASCII path/query bytes threefold.
    // Keep successful canonical URLs within the same input budget so a
    // second validation cannot reject the first validation's output.
    let canonical = url.to_string();
    if canonical.len() > MAX_HTTP_URL {
        return Err("Normalized URL exceeds size limit".into());
    }
    Ok(canonical)
}

pub const MAX_COPY_TEXT: usize = 512 * 1024;
pub const MAX_TRANSFORM_INPUT: usize = 256 * 1024;

// Format only JSON whitespace, rather than reserializing a Value. This
// preserves duplicate keys, key order, exact numbers and string escapes.
// Validate first; quoted strings and their escapes are never rewritten.
fn format_json(text: &str, pretty: bool) -> Result<String, String> {
    serde_json::from_str::<serde_json::Value>(text).map_err(|e| e.to_string())?;
    let mut out = String::new();
    let (mut depth, mut quoted, mut escaped, mut previous) = (0usize, false, false, None);
    fn append(out: &mut String, s: &str) -> Result<(), String> {
        if s.len() > MAX_COPY_TEXT.saturating_sub(out.len()) {
            return Err("Transformation output exceeds clipboard limit".into());
        }
        out.push_str(s);
        Ok(())
    }
    fn indent(out: &mut String, depth: usize) -> Result<(), String> {
        append(out, "\n")?;
        for _ in 0..depth {
            append(out, "  ")?;
        }
        Ok(())
    }
    for ch in text.chars() {
        if quoted {
            append(&mut out, ch.encode_utf8(&mut [0; 4]))?;
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                quoted = false;
                previous = Some(ch);
            }
            continue;
        }
        if matches!(ch, ' ' | '\t' | '\r' | '\n') {
            continue;
        }
        let closing = matches!(ch, '}' | ']');
        if closing {
            depth = depth.checked_sub(1).ok_or("Invalid JSON depth")?;
        }
        if pretty {
            if matches!(previous, Some('{' | '[')) && !closing
                || previous == Some(',')
                || closing && !matches!(previous, Some('{' | '['))
            {
                indent(&mut out, depth)?;
            } else if previous == Some(':') {
                append(&mut out, " ")?;
            }
        }
        append(&mut out, ch.encode_utf8(&mut [0; 4]))?;
        if matches!(ch, '{' | '[') {
            depth += 1;
        }
        if ch == '"' {
            quoted = true;
        }
        previous = Some(ch);
    }
    Ok(out)
}

pub fn transform(text: &str, action: &str) -> Result<String, String> {
    if text.len() > MAX_TRANSFORM_INPUT {
        return Err("Transformation input exceeds 256 KiB".into());
    }
    let result = match action {
        "trim" => Ok(text.trim().to_owned()),
        "uppercase" => Ok(text.to_uppercase()),
        "lowercase" => Ok(text.to_lowercase()),
        "single_line" => Ok(text.split_whitespace().collect::<Vec<_>>().join(" ")),
        "normalize_lines" => Ok(text.replace("\r\n", "\n").replace('\r', "\n")),
        "json" => format_json(text, true),
        "json_validate" => serde_json::from_str::<serde_json::Value>(text)
            .map(|_| "Valid JSON".into())
            .map_err(|e| format!("Invalid JSON: {e}")),
        "json_minify" => format_json(text, false),
        "base64_encode" => Ok(STANDARD.encode(text)),
        "base64_decode" => {
            String::from_utf8(STANDARD.decode(text.trim()).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())
        }
        "url_encode" => Ok(percent_encoding::utf8_percent_encode(
            text,
            percent_encoding::NON_ALPHANUMERIC,
        )
        .to_string()),
        "url_decode" => {
            // The decoder otherwise silently preserves malformed percent escapes.
            let bytes = text.as_bytes();
            let mut i = 0;
            while i < bytes.len() {
                if bytes[i] == b'%' {
                    if i + 2 >= bytes.len()
                        || !bytes[i + 1].is_ascii_hexdigit()
                        || !bytes[i + 2].is_ascii_hexdigit()
                    {
                        return Err("Invalid percent escape".into());
                    }
                    i += 3;
                } else {
                    i += 1;
                }
            }
            percent_encoding::percent_decode_str(text)
                .decode_utf8()
                .map(|v| v.into_owned())
                .map_err(|e| e.to_string())
        }
        "sha256" => {
            use sha2::{Digest, Sha256};
            Ok(format!("{:x}", Sha256::digest(text.as_bytes())))
        }
        _ => Err("Unknown transformation".into()),
    }?;
    if result.len() > MAX_COPY_TEXT || result.contains('\0') {
        return Err(
            "Transformation result cannot be copied: oversized text or embedded NUL".into(),
        );
    }
    Ok(result)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Bottom overlay within physical work area; DPI only scales the logical bar height.
pub fn panel_rect(work: Rect, scale: f64, logical_height: u32) -> Option<Rect> {
    if work.width == 0 || work.height == 0 || !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let height = ((logical_height as f64 * scale).round() as u32)
        .max(1)
        .min(work.height);
    let y = i32::try_from(i64::from(work.y) + i64::from(work.height - height)).ok()?;
    Some(Rect {
        x: work.x,
        y,
        width: work.width,
        height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn contexts() {
        assert_eq!(classify("  "), ContextKind::Empty);
        assert_eq!(
            classify("https://github.com/lgg/opensill"),
            ContextKind::Url
        );
        assert_eq!(classify("C:\\Users\\me"), ContextKind::Path);
        assert_eq!(classify(r#"{"x":1}"#), ContextKind::Json);
        assert_eq!(classify("Get-ChildItem"), ContextKind::Text);
        assert_eq!(classify("C:\\a.txt\nC:\\b.txt"), ContextKind::Text);
        assert_eq!(classify(r#""C:\Users\My Files""#), ContextKind::Path);
        assert!(safe_http_url("file:///C:/a.exe").is_err());
        assert!(safe_http_url("https://exam\nple.org").is_err());
        assert_eq!(classify("https://exam\nple.org"), ContextKind::Text);
        assert!(translation_url("hello", "--").is_err());
        assert!(safe_http_url("https://user:pass@example.com").is_err());
    }
    #[test]
    fn quoted_json_looking_text_is_not_a_json_container() {
        assert_eq!(classify(r#""[]""#), ContextKind::Text);
        assert_eq!(classify(r#""{}""#), ContextKind::Text);
        assert_eq!(classify("[]"), ContextKind::Json);
        assert_eq!(classify("{}"), ContextKind::Json);
        assert_eq!(classify(r#""C:\Users\Me""#), ContextKind::Path);
    }
    #[test]
    fn translation_encodes_data_not_parameters() {
        let url = Url::parse(&translation_url("a&tl=de # привет", "ru").unwrap()).unwrap();
        let pairs: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(pairs["text"], "a&tl=de # привет");
        assert_eq!(pairs["tl"], "ru");
        assert!(translation_url("", "ru").is_err());
    }
    #[test]
    fn transforms() {
        let b = transform("Привет", "base64_encode").unwrap();
        assert_eq!(transform(&b, "base64_decode").unwrap(), "Привет");
        assert!(transform("{bad}", "json").is_err());
        assert!(transform("?", "base64_decode").is_err());
        assert_eq!(
            transform(&transform("Привет +?", "url_encode").unwrap(), "url_decode").unwrap(),
            "Привет +?"
        );
        assert_eq!(
            transform("abc", "sha256").unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
    #[test]
    fn mixed_dpi_and_negative_coordinates() {
        assert_eq!(
            panel_rect(
                Rect {
                    x: -1920,
                    y: -100,
                    width: 1920,
                    height: 1040
                },
                1.5,
                64
            ),
            Some(Rect {
                x: -1920,
                y: 844,
                width: 1920,
                height: 96
            })
        );
        assert_eq!(
            panel_rect(
                Rect {
                    x: 0,
                    y: 0,
                    width: 800,
                    height: 20
                },
                2.0,
                64
            )
            .unwrap()
            .height,
            20
        );
        assert!(panel_rect(
            Rect {
                x: 0,
                y: 0,
                width: 0,
                height: 100
            },
            1.0,
            64
        )
        .is_none());
    }
}

pub const MAX_QR_INPUT: usize = 1024;
/// Shared eligibility for the planner and both QR renderers. Text is encoded
/// verbatim, not trimmed or interpreted as a URL.
pub fn qr_eligible(text: &str) -> bool {
    !text.trim().is_empty() && text.len() <= MAX_QR_INPUT && !text.contains('\0')
}
fn qr_code(text: &str) -> Result<qrcode::QrCode, String> {
    if !qr_eligible(text) {
        return Err(
            "QR input must contain nonblank text, at most 1024 UTF-8 bytes, without NUL".into(),
        );
    }
    qrcode::QrCode::new(text.as_bytes()).map_err(|e| e.to_string())
}
pub fn qr_svg(text: &str) -> Result<String, String> {
    let code = qr_code(text)?;
    Ok(code
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(180, 180)
        .build())
}

/// Export a crisp raster QR with an integer module scale and a four-module
/// quiet zone. No resampling, fonts or external renderer required.
pub fn qr_bitmap(text: &str) -> Result<image::DynamicImage, String> {
    let code = qr_code(text)?;
    let width = code.width() as u32;
    let modules = width + 8;
    let scale = (512 / modules).max(1);
    let side = modules * scale;
    let bitmap = image::RgbImage::from_fn(side, side, |x, y| {
        let x = x / scale;
        let y = y / scale;
        let dark = x >= 4
            && y >= 4
            && x < width + 4
            && y < width + 4
            && code[((x - 4) as usize, (y - 4) as usize)] == qrcode::Color::Dark;
        image::Rgb(if dark { [0, 0, 0] } else { [255, 255, 255] })
    });
    Ok(image::DynamicImage::ImageRgb8(bitmap))
}
#[cfg(test)]
mod qr_bitmap_tests {
    use super::*;
    #[test]
    fn raster_qr_has_integral_modules_and_white_quiet_zone() {
        let text = "https://example.org/";
        let code = qrcode::QrCode::new(text.as_bytes()).unwrap();
        let image = qr_bitmap(text).unwrap().to_rgb8();
        let modules = code.width() as u32 + 8;
        let scale = image.width() / modules;
        assert!(scale > 0 && image.width() <= 512);
        assert_eq!(image.width(), image.height());
        assert_eq!(image.width() % modules, 0);
        for y in 0..image.height() {
            for x in 0..image.width() {
                let mx = x / scale;
                let my = y / scale;
                let dark = mx >= 4
                    && my >= 4
                    && mx < modules - 4
                    && my < modules - 4
                    && code[((mx - 4) as usize, (my - 4) as usize)] == qrcode::Color::Dark;
                assert_eq!(
                    image.get_pixel(x, y).0,
                    if dark { [0, 0, 0] } else { [255, 255, 255] }
                );
            }
        }
    }
    #[test]
    fn both_renderers_accept_exact_multiline_unicode_text_and_share_limits() {
        let input = "  Привет\n世界 & ?  ";
        let code = qr_code(input).unwrap();
        assert_eq!(
            code.to_colors(),
            qrcode::QrCode::new(input.as_bytes()).unwrap().to_colors()
        );
        assert_ne!(
            code.to_colors(),
            qrcode::QrCode::new(input.trim().as_bytes())
                .unwrap()
                .to_colors()
        );
        assert!(qr_svg(input).unwrap().contains("<svg"));
        assert!(qr_bitmap(input).is_ok());
        for invalid in ["", " \n\t", "a\0b", &"я".repeat(513)] {
            assert!(!qr_eligible(invalid));
            assert!(qr_svg(invalid).is_err());
            assert!(qr_bitmap(invalid).is_err());
        }
        assert!(qr_eligible(&"я".repeat(512)));
    }
    #[test]
    fn raster_rejects_empty_or_oversized_input_and_encodes_png() {
        assert!(qr_bitmap("").is_err());
        assert!(qr_bitmap(&"x".repeat(1025)).is_err());
        let img = qr_bitmap("https://example.org/").unwrap();
        let png = images::encode(&img, "png", 100).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    }
}
/// Characters that can hide or reorder parts of an approval message. Keep
/// normal Unicode (including non-Latin letters), but refuse invisible format
/// controls in executable text rather than silently changing the command.
pub fn hidden_review_char(c: char) -> bool {
    matches!(c,'\u{00ad}'|'\u{061c}'|'\u{180e}'|'\u{200b}'..='\u{200f}'|
        '\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')
}
/// Native approval and the planner share the same eligibility check. CRLF
/// is permitted, but a standalone carriage return can obscure a line.
pub fn reviewable_command(command: &str) -> bool {
    if command.trim().is_empty() || command.chars().count() > 500 {
        return false;
    }
    reviewable_confirmation(command)
}
/// Refuse ambiguous native confirmation text without modifying the reviewed
/// value. This also covers file names and arguments in external actions.
pub fn reviewable_confirmation(text: &str) -> bool {
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if hidden_review_char(c)
            || (c == '\r' && chars.peek() != Some(&'\n'))
            || (c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
        {
            return false;
        }
    }
    true
}

/// Encode an explicitly approved PowerShell command as UTF-16LE, avoiding argument interpolation.
pub fn powershell_payload(command: &str) -> Result<String, String> {
    if command.trim().is_empty() || command.len() > 8192 || command.contains('\0') {
        return Err("Invalid command length or content".into());
    }
    let bytes: Vec<u8> = command.encode_utf16().flat_map(u16::to_le_bytes).collect();
    Ok(STANDARD.encode(bytes))
}

#[cfg(test)]
mod more_tests {
    use super::*;
    #[test]
    fn qr_is_svg() {
        assert!(qr_svg("https://example.org").unwrap().contains("<svg"));
        assert!(qr_svg("").is_err());
    }
    #[test]
    fn terminal_payload_preserves_exact_text() {
        let input = "Write-Output 'Привет & \"test\"'";
        let bytes = STANDARD.decode(powershell_payload(input).unwrap()).unwrap();
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        assert_eq!(String::from_utf16(&units).unwrap(), input);
        assert!(powershell_payload(" ").is_err());
    }
}

pub mod settings;

pub mod images;

pub mod ai;

pub mod actions;

pub mod calls;

pub mod builtins;
pub mod rpc;
pub mod shortener;
pub mod timer;

#[cfg(test)]
mod validation_tests {
    use super::*;
    #[test]
    fn validate_and_minify_json() {
        assert_eq!(
            transform("{\"a\": 1}", "json_validate").unwrap(),
            "Valid JSON"
        );
        assert!(transform("{oops}", "json_validate")
            .unwrap_err()
            .starts_with("Invalid JSON"));
        assert_eq!(transform("{\"a\": 1}", "json_minify").unwrap(), "{\"a\":1}");
    }
}

#[cfg(test)]
mod local_text_tests {
    use super::*;
    #[test]
    fn local_text_tools_preserve_unicode() {
        assert_eq!(
            transform("  Привет \n  мир  ", "single_line").unwrap(),
            "Привет мир"
        );
        assert_eq!(transform("Ёж", "uppercase").unwrap(), "ЁЖ");
        assert_eq!(
            transform(" A\r\nB\rC ", "normalize_lines").unwrap(),
            " A\nB\nC "
        );
        assert_eq!(transform("  x  ", "trim").unwrap(), "x");
        assert!(transform(&"a".repeat(256 * 1024 + 1), "trim").is_err());
    }
}

#[cfg(test)]
mod lossless_transform_tests {
    use super::*;
    #[test]
    fn formatting_preserves_json_lexemes() {
        let input =
            r#" { "z": 184467440737095516161, "z": 1.2300e+42, "a": ["\\", "\u0041", {}, []] } "#;
        let compact = r#"{"z":184467440737095516161,"z":1.2300e+42,"a":["\\","\u0041",{},[]]}"#;
        assert_eq!(transform(input, "json_minify").unwrap(), compact);
        assert_eq!(
            transform(&transform(input, "json").unwrap(), "json_minify").unwrap(),
            compact
        );
        assert_eq!(
            transform(r#"{"a":[1,{}]}"#, "json").unwrap(),
            "{\n  \"a\": [\n    1,\n    {}\n  ]\n}"
        );
    }
    #[test]
    fn rejects_unusable_transform_output() {
        assert!(transform("%00", "url_decode").is_err());
        for v in ["%", "%A", "%GG", "abc%2Z"] {
            assert!(transform(v, "url_decode").is_err());
        }
        assert_eq!(transform("%25%20+", "url_decode").unwrap(), "% +");
        assert!(transform("AA==", "base64_decode").is_err());
        assert!(transform(&"!".repeat(256 * 1024), "url_encode").is_err());
        let nested = format!(
            "{}[{}]{}",
            "[".repeat(60),
            vec!["0"; 5000].join(","),
            "]".repeat(60)
        );
        assert!(transform(&nested, "json").is_err());
    }
    #[test]
    fn canonical_url_must_fit_the_same_validation_budget() {
        let url = format!("https://example.org/{}", "я".repeat(6000));
        assert!(url.len() < MAX_HTTP_URL);
        assert!(safe_http_url(&url).unwrap_err().contains("Normalized"));
        let url = format!("https://example.org/{}", "я".repeat(5000));
        let canonical = safe_http_url(&url).unwrap();
        assert_eq!(safe_http_url(&canonical).unwrap(), canonical);
    }
    #[test]
    fn rejects_ambiguous_http_urls() {
        for value in [
            "https:example.org",
            "https:///example.org",
            "https://example.org\\path",
        ] {
            assert!(safe_http_url(value).is_err());
            assert_ne!(classify(value), ContextKind::Url);
        }
        assert!(safe_http_url("HTTPS://example.org/a%20b").is_ok());
    }
}

#[cfg(test)]
mod review_tests {
    use super::*;
    #[test]
    fn approval_accepts_visible_unicode_and_windows_line_endings() {
        assert!(reviewable_command("Write-Output 'Привет'\r\nGet-Date"));
        assert!(reviewable_command("Write-Output '日本語'"));
        assert!(reviewable_command(&"я".repeat(500)));
        assert!(!reviewable_command(&"я".repeat(501)));
        assert!(!reviewable_command("  \r\n\t"));
    }
    #[test]
    fn approval_rejects_reordering_and_hidden_control_characters() {
        for c in [
            '\u{00ad}', '\u{061c}', '\u{200b}', '\u{200f}', '\u{2028}', '\u{202e}', '\u{2066}',
            '\u{2069}', '\u{feff}', '\u{001b}', '\0', '\r',
        ] {
            let value = format!("Write-Output 'a{c}b'");
            assert!(!reviewable_command(&value), "{c:?}");
            assert!(!reviewable_confirmation(&value), "{c:?}");
        }
        assert!(reviewable_confirmation(
            "Directory: C:\\Users\\Me\r\nGet-Date"
        ));
    }
}

#[cfg(test)]
mod url_boundary_regressions {
    use super::*;
    #[test]
    fn empty_userinfo_is_not_an_ordinary_http_authority() {
        for value in [
            "https://@example.org/",
            "https://:@example.org/",
            "https://user@example.org/",
            "https://user:pass@example.org/",
        ] {
            assert!(safe_http_url(value).is_err(), "{value}");
        }
        assert!(safe_http_url("https://example.org/a@b?q=@").is_ok());
    }
    #[test]
    fn browser_translation_rejects_nul_and_preserves_unicode_and_lines() {
        assert!(translation_url("a\0b", "ru").is_err());
        assert!(translation_url("hello", "invalid_").is_err());
        let text = "Привет\n世界 & +";
        let url = Url::parse(&translation_url(text, "zh-CN").unwrap()).unwrap();
        assert_eq!(
            url.query_pairs().find(|(k, _)| k == "text").unwrap().1,
            text
        );
        assert_eq!(
            url.query_pairs().find(|(k, _)| k == "tl").unwrap().1,
            "zh-CN"
        );
    }
}
