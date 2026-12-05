//! Pure one-shot JSON-RPC v1 framing. No process or OS access.
use serde_json::{json, Value};
pub const LIMIT: usize = 256 * 1024;
pub fn request(
    method: &str,
    text: &str,
    application: &str,
    files: &[String],
) -> Result<Vec<u8>, String> {
    if method.is_empty()
        || method.len() > 64
        || !method
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
    {
        return Err("Invalid plugin method".into());
    }
    if application.len() > 260
        || application
            .chars()
            .any(|c| c.is_control() || crate::hidden_review_char(c))
        || !crate::actions::payload_fits(text, files, 64 * 1024)
    {
        return Err("Plugin input too large or contains invalid characters".into());
    }
    let bytes=serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":{"selection":text,"application":application,"files":files}})).map_err(|_|"Cannot encode plugin input")?;
    if bytes.len() > LIMIT {
        return Err("Encoded plugin input exceeds limit".into());
    }
    Ok(bytes)
}
pub fn response(bytes: &[u8]) -> Result<String, String> {
    if bytes.len() > LIMIT {
        return Err("Plugin output exceeds 256 KiB".into());
    }
    let v: Value = serde_json::from_slice(bytes).map_err(|_| "Invalid plugin JSON-RPC response")?;
    if v.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
        || v.get("id").and_then(Value::as_i64) != Some(1)
    {
        return Err("Mismatched plugin response".into());
    }
    if v.get("error").is_some() {
        return Err("Plugin reported an error".into());
    }
    v.pointer("/result/text")
        .and_then(Value::as_str)
        .filter(|s| s.len() <= LIMIT && !s.contains('\0'))
        .map(str::to_owned)
        .ok_or("Plugin result must contain text".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn request_preserves_unicode_literal_data_and_paths() {
        let bytes = request(
            "transform",
            "Привет\n{selection}",
            "editor.exe",
            &[r"C:\My File.txt".into()],
        )
        .unwrap();
        let data: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(data["jsonrpc"], "2.0");
        assert_eq!(data["id"], 1);
        assert_eq!(data["params"]["selection"], "Привет\n{selection}");
        assert_eq!(data["params"]["files"][0], r"C:\My File.txt");
    }
    #[test]
    fn encoded_budget_and_invalid_method_are_checked_before_dispatch() {
        assert!(request("bad method", "x", "", &[]).is_err());
        assert!(request("x", "a\0b", "", &[]).is_err());
        assert!(request("x", "x", "editor\n.exe", &[]).is_err());
        assert!(request("x", &"\u{1}".repeat(64 * 1024), "", &[]).is_err());
        assert!(request("x", &"a".repeat(64 * 1024), "", &[]).is_ok());
    }
    #[test]
    fn rejects_invalid_envelopes_and_overbudget_results() {
        assert_eq!(
            response(br#"{"jsonrpc":"2.0","id":1,"result":{"text":"ok"}}"#).unwrap(),
            "ok"
        );
        for bad in [
            br#"{"jsonrpc":"2.0","id":2,"result":{"text":"ok"}}"#.as_slice(),
            br#"{"jsonrpc":"2.0","id":1,"error":null,"result":{"text":"ok"}}"#,
            br#"{"jsonrpc":"2.0","id":1,"result":{"text":"\u0000"}}"#,
            br#"{"jsonrpc":"2.0","id":1,"result":{}}"#,
        ] {
            assert!(response(bad).is_err());
        }
        assert!(response(&vec![b' '; LIMIT + 1]).is_err());
    }
}

#[cfg(test)]
mod example_tests {
    use super::*;
    #[test]
    fn checked_in_example_manifest_matches_protocol() {
        use crate::actions::{preview_rule, Action, InputSource, Manifest, RuleSample};
        let m: Manifest =
            serde_json::from_str(include_str!("../../../examples/plugins/rpc-example.json"))
                .unwrap();
        m.validate_authoring().unwrap();
        assert!(!m.enabled);
        let sample = RuleSample {
            text: "Привет".into(),
            executable: "editor.exe".into(),
            files: vec![],
            source: Some(InputSource::Selection),
            image: false,
        };
        assert_eq!(
            preview_rule(&m.actions[0], &sample).unwrap().plan.unwrap()["method"],
            "transform"
        );
        assert!(!preview_rule(&m.actions[1], &sample).unwrap().matches);
        let files = RuleSample {
            text: String::new(),
            files: vec!["C:/a.txt".into()],
            source: Some(InputSource::Clipboard),
            ..sample
        };
        assert!(preview_rule(&m.actions[1], &files).unwrap().matches);
        for rule in &m.actions {
            let Action::Rpc { method, .. } = &rule.action else {
                panic!("expected RPC")
            };
            assert!(request(method, &files.text, &files.executable, &files.files).is_ok());
        }
    }
}
