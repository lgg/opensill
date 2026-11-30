use serde::{Deserialize, Serialize};
use url::Url;
use base64::{engine::general_purpose::STANDARD, Engine};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextKind { Empty, Text, Url, Path, Json }

pub fn classify(text: &str) -> ContextKind {
    let s = text.trim();
    if s.is_empty() { return ContextKind::Empty; }
    if let Ok(u) = Url::parse(s) {
        if matches!(u.scheme(), "https" | "http") && u.host_str().is_some() {
            return ContextKind::Url;
        }
    }
    let b = s.as_bytes();
    if (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/'))
        || s.starts_with("\\\\") || s.starts_with('/') { return ContextKind::Path; }
    if matches!(s.as_bytes().first(), Some(b'{') | Some(b'[')) &&
        serde_json::from_str::<serde_json::Value>(s).is_ok() { return ContextKind::Json; }
    ContextKind::Text
}

pub fn translation_url(text: &str, target: &str) -> Result<String, String> {
    if text.trim().is_empty() || text.len() > 8_000 { return Err("Select 1–8000 bytes of text".into()); }
    if target.is_empty() || target.len() > 16 || !target.bytes().all(|c| c.is_ascii_alphabetic() || c == b'-') {
        return Err("Invalid language".into());
    }
    let mut url = Url::parse("https://translate.google.com/").map_err(|e| e.to_string())?;
    url.query_pairs_mut().append_pair("sl", "auto").append_pair("tl", target).append_pair("text", text).append_pair("op", "translate");
    Ok(url.to_string())
}

pub fn safe_http_url(s: &str) -> Result<String, String> {
    let url = Url::parse(s.trim()).map_err(|e| e.to_string())?;
    if !matches!(url.scheme(), "https" | "http") || url.host_str().is_none() || !url.username().is_empty() || url.password().is_some() {
        return Err("Only HTTP(S) URLs without credentials are supported".into());
    }
    Ok(url.to_string())
}

pub fn transform(text: &str, action: &str) -> Result<String, String> {
    match action {
        "json" => serde_json::from_str::<serde_json::Value>(text)
            .and_then(|v| serde_json::to_string_pretty(&v)).map_err(|e| e.to_string()),
        "base64_encode" => Ok(STANDARD.encode(text)),
        "base64_decode" => String::from_utf8(STANDARD.decode(text.trim()).map_err(|e| e.to_string())?).map_err(|e| e.to_string()),
        _ => Err("Unknown transformation".into())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect { pub x: i32, pub y: i32, pub width: u32, pub height: u32 }

/// Bottom overlay within physical work area; DPI only scales the logical bar height.
pub fn panel_rect(work: Rect, scale: f64, logical_height: u32) -> Option<Rect> {
    if work.width == 0 || work.height == 0 || !scale.is_finite() || scale <= 0.0 { return None; }
    let height = ((logical_height as f64 * scale).round() as u32).max(1).min(work.height);
    let y = i32::try_from(i64::from(work.y) + i64::from(work.height - height)).ok()?;
    Some(Rect { x: work.x, y, width: work.width, height })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn contexts() {
        assert_eq!(classify("  "), ContextKind::Empty);
        assert_eq!(classify("https://github.com/lgg/opensill"), ContextKind::Url);
        assert_eq!(classify("C:\\Users\\me"), ContextKind::Path);
        assert_eq!(classify(r#"{"x":1}"#), ContextKind::Json);
        assert_eq!(classify("Get-ChildItem"), ContextKind::Text);
        assert!(safe_http_url("file:///C:/a.exe").is_err());
        assert!(safe_http_url("https://user:pass@example.com").is_err());
    }
    #[test] fn translation_encodes_data_not_parameters() {
        let url = Url::parse(&translation_url("a&tl=de # привет", "ru").unwrap()).unwrap();
        let pairs: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(pairs["text"], "a&tl=de # привет");
        assert_eq!(pairs["tl"], "ru");
        assert!(translation_url("", "ru").is_err());
    }
    #[test] fn transforms() {
        let b = transform("Привет", "base64_encode").unwrap();
        assert_eq!(transform(&b, "base64_decode").unwrap(), "Привет");
        assert!(transform("{bad}", "json").is_err());
        assert!(transform("?", "base64_decode").is_err());
    }
    #[test] fn mixed_dpi_and_negative_coordinates() {
        assert_eq!(panel_rect(Rect{x:-1920,y:-100,width:1920,height:1040},1.5,64), Some(Rect{x:-1920,y:844,width:1920,height:96}));
        assert_eq!(panel_rect(Rect{x:0,y:0,width:800,height:20},2.0,64).unwrap().height,20);
        assert!(panel_rect(Rect{x:0,y:0,width:0,height:100},1.0,64).is_none());
    }
}
