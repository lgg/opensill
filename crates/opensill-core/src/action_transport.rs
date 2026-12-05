//! Pure URL and HTTP destination planning shared by matching, review and dispatch.
use super::{expand, payload_fits, HttpMethod};

// WHATWG URL parsing collapses literal and percent-encoded dot segments.
// In a URL template that can silently change the intended endpoint path.
fn reject_dot_segments(value: &str) -> Result<(), String> {
    let (_, rest) = value
        .trim()
        .split_once("://")
        .ok_or("Missing URL authority")?;
    let before_query = rest.split(['?', '#']).next().unwrap_or("");
    if let Some((_, path)) = before_query.split_once('/') {
        if path.split('/').any(|segment| {
            let decoded = percent_encoding::percent_decode_str(segment).collect::<Vec<_>>();
            decoded.as_slice() == b"." || decoded.as_slice() == b".."
        }) {
            return Err("URL action cannot contain a dot path segment; use a query parameter for arbitrary text".into());
        }
    }
    Ok(())
}

pub(super) fn validate_url_template(template: &str) -> Result<url::Origin, String> {
    if template.len() > 4096 || template.chars().any(char::is_control) {
        return Err("Invalid URL template".into());
    }
    let (_, rest) = template
        .split_once("://")
        .ok_or("URL template needs an explicit HTTP(S) scheme")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains(['{', '}', '\\']) {
        return Err("URL template must have a fixed host and port".into());
    }
    let probe = template
        .replace("{selection}", "example")
        .replace("{file}", "example")
        .replace("{files}", "example");
    reject_dot_segments(&probe)?;
    let probe = crate::safe_http_url(&probe)?;
    Ok(url::Url::parse(&probe).map_err(|e| e.to_string())?.origin())
}

pub fn render_url(template: &str, text: &str) -> Result<String, String> {
    if text.len() > 8000 {
        return Err("Text too long for URL".into());
    }
    render_url_files(template, text, &[])
}

pub fn render_url_files(template: &str, text: &str, files: &[String]) -> Result<String, String> {
    let origin = validate_url_template(template)?;
    let encode = |s: &str| {
        percent_encoding::utf8_percent_encode(s, percent_encoding::NON_ALPHANUMERIC).to_string()
    };
    if !payload_fits(text, files, 8000) {
        return Err("URL input too long or contains NUL".into());
    }
    let encoded = encode(text);
    let files: Vec<_> = files.iter().map(|s| encode(s)).collect();
    let expanded = expand(template, &encoded, &files, 32768)?.replace('\n', "%0A");
    reject_dot_segments(&expanded)?;
    let rendered = crate::safe_http_url(&expanded)?;
    if url::Url::parse(&rendered)
        .map_err(|e| e.to_string())?
        .origin()
        != origin
    {
        return Err("Rendered URL changed its destination".into());
    }
    Ok(rendered)
}

/// Exact native approval text and destination, shared by matching, preview
/// and dispatch. A URL too long for the native dialog is not actionable.
pub fn reviewed_url(
    template: &str,
    text: &str,
    files: &[String],
) -> Result<(String, String), String> {
    let url = render_url_files(template, text, files)?;
    let preview = format!("Open this URL?\n{url}");
    if !crate::reviewable_confirmation(&preview)
        || preview.encode_utf16().count() > 3000
        || preview.lines().count() > 32
    {
        return Err("URL is too long or ambiguous for native review".into());
    }
    Ok((url, preview))
}

pub fn http_url(value: &str) -> Result<url::Url, String> {
    if value.len() > 4096
        || value
            .chars()
            .any(|c| c.is_control() || crate::hidden_review_char(c))
    {
        return Err("Invalid HTTP URL".into());
    }
    let (_, rest) = value
        .split_once("://")
        .ok_or("HTTP action needs an explicit HTTP(S) authority")?;
    if rest
        .split(['/', '?', '#'])
        .next()
        .is_none_or(|s| s.is_empty() || s.contains('@'))
        || value.contains('\\')
    {
        return Err("Invalid HTTP authority or credentials".into());
    }
    let u = url::Url::parse(value).map_err(|e| e.to_string())?;
    let loopback = matches!(
        u.host_str(),
        Some("localhost" | "127.0.0.1" | "[::1]" | "::1")
    );
    if !(u.scheme() == "https" || u.scheme() == "http" && loopback)
        || u.host_str().is_none()
        || !u.username().is_empty()
        || u.password().is_some()
        || u.fragment().is_some()
    {
        return Err(
            "HTTP actions require HTTPS or loopback HTTP, without credentials or fragment".into(),
        );
    }
    Ok(u)
}

/// Build the same GET destination used by native dispatch. POST keeps its
/// configured URL and sends the sample as a JSON body instead.
pub fn http_destination(
    value: &str,
    method: HttpMethod,
    text: &str,
    files: &[String],
) -> Result<url::Url, String> {
    let mut url = http_url(value)?;
    if !payload_fits(text, files, 64 * 1024) {
        return Err("HTTP action input too large or contains NUL".into());
    }
    if method == HttpMethod::Get {
        url.query_pairs_mut().append_pair("selection", text);
        for file in files {
            url.query_pairs_mut().append_pair("file", file);
        }
        if url.as_str().len() > 32768 {
            return Err("GET URL too long; configure a POST action".into());
        }
    }
    Ok(url)
}

/// Exact HTTP review and destination used by matching, preview and dispatch.
pub fn reviewed_http(
    value: &str,
    method: HttpMethod,
    text: &str,
    files: &[String],
) -> Result<(url::Url, String), String> {
    let configured = http_url(value)?;
    let (verb, placement) = match method {
        HttpMethod::Get => ("GET", "URL query parameters (may appear in server logs)"),
        HttpMethod::Post => ("POST", "JSON request body"),
    };
    let approval = format!(
        "Send captured text ({} bytes) and {} file paths?\n\nMethod: {verb}\nConfigured endpoint: {configured}\nInput is sent as {placement}. No file contents or image bytes are included.",
        text.len(), files.len()
    );
    if !crate::reviewable_confirmation(&approval)
        || approval.encode_utf16().count() > 3000
        || approval.lines().count() > 32
    {
        return Err("HTTP endpoint is too long or ambiguous for native review".into());
    }
    Ok((http_destination(value, method, text, files)?, approval))
}
