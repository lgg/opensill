//! Declarative extension format. No filesystem, process or network authority in core.
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
pub type CompiledPattern = Regex;
use crate::ContextKind;
#[path = "action_transport.rs"]
mod transport;
use transport::validate_url_template;
pub use transport::{
    http_destination, http_url, render_url, render_url_files, reviewed_http, reviewed_url,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Trigger {
    Always,
    Kind { kind: ContextKind },
    TextRegex { pattern: String },
    Application { executable: String },
    FileExtension { extension: String },
    HasPaths,
    HasImage,
    Source { source: InputSource },
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum InputSource {
    Selection,
    Clipboard,
}
/// Context capabilities, not extra authority or a new data transport.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InputFacts {
    pub source: Option<InputSource>,
    pub image: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    Url {
        template: String,
    },
    Program {
        executable: String,
        args: Vec<String>,
    },
    PowerShell {
        template: String,
    },
    Copy {
        template: String,
    },
    Ai {
        instruction: String,
    },
    Http {
        url: String,
        method: HttpMethod,
    },
    Shortcut {
        chord: String,
    },
    Rpc {
        executable: String,
        args: Vec<String>,
        method: String,
    },
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HttpMethod {
    Get,
    Post,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Rule {
    pub id: String,
    pub name: String,
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    pub trigger: Trigger,
    pub action: Action,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Manifest {
    pub schema: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    pub actions: Vec<Rule>,
}
fn enabled_by_default() -> bool {
    true
}
pub fn compile_pattern(pattern: &str) -> Result<Regex, String> {
    if pattern.len() > 512 {
        return Err("Regex too long".into());
    }
    RegexBuilder::new(pattern)
        .size_limit(256 * 1024)
        .dfa_size_limit(128 * 1024)
        .build()
        .map_err(|e| e.to_string())
}
pub struct Context<'a> {
    pub text: &'a str,
    pub kind: ContextKind,
    pub executable: &'a str,
}
/// A selected or copied path represented as text is a first-class path
/// input, not a claim that the file exists. Explicit clipboard file lists
/// take precedence; never combine two different selections.
pub fn effective_paths<'a>(
    text: &str,
    kind: ContextKind,
    files: &'a [String],
) -> std::borrow::Cow<'a, [String]> {
    if !files.is_empty() {
        return std::borrow::Cow::Borrowed(files);
    }
    if kind == ContextKind::Path && crate::classify(text) == ContextKind::Path {
        let path = crate::unquote_path(text);
        if !path.is_empty() && !path.chars().any(char::is_control) {
            return std::borrow::Cow::Owned(vec![path.to_owned()]);
        }
    }
    std::borrow::Cow::Borrowed(files)
}
fn requires_single_path(action: &Action) -> bool {
    match action {
        Action::Url { template } | Action::Copy { template } => template.contains("{file}"),
        Action::Program { args, .. } => args.iter().any(|arg| arg.contains("{file}")),
        _ => false,
    }
}
/// Shared input budgets for catalog matching and dispatch. Fixed commands
/// without input arguments remain usable even when the clipboard is large.
pub fn payload_fits(text: &str, paths: &[String], limit: usize) -> bool {
    text.len() <= limit
        && !text.contains('\0')
        && paths.len() <= 100
        && paths
            .iter()
            .try_fold(0usize, |sum, path| {
                if path.contains('\0') {
                    None
                } else {
                    sum.checked_add(path.len())
                }
            })
            .is_some_and(|sum| sum <= limit)
}
/// Lexical Windows MVP validation only; native dispatch still checks the
/// existing drive, canonical executable and directory immediately before use.
/// Keep legacy settings structurally loadable so unusable rules can be edited.
fn executable_syntax(value: &str) -> bool {
    let b = value.as_bytes();
    if b.len() < 7
        || b.len() > 1024
        || !b[0].is_ascii_alphabetic()
        || b[1] != b':'
        || !matches!(b[2], b'\\' | b'/')
        || !value.to_ascii_lowercase().ends_with(".exe")
        || value
            .chars()
            .any(|c| c.is_control() || crate::hidden_review_char(c))
        || ["{selection}", "{file}", "{files}"]
            .iter()
            .any(|token| value.contains(*token))
    {
        return false;
    }
    value[3..].split(['\\', '/']).all(|name| {
        if name.is_empty()
            || name.ends_with([' ', '.'])
            || name
                .chars()
                .any(|c| matches!(c, ':' | '<' | '>' | '"' | '|' | '?' | '*'))
        {
            return false;
        }
        let stem = name
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end_matches(' ')
            .to_ascii_uppercase();
        !matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) && !["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(*prefix).is_some_and(|suffix| {
                matches!(
                    suffix,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        })
    })
}
fn input_available(action: &Action, text: &str, paths: &[String], executable: &str) -> bool {
    if requires_single_path(action) && paths.len() != 1 {
        return false;
    }
    match action {
        Action::Ai { instruction } => {
            !text.trim().is_empty()
                && !instruction.trim().is_empty()
                && payload_fits(text, &[], 64 * 1024)
        }
        Action::Http { url, method } => reviewed_http(url, *method, text, paths).is_ok(),
        Action::Rpc {
            executable: program,
            args,
            method,
        } => {
            executable_syntax(program)
                && args.iter().all(|arg| crate::reviewable_confirmation(arg))
                && crate::rpc::request(method, text, executable, paths).is_ok()
        }
        Action::Url { template } => reviewed_url(template, text, paths).is_ok(),
        Action::Copy { template } => {
            payload_fits(text, paths, 64 * 1024)
                && expand(template, text, paths, 128 * 1024).is_ok_and(|value| !value.is_empty())
        }
        Action::Program { executable, args } => {
            executable_syntax(executable)
                && (args.is_empty()
                    || payload_fits(text, paths, 64 * 1024)
                        && program_arguments(args, text, paths).is_ok())
        }
        Action::Shortcut { .. } => {
            !executable.is_empty() && crate::reviewable_confirmation(executable)
        }
        _ => true,
    }
}
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
}
impl Rule {
    pub fn validate(&self) -> Result<(), String> {
        if !valid_id(&self.id)
            || self.name.trim().is_empty()
            || self.name.len() > 80
            || self.name.chars().any(char::is_control)
        {
            return Err("Invalid action ID or name".into());
        }
        match &self.trigger {
            Trigger::TextRegex { pattern } => {
                compile_pattern(pattern)?;
            }
            Trigger::Application { executable } => {
                if executable.is_empty()
                    || executable.len() > 260
                    || executable.chars().any(char::is_control)
                    || executable.contains(['\\', '/'])
                {
                    return Err("Invalid application".into());
                }
            }
            Trigger::FileExtension { extension } => {
                if extension.is_empty()
                    || extension.len() > 16
                    || !extension.bytes().all(|b| b.is_ascii_alphanumeric())
                {
                    return Err("Invalid extension (without dot)".into());
                }
            }
            _ => {}
        }
        match &self.action {
            Action::Url { template } => {
                validate_url_template(template)?;
            }
            Action::Program { executable, args } => {
                if executable.is_empty()
                    || executable.len() > 1024
                    || executable.chars().any(char::is_control)
                    || ["{selection}", "{file}", "{files}"]
                        .iter()
                        .any(|t| executable.contains(*t))
                    || args.len() > 32
                    || args.iter().any(|a| a.len() > 4096 || a.contains('\0'))
                {
                    return Err("Invalid program or argument list".into());
                }
            }
            Action::PowerShell { template } => {
                if ["{selection}", "{files}", "{file}"]
                    .iter()
                    .any(|t| template.contains(*t))
                    || template.len() > 500
                    || !crate::reviewable_command(template)
                {
                    return Err("PowerShell templates must be fixed scripts of up to 500 bytes; use Program arguments for dynamic text".into());
                }
            }
            Action::Http { url, .. } => {
                if url.len() > 4096 {
                    return Err("HTTP URL too long".into());
                }
                http_url(url)?;
            }
            Action::Shortcut { chord } => {
                parse_chord(chord)?;
            }
            Action::Rpc {
                executable,
                args,
                method,
            } => {
                if executable.is_empty()
                    || executable.len() > 1024
                    || executable.chars().any(char::is_control)
                    || args.len() > 16
                    || args.iter().any(|a| a.len() > 1024 || a.contains('\0'))
                    || !valid_id(method)
                {
                    return Err("Invalid RPC action".into());
                }
            }
            Action::Copy { template }
            | Action::Ai {
                instruction: template,
            } => {
                if template.is_empty() || template.len() > 4096 || template.contains('\0') {
                    return Err("Invalid template".into());
                }
            }
        }
        Ok(())
    }
    pub fn validate_authoring(&self) -> Result<(), String> {
        self.validate()?;
        if self.name.chars().any(crate::hidden_review_char) {
            return Err("Action name contains hidden or ambiguous characters".into());
        }
        match &self.action{
            Action::Program{executable,..}|Action::Rpc{executable,..} if !executable_syntax(executable)=>Err("Choose an unambiguous absolute Windows .exe path, not a command, UNC path or device".into()),
            _=>Ok(())
        }
    }
    pub fn matches(&self, c: &Context<'_>) -> bool {
        let compiled = match &self.trigger {
            Trigger::TextRegex { pattern } => compile_pattern(pattern).ok(),
            _ => None,
        };
        self.matches_compiled(c, compiled.as_ref())
    }
    pub fn matches_compiled(&self, c: &Context<'_>, compiled: Option<&Regex>) -> bool {
        self.matches_files(c, compiled, &[])
    }
    pub fn matches_files(
        &self,
        c: &Context<'_>,
        compiled: Option<&Regex>,
        files: &[String],
    ) -> bool {
        self.matches_with_facts(c, compiled, files, InputFacts::default())
    }
    pub fn matches_with_facts(
        &self,
        c: &Context<'_>,
        compiled: Option<&Regex>,
        files: &[String],
        facts: InputFacts,
    ) -> bool {
        if !self.enabled || self.name.chars().any(crate::hidden_review_char) {
            return false;
        }
        let paths = effective_paths(c.text, c.kind, files);
        // Cheap condition checks precede potentially expensive expansion or
        // URL encoding. The desktop caches this result across all panels.
        let triggered = match &self.trigger {
            Trigger::Always => true,
            Trigger::Kind { kind } => *kind == c.kind,
            Trigger::TextRegex { .. } => {
                !c.text.is_empty() && compiled.is_some_and(|r| r.is_match(c.text))
            }
            Trigger::Application { executable } => {
                !c.executable.is_empty() && executable.eq_ignore_ascii_case(c.executable)
            }
            Trigger::FileExtension { extension } => paths
                .iter()
                .any(|path| crate::builtins::has_extension(path, &[extension.as_str()])),
            Trigger::HasPaths => !paths.is_empty(),
            Trigger::HasImage => facts.image && facts.source == Some(InputSource::Clipboard),
            Trigger::Source { source } => {
                facts.source == Some(*source)
                    && (c.kind != ContextKind::Empty || !paths.is_empty() || facts.image)
            }
        };
        triggered && input_available(&self.action, c.text, &paths, c.executable)
    }
}
impl Manifest {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != 1
            || !valid_id(&self.id)
            || self.name.trim().is_empty()
            || self.name.len() > 100
            || self.name.chars().any(char::is_control)
            || self.version.trim().is_empty()
            || self.version.len() > 40
            || self.version.chars().any(char::is_control)
            || self.actions.len() > 40
        {
            return Err("Unsupported manifest".into());
        }
        let mut ids = std::collections::HashSet::new();
        for r in &self.actions {
            r.validate()?;
            if !ids.insert(&r.id) {
                return Err("Duplicate action ID".into());
            }
        }
        Ok(())
    }
    pub fn validate_authoring(&self) -> Result<(), String> {
        self.validate()?;
        for rule in &self.actions {
            rule.validate_authoring()
                .map_err(|e| format!("Action {}: {e}", rule.id))?;
        }
        Ok(())
    }
}
/// Check activation without preventing unrelated settings changes or removal
/// of legacy invalid entries. A disabled entry can remain until corrected.
pub fn validate_active_catalog(rules: &[Rule], plugins: &[Manifest]) -> Result<(), String> {
    for rule in rules
        .iter()
        .chain(
            plugins
                .iter()
                .filter(|p| p.enabled)
                .flat_map(|p| p.actions.iter()),
        )
        .filter(|r| r.enabled)
    {
        rule.validate_authoring()
            .map_err(|e| format!("Action {}: {e}", rule.id))?;
    }
    Ok(())
}
pub fn substitute(template: &str, text: &str) -> Result<String, String> {
    if text.len() > 64 * 1024 {
        return Err("Selection too long".into());
    }
    expand(template, text, &[], 128 * 1024)
}
/// Bound expansion before allocation; replacements are not recursively expanded.
pub fn expand(
    template: &str,
    text: &str,
    files: &[String],
    limit: usize,
) -> Result<String, String> {
    if template.len() > 4096
        || text.len() > 64 * 1024
        || files.len() > 100
        || template.contains('\0')
        || text.contains('\0')
        || files.iter().any(|s| s.contains('\0'))
    {
        return Err("Invalid template input".into());
    }
    let joined_len = files
        .iter()
        .try_fold(files.len().saturating_sub(1), |n, s| n.checked_add(s.len()))
        .ok_or("File list too long")?;
    if joined_len > 64 * 1024 {
        return Err("File list too long".into());
    }
    let joined = files.join("\n");
    let mut result = String::new();
    let mut rest = template;
    while !rest.is_empty() {
        let next = ["{selection}", "{files}", "{file}"]
            .iter()
            .filter_map(|token| rest.find(*token).map(|pos| (pos, *token)))
            .min_by_key(|(pos, _)| *pos);
        let Some((pos, token)) = next else {
            if result.len().saturating_add(rest.len()) > limit {
                return Err("Expanded value too long".into());
            }
            result.push_str(rest);
            break;
        };
        let replacement = match token {
            "{selection}" => text,
            "{files}" => joined.as_str(),
            "{file}" => {
                if files.len() != 1 {
                    return Err("This action requires exactly one file".into());
                }
                files[0].as_str()
            }
            _ => unreachable!(),
        };
        if result
            .len()
            .saturating_add(pos)
            .saturating_add(replacement.len())
            > limit
        {
            return Err("Expanded value too long".into());
        }
        result.push_str(&rest[..pos]);
        result.push_str(replacement);
        rest = &rest[pos + token.len()..];
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn url_escapes_injection() {
        let s = render_url("https://example.org/?q={selection}", "a&x=2").unwrap();
        assert_eq!(url::Url::parse(&s).unwrap().query_pairs().count(), 1);
    }
    #[test]
    fn fixed_shell_only() {
        let mut r = Rule {
            id: "r".into(),
            name: "test".into(),
            enabled: true,
            trigger: Trigger::Always,
            action: Action::PowerShell {
                template: "echo {selection}".into(),
            },
        };
        assert!(r.validate().is_err());
        r.action = Action::PowerShell {
            template: "Get-Date".into(),
        };
        assert!(r.validate().is_ok());
    }
    #[test]
    fn regex_match() {
        let r = Rule {
            id: "r".into(),
            name: "test".into(),
            enabled: true,
            trigger: Trigger::TextRegex {
                pattern: "^https:".into(),
            },
            action: Action::Copy {
                template: "{selection}".into(),
            },
        };
        assert!(r.matches(&Context {
            text: "https://example.org",
            kind: ContextKind::Url,
            executable: "chrome.exe"
        }));
    }
}

/// Expand arguments under an aggregate budget instead of permitting 32
/// independent 128 KiB allocations before rejecting an unreviewable command.
pub fn program_arguments(
    args: &[String],
    text: &str,
    files: &[String],
) -> Result<Vec<String>, String> {
    let mut remaining = 128 * 1024usize;
    let mut result = Vec::with_capacity(args.len());
    for arg in args {
        let value = expand(arg, text, files, remaining)?;
        remaining = remaining
            .checked_sub(value.len())
            .ok_or("Expanded arguments too long")?;
        if !crate::reviewable_confirmation(&value) {
            return Err("Executable arguments contain hidden or ambiguous characters".into());
        }
        result.push(value);
    }
    Ok(result)
}
/// Explicit, synthetic input only. This API has no clipboard, filesystem,
/// process, network or OS authority.
#[derive(Deserialize)]
pub struct RuleSample {
    pub text: String,
    pub executable: String,
    pub files: Vec<String>,
    pub source: Option<InputSource>,
    pub image: bool,
}
#[derive(Debug, Serialize)]
pub struct RulePreview {
    pub kind: ContextKind,
    pub matches: bool,
    pub message: String,
    pub plan: Option<serde_json::Value>,
}
pub fn preview_rule(rule: &Rule, sample: &RuleSample) -> Result<RulePreview, String> {
    use serde_json::json;
    rule.validate_authoring()?;
    if !payload_fits(&sample.text, &sample.files, 8192)
        || sample.files.len() > 20
        || sample.executable.len() > 260
        || sample
            .executable
            .chars()
            .any(|c| c.is_control() || crate::hidden_review_char(c))
        || sample.executable.contains(['\\', '/'])
    {
        return Err(
            "Sample must contain at most 8 KiB of text/paths, 20 paths and an executable basename"
                .into(),
        );
    }
    if sample.image && sample.source != Some(InputSource::Clipboard) {
        return Err("Sample image availability requires clipboard source".into());
    }
    if !sample.files.is_empty() && sample.source != Some(InputSource::Clipboard) {
        return Err(
            "Sample file lists require clipboard source; put a single selected path in text".into(),
        );
    }
    let kind = crate::classify(&sample.text);
    let ctx = Context {
        text: &sample.text,
        kind,
        executable: &sample.executable,
    };
    let compiled = match &rule.trigger {
        Trigger::TextRegex { pattern } => Some(compile_pattern(pattern)?),
        _ => None,
    };
    let matches = rule.matches_with_facts(
        &ctx,
        compiled.as_ref(),
        &sample.files,
        InputFacts {
            source: sample.source,
            image: sample.image,
        },
    );
    if !matches {
        return Ok(RulePreview {
            kind,
            matches,
            message: if rule.enabled {
                "Condition or required input does not match"
            } else {
                "Action is disabled"
            }
            .into(),
            plan: None,
        });
    }
    let text = &sample.text;
    let paths = effective_paths(text, kind, &sample.files);
    let files = paths.as_ref();
    let plan = match &rule.action {
        Action::Url { template } => json!({"url":reviewed_url(template,text,files)?.0}),
        Action::Copy { template } => json!({"text":expand(template,text,files,128*1024)?}),
        Action::Program { executable, args } => {
            json!({"executable":executable,"args":program_arguments(args,text,files)?})
        }
        Action::PowerShell { template } => json!({"command":template}),
        Action::Ai { instruction } => json!({"instruction":instruction,"text":text}),
        Action::Http { url, method } => {
            let (destination, _) = reviewed_http(url, *method, text, files)?;
            if *method == HttpMethod::Get {
                json!({"method":method,"url":destination.as_str()})
            } else {
                json!({"method":method,"url":destination.as_str(),"body":{"selection":text,"files":files}})
            }
        }
        Action::Shortcut { chord } => json!({"chord":chord,"target_application":sample.executable}),
        Action::Rpc {
            executable,
            args,
            method,
        } => {
            json!({"executable":executable,"args":args,"method":method,"selection":text,"application":sample.executable,"files":files})
        }
    };
    Ok(RulePreview {
        kind,
        matches,
        message: "Sample matches. Runtime target, file, consent and provider checks still apply."
            .into(),
        plan: Some(plan),
    })
}
#[cfg(test)]
mod preview_tests {
    use super::*;
    fn rule(action: Action) -> Rule {
        Rule {
            id: "r".into(),
            name: "Preview".into(),
            enabled: true,
            trigger: Trigger::Always,
            action,
        }
    }
    fn sample(text: &str) -> RuleSample {
        RuleSample {
            text: text.into(),
            executable: "editor.exe".into(),
            files: vec![],
            source: Some(InputSource::Selection),
            image: false,
        }
    }
    #[test]
    fn preview_uses_exact_matching_and_url_encoding() {
        let mut r = rule(Action::Url {
            template: "https://example.org/?q={selection}".into(),
        });
        r.trigger = Trigger::Application {
            executable: "EDITOR.EXE".into(),
        };
        let result = preview_rule(&r, &sample("a&x=1")).unwrap();
        assert!(result.matches);
        assert_eq!(
            result.plan.unwrap()["url"],
            "https://example.org/?q=a%26x%3D1"
        );
        r.enabled = false;
        let disabled = preview_rule(&r, &sample("a")).unwrap();
        assert!(!disabled.matches && disabled.plan.is_none());
    }
    #[test]
    fn preview_paths_and_literal_rpc_args() {
        let r = rule(Action::Copy {
            template: "{file}".into(),
        });
        assert_eq!(
            preview_rule(&r, &sample("C:/a.txt")).unwrap().plan.unwrap()["text"],
            "C:/a.txt"
        );
        let mut s = sample("");
        s.source = Some(InputSource::Clipboard);
        s.files = vec!["C:/a.txt".into(), "C:/b.txt".into()];
        assert!(!preview_rule(&r, &s).unwrap().matches);
        let rpc = rule(Action::Rpc {
            executable: "C:/tool.exe".into(),
            args: vec!["{selection}".into()],
            method: "transform".into(),
        });
        assert_eq!(
            preview_rule(&rpc, &s).unwrap().plan.unwrap()["args"][0],
            "{selection}"
        );
    }
    #[test]
    fn http_preview_matches_dispatch_and_rejects_bad_samples() {
        let r = rule(Action::Http {
            url: "https://example.org/?fixed=1".into(),
            method: HttpMethod::Get,
        });
        let s = sample("a&b");
        assert_eq!(
            preview_rule(&r, &s).unwrap().plan.unwrap()["url"],
            http_destination("https://example.org/?fixed=1", HttpMethod::Get, "a&b", &[])
                .unwrap()
                .as_str()
        );
        let mut bad = sample("hello");
        bad.image = true;
        assert!(preview_rule(&r, &bad).is_err());
        assert!(preview_rule(&r, &sample(&"x".repeat(8193))).is_err());
    }
    #[test]
    fn expanded_program_arguments_have_aggregate_budget_and_preserve_boundaries() {
        assert_eq!(
            program_arguments(&["{selection}".into(), "--flag".into()], "a b", &[]).unwrap(),
            ["a b", "--flag"]
        );
        assert!(program_arguments(&[], "", &[]).is_ok());
        let args = vec!["{selection}".into(); 3];
        assert!(program_arguments(&args, &"x".repeat(64 * 1024), &[]).is_err());
        assert!(program_arguments(&["{selection}".into()], "a\u{202e}b", &[]).is_err());
    }
}
/// Win32 virtual-key codes, kept as plain numbers in the independent core.
pub fn parse_chord(chord: &str) -> Result<Vec<u16>, String> {
    let parts: Vec<_> = chord.split('+').map(str::trim).collect();
    if parts.len() < 2 || parts.len() > 5 {
        return Err("Use a modifier plus a key, e.g. Ctrl+Alt+M".into());
    }
    let mut out = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        let k = p.to_ascii_uppercase();
        let code = if i + 1 < parts.len() {
            match k.as_str() {
                "CTRL" => 0x11,
                "ALT" => 0x12,
                "SHIFT" => 0x10,
                "WIN" => 0x5b,
                _ => return Err("Unknown modifier".into()),
            }
        } else if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() {
            u16::from(k.as_bytes()[0])
        } else if let Some(n) = k
            .strip_prefix('F')
            .and_then(|v| v.parse::<u16>().ok())
            .filter(|v| (1..=24).contains(v))
        {
            0x70 + n - 1
        } else {
            match k.as_str() {
                "SPACE" => 0x20,
                "ENTER" => 0x0d,
                "ESC" => 0x1b,
                _ => return Err("Unsupported shortcut key".into()),
            }
        };
        if out.contains(&code) {
            return Err("Duplicate modifier".into());
        }
        out.push(code);
    }
    Ok(out)
}
#[cfg(test)]
mod extra_tests {
    use super::*;
    #[test]
    fn key_parser() {
        assert_eq!(parse_chord("Ctrl+Alt+M").unwrap(), vec![0x11, 0x12, 0x4d]);
        assert!(parse_chord("Ctrl+Ctrl+M").is_err());
        assert!(parse_chord("M").is_err());
    }
    #[test]
    fn http_tls() {
        assert!(http_url("https://example.org").is_ok());
        assert!(http_url("http://192.168.1.1").is_err());
        assert!(http_url("http://localhost:9000").is_ok());
        for v in [
            "https:example.org",
            "https:///example.org",
            "https://example.org\\path",
        ] {
            assert!(http_url(v).is_err(), "{v}");
        }
    }
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;
    #[test]
    fn legacy_rules_enabled_by_default() {
        let r:Rule=serde_json::from_str(r#"{"id":"x","name":"X","trigger":{"type":"always"},"action":{"type":"copy","template":"{selection}"}}"#).unwrap();
        assert!(r.enabled);
        assert!(r.matches(&Context {
            text: "a",
            kind: ContextKind::Text,
            executable: ""
        }));
        let r = Rule {
            enabled: false,
            ..r
        };
        assert!(!r.matches(&Context {
            text: "a",
            kind: ContextKind::Text,
            executable: ""
        }));
    }
    #[test]
    fn quoted_file_extensions() {
        let r = Rule {
            id: "x".into(),
            name: "X".into(),
            enabled: true,
            trigger: Trigger::FileExtension {
                extension: "png".into(),
            },
            action: Action::Copy {
                template: "{selection}".into(),
            },
        };
        assert!(r.matches(&Context {
            text: r#""C:\My File.PNG""#,
            kind: ContextKind::Path,
            executable: "explorer.exe"
        }));
    }
}

#[cfg(test)]
mod file_rule_tests {
    use super::*;
    #[test]
    fn matches_multi_file_and_rejects_directory_suffix() {
        let r = Rule {
            id: "r".into(),
            name: "file".into(),
            enabled: true,
            trigger: Trigger::FileExtension {
                extension: "png".into(),
            },
            action: Action::Copy {
                template: "{files}".into(),
            },
        };
        let c = Context {
            text: "",
            kind: ContextKind::Empty,
            executable: "explorer.exe",
        };
        assert!(r.matches_files(&c, None, &["C:\\a.txt".into(), "C:\\b.PNG".into()]));
        assert!(!r.matches_files(&c, None, &["C:\\a.png\\folder".into()]));
    }
    #[test]
    fn expansion_is_bounded_and_not_recursive() {
        assert_eq!(
            expand("{selection}:{file}", "{file}", &["C:\\a.txt".into()], 128).unwrap(),
            "{file}:C:\\a.txt"
        );
        assert!(expand("{file}", "", &[], 128).is_err());
        assert!(expand(
            &"{selection}".repeat(300),
            &"x".repeat(8192),
            &[],
            128 * 1024
        )
        .is_err());
    }
}

#[cfg(test)]
mod url_audit_tests {
    use super::*;
    #[test]
    fn authority_is_not_a_template() {
        assert!(render_url("https://{selection}.example.org/", "test").is_err());
        assert!(render_url("https://example.org\\{selection}", "test").is_err());
        assert_eq!(
            render_url("https://example.org/{selection}", "a b").unwrap(),
            "https://example.org/a%20b"
        );
        assert!(render_url("https://example.org/?q={selection}", "a\0b").is_err());
    }
}

#[cfg(test)]
mod authority_tests {
    use super::*;
    #[test]
    fn dynamic_dot_segments_cannot_change_url_route() {
        for value in [".", ".."] {
            assert!(render_url("https://example.org/items/{selection}/details", value).is_err());
            let rendered = render_url("https://example.org/items?q={selection}", value).unwrap();
            assert_eq!(
                url::Url::parse(&rendered)
                    .unwrap()
                    .query_pairs()
                    .next()
                    .unwrap()
                    .1,
                value
            );
        }
        assert!(render_url("https://example.org/items/%2E./details", "x").is_err());
        assert!(render_url("https://example.org/items/{selection}", "a..b").is_ok());
    }
    #[test]
    fn no_dynamic_authority_even_with_whatwg_slash_normalization() {
        for template in [
            "https:///{selection}",
            "https:///{file}",
            "https://{selection}/",
            "https://example.org\\@{selection}",
        ] {
            assert!(validate_url_template(template).is_err(), "{template}");
        }
        let rendered =
            render_url("https://example.org/search?q={selection}", "//evil.test/@").unwrap();
        assert_eq!(
            url::Url::parse(&rendered).unwrap().host_str(),
            Some("example.org")
        );
    }
}

#[cfg(test)]
mod selected_path_tests {
    use super::*;
    #[test]
    fn selected_path_and_file_list_have_unambiguous_precedence() {
        let text = r#""C:\My File.PNG""#;
        let paths = effective_paths(text, crate::classify(text), &[]);
        assert_eq!(paths.as_ref(), &[r"C:\My File.PNG".to_owned()]);
        let copied = vec!["C:/a.txt".into(), "C:/b.txt".into()];
        assert_eq!(
            effective_paths(text, ContextKind::Path, &copied).as_ref(),
            copied.as_slice()
        );
        assert!(effective_paths("ordinary text", ContextKind::Text, &[]).is_empty());
        assert!(effective_paths("https://example.org/a.png", ContextKind::Path, &[]).is_empty());
        assert!(effective_paths("C:/a.txt\nC:/b.txt", ContextKind::Path, &[]).is_empty());
    }
    #[test]
    fn single_path_actions_do_not_offer_an_impossible_template() {
        let rule = Rule {
            id: "r".into(),
            name: "Copy path".into(),
            enabled: true,
            trigger: Trigger::Always,
            action: Action::Copy {
                template: "{file}".into(),
            },
        };
        let empty = Context {
            text: "",
            kind: ContextKind::Empty,
            executable: "",
        };
        assert!(!rule.matches_files(&empty, None, &[]));
        assert!(rule.matches_files(&empty, None, &["C:/a".into()]));
        assert!(!rule.matches_files(&empty, None, &["C:/a".into(), "C:/b".into()]));
        let selected = Context {
            text: r#""C:\a.png""#,
            kind: ContextKind::Path,
            executable: "",
        };
        assert!(rule.matches(&selected));
        let paths = effective_paths(selected.text, selected.kind, &[]);
        assert_eq!(
            expand("{file}", selected.text, &paths, 100).unwrap(),
            r"C:\a.png"
        );
        let filtered = Rule {
            trigger: Trigger::FileExtension {
                extension: "png".into(),
            },
            ..rule
        };
        assert!(filtered.matches(&selected));
        assert!(!filtered.matches_files(&selected, None, &["C:/a.txt".into()]));
    }
    #[test]
    fn fixed_script_uses_the_same_review_policy_as_terminal() {
        let mut rule = Rule {
            id: "r".into(),
            name: "Script".into(),
            enabled: true,
            trigger: Trigger::Always,
            action: Action::PowerShell {
                template: "Get-Date\u{202e}".into(),
            },
        };
        assert!(rule.validate().is_err());
        rule.action = Action::PowerShell {
            template: "Get-Date\rGet-Location".into(),
        };
        assert!(rule.validate().is_err());
        rule.action = Action::PowerShell {
            template: "Get-Date\r\nGet-Location".into(),
        };
        assert!(rule.validate().is_ok());
    }
}

#[cfg(test)]
mod context_fact_tests {
    use super::*;
    fn rule(trigger: Trigger) -> Rule {
        Rule {
            id: "r".into(),
            name: "Context".into(),
            enabled: true,
            trigger,
            action: Action::Copy {
                template: "value".into(),
            },
        }
    }
    #[test]
    fn source_trigger_distinguishes_selected_text_from_clipboard_and_unknown() {
        let c = Context {
            text: "same text",
            kind: ContextKind::Text,
            executable: "editor.exe",
        };
        let selection = InputFacts {
            source: Some(InputSource::Selection),
            image: false,
        };
        let clipboard = InputFacts {
            source: Some(InputSource::Clipboard),
            image: false,
        };
        let r = rule(Trigger::Source {
            source: InputSource::Selection,
        });
        assert!(r.matches_with_facts(&c, None, &[], selection));
        assert!(!r.matches_with_facts(&c, None, &[], clipboard));
        assert!(!r.matches(&c));
        let r = rule(Trigger::Source {
            source: InputSource::Clipboard,
        });
        assert!(r.matches_with_facts(&c, None, &[], clipboard));
        assert!(!r.matches_with_facts(&c, None, &[], selection));
        let empty = Context {
            text: "",
            kind: ContextKind::Empty,
            executable: "editor.exe",
        };
        assert!(!r.matches_with_facts(&empty, None, &[], clipboard));
        assert!(r.matches_with_facts(&empty, None, &["C:/a.txt".into()], clipboard));
    }
    #[test]
    fn image_and_paths_are_distinct_contexts_without_granting_payload_access() {
        let empty = Context {
            text: "",
            kind: ContextKind::Empty,
            executable: "",
        };
        let image = InputFacts {
            source: Some(InputSource::Clipboard),
            image: true,
        };
        let paths = rule(Trigger::HasPaths);
        let img = rule(Trigger::HasImage);
        assert!(img.matches_with_facts(&empty, None, &[], image));
        assert!(!img.matches_with_facts(
            &empty,
            None,
            &[],
            InputFacts {
                source: Some(InputSource::Selection),
                image: true
            }
        ));
        assert!(!img.matches_files(&empty, None, &["C:/a.png".into()]));
        assert!(!paths.matches_with_facts(&empty, None, &[], image));
        assert!(paths.matches_files(&empty, None, &["C:/a.png".into()]));
        let selected = Context {
            text: "C:/a.png",
            kind: ContextKind::Path,
            executable: "",
        };
        assert!(paths.matches(&selected));
        assert!(!img.matches(&selected));
        let mut single = rule(Trigger::HasImage);
        single.action = Action::Copy {
            template: "{file}".into(),
        };
        assert!(!single.matches_with_facts(&empty, None, &[], image));
    }
    #[test]
    fn new_trigger_manifests_round_trip_with_legacy_schema() {
        for value in [
            r#"{"type":"has_paths"}"#,
            r#"{"type":"has_image"}"#,
            r#"{"type":"source","source":"selection"}"#,
            r#"{"type":"source","source":"clipboard"}"#,
        ] {
            let trigger: Trigger = serde_json::from_str(value).unwrap();
            let r = rule(trigger.clone());
            assert!(r.validate().is_ok());
            let saved = serde_json::to_string(&r).unwrap();
            assert_eq!(
                serde_json::from_str::<Rule>(&saved).unwrap().trigger,
                trigger
            );
        }
        assert!(
            serde_json::from_str::<Trigger>(r#"{"type":"source","source":"unknown"}"#).is_err()
        );
    }
}

#[cfg(test)]
mod action_input_budget_tests {
    use super::*;
    fn matches(action: Action, text: &str, paths: &[String]) -> bool {
        let rule = Rule {
            id: "r".into(),
            name: "R".into(),
            enabled: true,
            trigger: Trigger::Always,
            action,
        };
        rule.matches_files(
            &Context {
                text,
                kind: crate::classify(text),
                executable: "editor.exe",
            },
            None,
            paths,
        )
    }
    #[test]
    fn ai_only_matches_usable_text_and_nonblank_instruction() {
        let action = Action::Ai {
            instruction: "Rewrite".into(),
        };
        for text in ["", " \n", "a\0b"] {
            assert!(!matches(action.clone(), text, &[]));
        }
        assert!(!matches(action.clone(), &"x".repeat(65537), &[]));
        assert!(matches(action, "hello", &["C:/a".into()]));
        assert!(!matches(
            Action::Ai {
                instruction: " ".into()
            },
            "hello",
            &[]
        ));
    }
    #[test]
    fn payload_budgets_are_action_specific_and_fixed_actions_survive() {
        let large = "x".repeat(8001);
        assert!(!matches(
            Action::Url {
                template: "https://example.org?q={selection}".into()
            },
            &large,
            &[]
        ));
        assert!(matches(
            Action::Http {
                url: "https://example.org".into(),
                method: HttpMethod::Post
            },
            &large,
            &[]
        ));
        let paths = vec!["x".repeat(65537)];
        assert!(!matches(
            Action::Http {
                url: "https://example.org".into(),
                method: HttpMethod::Post
            },
            "",
            &paths
        ));
        assert!(matches(
            Action::Program {
                executable: "C:/app.exe".into(),
                args: vec![]
            },
            "",
            &paths
        ));
        assert!(!matches(
            Action::Program {
                executable: "C:/app.exe".into(),
                args: vec!["{files}".into()]
            },
            "",
            &paths
        ));
        assert!(!payload_fits("", &["a\0b".into()], 64 * 1024));
    }
}

#[cfg(test)]
mod executable_authoring_tests {
    use super::*;
    fn rule(executable: &str) -> Rule {
        Rule {
            id: "r".into(),
            name: "R".into(),
            enabled: true,
            trigger: Trigger::Always,
            action: Action::Program {
                executable: executable.into(),
                args: vec![],
            },
        }
    }
    #[test]
    fn rejects_unlaunchable_windows_paths_in_authoring_and_context() {
        let context = Context {
            text: "",
            kind: ContextKind::Empty,
            executable: "",
        };
        for bad in [
            "tool.exe",
            "C:tool.exe",
            "//server/share/tool.exe",
            r"\\server\share\tool.exe",
            r"\\?\C:\tool.exe",
            "C:/dir/../tool.exe",
            "C:/NUL.exe",
            "C:/tool.exe:stream",
            "C:/tool.cmd",
            "C:/bad?/tool.exe",
            "C:/a /tool.exe",
            "C:/{selection}.exe",
            "C:/a\u{202e}.exe",
        ] {
            let r = rule(bad);
            assert!(r.validate_authoring().is_err(), "{bad}");
            assert!(!r.matches(&context), "{bad}");
        }
        for good in [
            r"C:\Program Files\Tool.exe",
            "D:/Tools/Editor.EXE",
            "C:/отчёт.exe",
        ] {
            let r = rule(good);
            assert!(r.validate_authoring().is_ok(), "{good}");
            assert!(r.matches(&context));
        }
        let mut rpc = rule("C:/tool.exe");
        rpc.action = Action::Rpc {
            executable: "tool.exe".into(),
            args: vec![],
            method: "transform".into(),
        };
        assert!(rpc.validate_authoring().is_err());
        assert!(!rpc.matches(&context));
    }
    #[test]
    fn old_invalid_rule_stays_loadable_but_cannot_be_activated() {
        let mut r = rule("tool.exe");
        assert!(r.validate().is_ok());
        assert!(validate_active_catalog(&[r.clone()], &[]).is_err());
        r.enabled = false;
        assert!(validate_active_catalog(&[r.clone()], &[]).is_ok());
        let mut plugin = Manifest {
            schema: 1,
            id: "p".into(),
            name: "P".into(),
            version: "1".into(),
            enabled: false,
            actions: vec![rule("tool.exe")],
        };
        assert!(plugin.validate().is_ok());
        assert!(plugin.validate_authoring().is_err());
        assert!(validate_active_catalog(&[], &[plugin.clone()]).is_ok());
        plugin.enabled = true;
        assert!(validate_active_catalog(&[], &[plugin]).is_err());
    }
}

#[cfg(test)]
mod exact_eligibility_tests {
    use super::*;
    fn matches(action: Action, text: &str, executable: &str) -> bool {
        let rule = Rule {
            id: "r".into(),
            name: "R".into(),
            enabled: true,
            trigger: Trigger::Always,
            action,
        };
        rule.matches(&Context {
            text,
            kind: crate::classify(text),
            executable,
        })
    }
    #[test]
    fn url_buttons_respect_actual_encoding_and_native_review() {
        let action = Action::Url {
            template: "https://example.org/{selection}".into(),
        };
        assert!(matches(action.clone(), "hello", "editor.exe"));
        assert!(!matches(action.clone(), "..", "editor.exe"));
        assert!(!matches(action, &"я".repeat(600), "editor.exe"));
        let (url, approval) =
            reviewed_url("https://example.org/?q={selection}", "a&b", &[]).unwrap();
        assert_eq!(url, "https://example.org/?q=a%26b");
        assert!(approval.ends_with(&url));
    }
    #[test]
    fn get_encoding_and_argument_preflight_match_dispatch() {
        let text = "я".repeat(6000);
        let get = Action::Http {
            url: "https://example.org".into(),
            method: HttpMethod::Get,
        };
        assert!(!matches(get, &text, "editor.exe"));
        assert!(matches(
            Action::Http {
                url: "https://example.org".into(),
                method: HttpMethod::Post
            },
            &text,
            "editor.exe"
        ));
        let program = Action::Program {
            executable: "C:/app.exe".into(),
            args: vec!["{selection}".into()],
        };
        assert!(!matches(program.clone(), "a\u{202e}b", "editor.exe"));
        assert!(matches(program, "hello", "editor.exe"));
        assert!(!matches(
            Action::Shortcut {
                chord: "Ctrl+Alt+M".into()
            },
            "hello",
            ""
        ));
    }
    #[test]
    fn dynamic_copy_with_no_output_and_hidden_names_are_not_actions() {
        let action = Action::Copy {
            template: "{selection}".into(),
        };
        assert!(!matches(action.clone(), "", "editor.exe"));
        assert!(matches(action.clone(), "hello", "editor.exe"));
        let rule = Rule {
            id: "r".into(),
            name: "Bad\u{202e}label".into(),
            enabled: true,
            trigger: Trigger::Always,
            action,
        };
        assert!(rule.validate().is_ok());
        assert!(rule.validate_authoring().is_err());
        assert!(!rule.matches(&Context {
            text: "hello",
            kind: ContextKind::Text,
            executable: "editor.exe"
        }));
    }
    #[test]
    fn http_authority_rejects_empty_userinfo_and_hidden_controls() {
        for value in [
            "https://@example.org",
            "https://:@example.org",
            "https://example.org/a\u{202e}b",
        ] {
            assert!(http_url(value).is_err());
        }
        assert!(http_url("https://example.org/a@b").is_ok());
    }
}

#[cfg(test)]
mod transport_eligibility_tests {
    use super::*;
    #[test]
    fn http_and_rpc_hide_unreviewable_or_oversized_requests() {
        let http = Rule {
            id: "r".into(),
            name: "R".into(),
            enabled: true,
            trigger: Trigger::Always,
            action: Action::Http {
                url: format!("https://example.org/{}", "a".repeat(3000)),
                method: HttpMethod::Post,
            },
        };
        assert!(!http.matches(&Context {
            text: "hello",
            kind: ContextKind::Text,
            executable: "editor.exe"
        }));
        let rpc = Rule {
            action: Action::Rpc {
                executable: "C:/app.exe".into(),
                args: vec![],
                method: "transform".into(),
            },
            ..http
        };
        assert!(rpc.matches(&Context {
            text: "hello",
            kind: ContextKind::Text,
            executable: "editor.exe"
        }));
        assert!(!rpc.matches(&Context {
            text: &"\u{1}".repeat(64 * 1024),
            kind: ContextKind::Text,
            executable: "editor.exe"
        }));
    }
}
