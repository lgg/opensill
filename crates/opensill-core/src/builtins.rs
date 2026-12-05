//! Built-in plugin registry. Pure action planning: no shell, network, OS or UI dependency.
use crate::{unquote_path, ContextKind};
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Text,
    Links,
    Files,
    Developer,
    Ai,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Id {
    Copy,
    Translate,
    Ai,
    OpenLink,
    Qr,
    Shorten,
    GitHub,
    Explorer,
    ClipboardFiles,
    CopyPaths,
    Images,
    ClipboardImage,
    SaveImage,
    OpenFolder,
    Reveal,
    OpenDocument,
    TerminalHere,
    Transform,
    Terminal,
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Item {
    pub id: Id,
    pub group: Group,
    pub label: String,
    pub value: String,
}
#[derive(Clone, Copy)]
pub struct Input<'a> {
    pub text: &'a str,
    pub kind: ContextKind,
    pub files: &'a [String],
    pub image: bool,
    pub executable: &'a str,
    pub languages: &'a [String],
    pub disabled: &'a [Group],
}
pub const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "gif", "tif", "tiff"];
pub const DOCUMENT_EXTENSIONS: &[&str] = &[
    "txt", "md", "log", "json", "csv", "pdf", "png", "jpg", "jpeg", "webp", "bmp", "gif", "tif",
    "tiff", "mp3", "wav", "flac", "mp4", "mkv", "docx", "xlsx", "pptx",
];
pub fn has_extension(path: &str, extensions: &[&str]) -> bool {
    let name = unquote_path(path).rsplit(['\\', '/']).next().unwrap_or("");
    // Match Path::extension semantics for dotfiles as well as ordinary names.
    name.rsplit_once('.').is_some_and(|(stem, ext)| {
        !stem.is_empty() && extensions.iter().any(|e| ext.eq_ignore_ascii_case(e))
    })
}
/// GitHub actions carry a fixed destination kind, never the captured URL.
/// Resolve the repository from the checked native snapshot at dispatch.
pub fn github_destination(text: &str, destination: &str) -> Result<String, String> {
    if !matches!(destination, "issues" | "pulls" | "releases") {
        return Err("Unknown GitHub destination".into());
    }
    let canonical = crate::safe_http_url(text)?;
    let url = url::Url::parse(&canonical).map_err(|_| "Invalid GitHub URL")?;
    if url.host_str() != Some("github.com") || url.port().is_some() {
        return Err("Not a GitHub repository URL".into());
    }
    let mut parts = url.path_segments().ok_or("Missing GitHub repository")?;
    let owner = parts.next().ok_or("Missing GitHub owner")?;
    let repo = parts.next().ok_or("Missing GitHub repository")?;
    // Clone URLs end in .git, but the browser's repository route does not.
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    let valid_owner = !owner.is_empty()
        && owner.len() <= 39
        && !owner.starts_with('-')
        && !owner.ends_with('-')
        && owner
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let valid_repo = !repo.is_empty()
        && repo.len() <= 100
        && !matches!(repo, "." | "..")
        && repo
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'));
    // GitHub-wide pages may have two or more segments but are not repos.
    let global_route = matches!(
        owner.to_ascii_lowercase().as_str(),
        "about"
            | "account"
            | "apps"
            | "codespaces"
            | "collections"
            | "contact"
            | "customer-stories"
            | "dashboard"
            | "enterprise"
            | "events"
            | "explore"
            | "features"
            | "issues"
            | "join"
            | "login"
            | "logout"
            | "marketplace"
            | "new"
            | "notifications"
            | "organizations"
            | "orgs"
            | "pricing"
            | "pulls"
            | "search"
            | "security"
            | "settings"
            | "site"
            | "sponsors"
            | "topics"
            | "trending"
            | "users"
    );
    if !valid_owner || !valid_repo || global_route {
        return Err("Invalid GitHub repository path".into());
    }
    Ok(format!("https://github.com/{owner}/{repo}/{destination}"))
}
pub fn plan(c: Input<'_>) -> Vec<Item> {
    plan_with_shortener(c, crate::shortener::Provider::default())
}
pub fn plan_with_shortener(c: Input<'_>, shortener: crate::shortener::Provider) -> Vec<Item> {
    let mut out = Vec::new();
    let mut add = |id, group, label: &str, value: &str| {
        if !c.disabled.contains(&group) {
            out.push(Item {
                id,
                group,
                label: label.into(),
                value: value.into(),
            });
        }
    };
    let transformable = c.text.len() <= crate::MAX_TRANSFORM_INPUT;
    if c.kind != ContextKind::Empty {
        if c.text.len() <= crate::MAX_COPY_TEXT {
            add(Id::Copy, Group::Text, "Copy text", "");
        }
        if c.kind == ContextKind::Text && transformable {
            for (name, id) in [
                ("Trim whitespace", "trim"),
                ("Single line", "single_line"),
                ("Uppercase", "uppercase"),
                ("Lowercase", "lowercase"),
                ("Normalize line endings", "normalize_lines"),
            ] {
                add(Id::Transform, Group::Text, name, id);
            }
        }
        if crate::translation_input_valid(c.text) {
            for (i, lang) in c.languages.iter().enumerate() {
                if c.languages[..i]
                    .iter()
                    .any(|v| v.eq_ignore_ascii_case(lang))
                    || !crate::translation_language_valid(lang)
                {
                    continue;
                }
                add(
                    Id::Translate,
                    Group::Text,
                    &format!("Translate → {} (Google)", lang.to_uppercase()),
                    lang,
                );
            }
        }
        if c.text.len() <= 64 * 1024 {
            add(Id::Ai, Group::Ai, "AI actions…", "");
            if c.kind == ContextKind::Text {
                add(
                    Id::Ai,
                    Group::Ai,
                    "Correct spelling…",
                    "Correct grammar and spelling. Return corrected text only.",
                );
                add(
                    Id::Ai,
                    Group::Ai,
                    "Rewrite…",
                    "Rewrite clearly and concisely.",
                );
            }
            if matches!(c.kind, ContextKind::Text | ContextKind::Json) {
                add(
                    Id::Ai,
                    Group::Ai,
                    "Explain code…",
                    "Explain the selected code, its behavior and any possible errors.",
                );
                add(Id::Ai,Group::Ai,"Review code…","Review the selected code for correctness, security and maintainability. Identify concrete problems and fixes.");
            }
        }
    }
    if matches!(c.kind, ContextKind::Text | ContextKind::Json) && crate::qr_eligible(c.text) {
        add(Id::Qr, Group::Links, "QR from text", "");
    }
    if let Some(canonical) = (c.kind == ContextKind::Url)
        .then(|| crate::safe_http_url(c.text).ok())
        .flatten()
    {
        add(Id::OpenLink, Group::Links, "Open URL", "");
        if crate::qr_eligible(c.text) {
            add(Id::Qr, Group::Links, "QR code", "");
        }
        if canonical.len() <= crate::shortener::MAX_INPUT {
            if let Some(host) = shortener.host() {
                add(
                    Id::Shorten,
                    Group::Links,
                    &format!("Shorten ({host})…"),
                    host,
                );
            }
        }
        for (name, destination) in [
            ("Issues", "issues"),
            ("Pull requests", "pulls"),
            ("Releases", "releases"),
        ] {
            if github_destination(&canonical, destination).is_ok() {
                add(Id::GitHub, Group::Links, name, destination);
            }
        }
    }
    if c.executable.eq_ignore_ascii_case("explorer.exe") {
        add(Id::Explorer, Group::Files, "Explorer selection…", "");
    }
    if !c.files.is_empty() {
        add(Id::ClipboardFiles, Group::Files, "Copied files…", "");
        add(Id::CopyPaths, Group::Files, "Copy file paths", "");
        if c.files.len() <= 20 && c.files.iter().all(|p| has_extension(p, IMAGE_EXTENSIONS)) {
            add(
                Id::Images,
                Group::Files,
                "Process copied images",
                "clipboard",
            );
        }
    }
    if c.image {
        add(
            Id::ClipboardImage,
            Group::Files,
            "Process clipboard image",
            "",
        );
        add(Id::SaveImage, Group::Files, "Save clipboard image", "");
    }
    if c.kind == ContextKind::Path {
        let path = unquote_path(c.text);
        // Network paths are deliberately not opened implicitly.
        if !path.starts_with("\\\\") && !path.starts_with("//") {
            add(Id::OpenFolder, Group::Files, "Open folder", "");
            add(Id::Reveal, Group::Files, "Reveal path", "");
            if has_extension(path, DOCUMENT_EXTENSIONS) {
                add(Id::OpenDocument, Group::Files, "Open document…", "");
            }
            add(Id::TerminalHere, Group::Developer, "Terminal here", "");
            if has_extension(path, IMAGE_EXTENSIONS) && c.files.is_empty() {
                add(Id::Images, Group::Files, "Process image", "path");
            }
        }
    }
    if c.kind != ContextKind::Empty && transformable {
        if c.kind == ContextKind::Json {
            add(Id::Transform, Group::Developer, "Format JSON", "json");
            add(
                Id::Transform,
                Group::Developer,
                "Minify JSON",
                "json_minify",
            );
        }
        if c.kind == ContextKind::Json
            || matches!(c.text.trim().as_bytes().first(), Some(b'{') | Some(b'['))
        {
            add(
                Id::Transform,
                Group::Developer,
                "Validate JSON",
                "json_validate",
            );
        }
        for (name, id) in [
            ("Base64 encode", "base64_encode"),
            ("Base64 decode", "base64_decode"),
            ("URL encode", "url_encode"),
            ("URL decode", "url_decode"),
            ("SHA-256", "sha256"),
        ] {
            add(Id::Transform, Group::Developer, name, id);
        }
        if c.kind == ContextKind::Text && crate::reviewable_command(c.text) {
            add(Id::Terminal, Group::Developer, "Run in PowerShell…", "");
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    fn input(text: &str, kind: ContextKind) -> Input<'_> {
        Input {
            text,
            kind,
            files: &[],
            image: false,
            executable: "",
            languages: &[],
            disabled: &[],
        }
    }
    #[test]
    fn github_and_disable() {
        let mut c = input("https://github.com/lgg/opensill/issues/1", ContextKind::Url);
        let a = plan(Input { ..c });
        assert_eq!(a.iter().filter(|a| a.id == Id::GitHub).count(), 3);
        c.disabled = &[Group::Links];
        assert!(!plan(c).iter().any(|a| a.group == Group::Links));
    }
    #[test]
    fn github_buttons_do_not_serialize_captured_repository_or_query() {
        let text = "https://github.com/private-owner/private-repo/issues/1?secret=token#fragment";
        let items = plan(input(text, ContextKind::Url));
        let destinations: Vec<_> = items
            .iter()
            .filter(|a| a.id == Id::GitHub)
            .map(|a| a.value.as_str())
            .collect();
        assert_eq!(destinations, vec!["issues", "pulls", "releases"]);
        let serialized = serde_json::to_string(&items).unwrap();
        for secret in ["private-owner", "private-repo", "secret=token", "fragment"] {
            assert!(!serialized.contains(secret));
        }
        assert_eq!(
            github_destination(text, "issues").unwrap(),
            "https://github.com/private-owner/private-repo/issues"
        );
        assert!(github_destination(text, "https://other.example").is_err());
    }
    #[test]
    fn github_destinations_reject_wrong_authority_and_ambiguous_paths() {
        for text in [
            "https://github.com.evil.example/a/b",
            "https://github.com:444/a/b",
            "https://github.com/a",
            "https://github.com//a/b",
            "https://github.com/a//b",
            "https://github.com/a/%2Fb",
            "https://user:pass@github.com/a/b",
        ] {
            assert!(github_destination(text, "pulls").is_err(), "{text}");
            assert!(
                !plan(input(text, ContextKind::Url))
                    .iter()
                    .any(|a| a.id == Id::GitHub),
                "{text}"
            );
        }
        assert_eq!(
            github_destination("https://GITHUB.COM/Owner/repo.git/tree/main", "releases").unwrap(),
            "https://github.com/Owner/repo/releases"
        );
    }
    #[test]
    fn images_without_history() {
        let files = vec!["C:\\a.png".into(), "C:\\b.JPG".into()];
        let a = plan(Input {
            files: &files,
            image: true,
            ..input("", ContextKind::Empty)
        });
        assert!(a.iter().any(|a| a.id == Id::Images));
        assert!(a.iter().any(|a| a.id == Id::ClipboardImage));
        assert!(!a.iter().any(|a| a.id == Id::Terminal));
    }
    #[test]
    fn unavailable_actions_are_not_advertised_for_oversized_input() {
        let text = "漢".repeat(crate::MAX_TRANSFORM_INPUT / 3 + 1);
        let items = plan(input(&text, ContextKind::Text));
        assert!(items.iter().any(|a| a.id == Id::Copy));
        assert!(!items.iter().any(|a| a.id == Id::Transform));
        let url = format!("https://example.org/{}", "я".repeat(400));
        assert!(url.len() < 2000 && crate::safe_http_url(&url).unwrap().len() > 2000);
        let items = plan(input(&url, ContextKind::Url));
        assert!(items.iter().any(|a| a.id == Id::OpenLink));
        assert!(!items.iter().any(|a| a.id == Id::Shorten));
    }
    #[test]
    fn dotfile_without_extension_is_not_an_image_or_document() {
        for path in [r"C:\.png", "C:/.txt", "/.pdf"] {
            assert!(!has_extension(path, IMAGE_EXTENSIONS));
            assert!(!has_extension(path, DOCUMENT_EXTENSIONS));
            assert!(!plan(input(path, ContextKind::Path))
                .iter()
                .any(|a| matches!(a.id, Id::Images | Id::OpenDocument)));
        }
        assert!(has_extension("C:/.hidden.PNG", IMAGE_EXTENSIONS));
        assert!(has_extension("C:/ordinary.txt", DOCUMENT_EXTENSIONS));
    }
    #[test]
    fn network_path_slash_variants_do_not_offer_local_file_actions() {
        for path in [r"\\server\share\image.png", "//server/share/image.png"] {
            let items = plan(input(path, ContextKind::Path));
            assert!(!items.iter().any(|a| matches!(
                a.id,
                Id::OpenFolder | Id::Reveal | Id::OpenDocument | Id::TerminalHere | Id::Images
            )));
        }
        assert!(plan(input("C:/image.png", ContextKind::Path))
            .iter()
            .any(|a| a.id == Id::OpenDocument));
    }
    #[test]
    fn qr_from_text_is_local_bounded_and_group_controlled() {
        for (text, kind) in [
            ("Привет\n世界", ContextKind::Text),
            ("{\"a\":1}", ContextKind::Json),
            ("https://example.org", ContextKind::Url),
        ] {
            let c = input(text, kind);
            let items = plan(c);
            let qr: Vec<_> = items.iter().filter(|a| a.id == Id::Qr).collect();
            assert_eq!(qr.len(), 1);
            assert!(qr[0].value.is_empty());
            assert!(!plan(Input {
                disabled: &[Group::Links],
                ..c
            })
            .iter()
            .any(|a| a.id == Id::Qr));
        }
        for text in ["", " \t", "a\0b", &"я".repeat(513)] {
            assert!(!plan(input(text, ContextKind::Text))
                .iter()
                .any(|a| a.id == Id::Qr));
        }
        assert!(!plan(input("C:/private.txt", ContextKind::Path))
            .iter()
            .any(|a| a.id == Id::Qr));
    }
    #[test]
    fn language_dedup_and_limits() {
        let langs = vec!["ru".into(), "RU".into(), "en".into()];
        let a = plan(Input {
            languages: &langs,
            ..input("hello", ContextKind::Text)
        });
        assert_eq!(a.iter().filter(|a| a.id == Id::Translate).count(), 2);
        let text = "a".repeat(9000);
        assert!(!plan(Input {
            languages: &langs,
            ..input(&text, ContextKind::Text)
        })
        .iter()
        .any(|a| a.id == Id::Translate || a.id == Id::Terminal));
    }
}

#[cfg(test)]
mod json_action_tests {
    use super::*;
    #[test]
    fn invalid_json_still_offers_validation() {
        let a = plan(Input {
            text: "{bad}",
            kind: ContextKind::Text,
            files: &[],
            image: false,
            executable: "",
            languages: &[],
            disabled: &[],
        });
        assert!(a.iter().any(|a| a.value == "json_validate"));
        assert!(!a.iter().any(|a| a.value == "json"));
    }
}

#[cfg(test)]
mod command_review_tests {
    use super::*;
    #[test]
    fn planner_never_advertises_unreviewable_terminal_text() {
        for text in [
            "Get-Date",
            "Get-Date\r\nGet-Location",
            "Get-Date\u{202e}",
            "Get-Date\rGet-Location",
            "a\0b",
        ] {
            let actions = plan(Input {
                text,
                kind: ContextKind::Text,
                files: &[],
                image: false,
                executable: "",
                languages: &[],
                disabled: &[],
            });
            assert_eq!(
                actions.iter().any(|a| a.id == Id::Terminal),
                crate::reviewable_command(text)
            );
        }
    }
}

#[cfg(test)]
mod code_review_tests {
    use super::*;
    #[test]
    fn optional_code_review_is_available_for_plain_source_and_json() {
        for (text, kind) in [
            ("fn main() {}", ContextKind::Text),
            ("{}", ContextKind::Json),
        ] {
            let input = Input {
                text,
                kind,
                files: &[],
                image: false,
                executable: "",
                languages: &[],
                disabled: &[],
            };
            for label in ["Explain code…", "Review code…"] {
                assert!(plan(input)
                    .iter()
                    .any(|a| a.id == Id::Ai && a.label == label));
                assert!(!plan(Input {
                    disabled: &[Group::Ai],
                    ..input
                })
                .iter()
                .any(|a| a.label == label));
            }
        }
    }
}

#[cfg(test)]
mod shortener_policy_tests {
    use super::*;
    use crate::shortener::Provider;
    #[test]
    fn opt_out_preserves_other_link_tools() {
        let c = Input {
            text: "https://example.org",
            kind: ContextKind::Url,
            files: &[],
            image: false,
            executable: "",
            languages: &[],
            disabled: &[],
        };
        let items = plan_with_shortener(c, Provider::Disabled);
        assert!(items.iter().any(|a| a.id == Id::OpenLink));
        assert!(items.iter().any(|a| a.id == Id::Qr));
        assert!(!items.iter().any(|a| a.id == Id::Shorten));
        for provider in [Provider::IsGd, Provider::VGd] {
            let items = plan_with_shortener(c, provider);
            let short = items.iter().find(|a| a.id == Id::Shorten).unwrap();
            assert_eq!(Some(short.value.as_str()), provider.host());
            assert!(short.label.contains(provider.host().unwrap()));
        }
    }
}

#[cfg(test)]
mod destination_regressions {
    use super::*;
    #[test]
    fn global_github_routes_do_not_offer_repository_actions() {
        for text in [
            "https://github.com/settings/profile",
            "https://github.com/ORGs/example/people",
            "https://github.com/topics/rust",
            "https://github.com/marketplace/actions",
            "https://github.com/sponsors/example",
            "https://github.com/-owner/repo",
            "https://github.com/owner/.git",
            "https://github.com/owner_name/repo",
        ] {
            assert!(github_destination(text, "issues").is_err(), "{text}");
            let items = plan(Input {
                text,
                kind: ContextKind::Url,
                files: &[],
                image: false,
                executable: "",
                languages: &[],
                disabled: &[],
            });
            assert!(!items.iter().any(|a| a.id == Id::GitHub), "{text}");
            assert!(items.iter().any(|a| a.id == Id::OpenLink), "{text}");
        }
        assert_eq!(
            github_destination("https://github.com/owner/repo.git", "pulls").unwrap(),
            "https://github.com/owner/repo/pulls"
        );
        assert_eq!(
            github_destination("https://github.com/owner/.github", "releases").unwrap(),
            "https://github.com/owner/.github/releases"
        );
    }
    #[test]
    fn translation_buttons_use_the_same_validation_as_dispatch() {
        let languages = vec!["ru".into(), "bad_".into(), "zh-CN".into()];
        for (text, count) in [("Привет", 2), ("a\0b", 0), ("   ", 0)] {
            let items = plan(Input {
                text,
                kind: ContextKind::Text,
                files: &[],
                image: false,
                executable: "",
                languages: &languages,
                disabled: &[],
            });
            assert_eq!(
                items.iter().filter(|a| a.id == Id::Translate).count(),
                count
            );
        }
    }
}
