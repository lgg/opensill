use crate::Rect;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Keep authoring and native worker request validation identical.
pub fn valid_capture_exclusions(excluded: &[String]) -> bool {
    excluded.len() <= 100
        && excluded.iter().all(|name| {
            !name.trim().is_empty()
                && name.trim() == name.as_str()
                && name.len() <= 260
                && !name.contains(['\\', '/'])
                && !name.chars().any(char::is_control)
        })
}

/// Match only a known executable basename, without case sensitivity.
/// Each capture adapter decides how to handle an unavailable owner identity.
pub fn capture_excludes(excluded: &[String], name: &str) -> bool {
    !name.is_empty()
        && excluded
            .iter()
            .any(|entry| entry.eq_ignore_ascii_case(name))
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    Top,
    #[default]
    Bottom,
    Left,
    Right,
}
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Mirrored,
    Independent,
    FollowFocus,
    Hybrid,
}
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    Dark,
    Light,
}
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Accent {
    #[default]
    Blue,
    Teal,
    Violet,
    Amber,
    Rose,
}
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Density {
    #[default]
    Comfortable,
    Compact,
}
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Surface {
    Solid,
    #[default]
    Glass,
    Translucent,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Widget {
    Desktop,
    Custom,
    Files,
    Call,
    Clipboard,
    Media,
    Metrics,
    Countdown,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum PinnedWidget {
    Microphone,
    CallTimer,
    Playback,
    Volume,
    Countdown,
    Metrics,
    Desktop,
    Clipboard,
    QuickApps,
}

pub const DEFAULT_WIDGETS: [Widget; 8] = [
    Widget::Desktop,
    Widget::Custom,
    Widget::Files,
    Widget::Call,
    Widget::Clipboard,
    Widget::Media,
    Widget::Metrics,
    Widget::Countdown,
];
/// Preserve the existing order from settings written before optional widgets
/// became reorderable. Reject malformed or duplicate orders during validation.
fn deserialize_widget_order<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Vec<Widget>, D::Error> {
    let mut order = Vec::<Widget>::deserialize(d)?;
    let legacy = &DEFAULT_WIDGETS[..6];
    if order.len() == legacy.len() && legacy.iter().all(|w| order.contains(w)) {
        order.extend_from_slice(&DEFAULT_WIDGETS[6..]);
    }
    Ok(order)
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Profile {
    pub enabled: bool,
    pub edge: Edge,
    pub thickness: u32,
    pub theme: Theme,
    pub accent: Accent,
    pub density: Density,
    pub surface: Surface,
    #[serde(deserialize_with = "deserialize_widget_order")]
    pub widget_order: Vec<Widget>,
    pub pinned_widgets: Vec<PinnedWidget>,
    pub show_context_info: bool,
    pub show_brand: bool,
    pub prefer_selection: bool,
    pub autohide: bool,
    #[serde(default)]
    pub reserve_space: bool,
    pub show_media: bool,
    pub show_clipboard: bool,
    pub show_context: bool,
    pub show_call: bool,
    pub show_clock: bool,
    pub show_desktop: bool,
    pub show_files: bool,
    pub context_first: bool,
    pub show_quick_apps: bool,
    pub show_preview: bool,
    pub show_windows_history: bool,
    pub show_metrics: bool,
    pub show_countdown: bool,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            enabled: true,
            edge: Edge::Bottom,
            thickness: 92,
            theme: Theme::Dark,
            accent: Default::default(),
            density: Default::default(),
            surface: Default::default(),
            widget_order: DEFAULT_WIDGETS.to_vec(),
            pinned_widgets: Vec::new(),
            show_context_info: false,
            show_brand: false,
            prefer_selection: true,
            autohide: false,
            reserve_space: true,
            show_media: true,
            show_clipboard: true,
            show_context: true,
            show_call: true,
            show_clock: true,
            show_desktop: true,
            show_files: true,
            context_first: true,
            show_quick_apps: false,
            show_preview: false,
            show_windows_history: false,
            show_metrics: false,
            show_countdown: false,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Settings {
    pub mode: Mode,
    pub default_profile: Profile,
    pub profiles: BTreeMap<String, Profile>,
    pub translation_language: String,
    pub browser: String,
    pub shortener: crate::shortener::Provider,
    pub terminal_directory: String,
    pub history_policy: HistoryPolicy,
    pub actions: Vec<crate::actions::Rule>,
    pub quick_apps: Vec<QuickApp>,
    pub plugins: Vec<crate::actions::Manifest>,
    pub ai: crate::ai::AiConfig,
    pub ai_profiles: BTreeMap<crate::ai::Provider, crate::ai::AiConfig>,
    pub shortcut: String,
    pub excluded_apps: Vec<String>,
    /// Capture policy at application startup. Runtime pause/resume is independent.
    pub clipboard_on_startup: bool,
    pub selection_on_startup: bool,
    pub disabled_builtin_groups: Vec<crate::builtins::Group>,
    pub extra_translation_languages: Vec<String>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::Mirrored,
            default_profile: Profile::default(),
            profiles: BTreeMap::new(),
            translation_language: "ru".into(),
            browser: String::new(),
            shortener: Default::default(),
            terminal_directory: String::new(),
            history_policy: HistoryPolicy::default(),
            actions: Vec::new(),
            quick_apps: Vec::new(),
            plugins: Vec::new(),
            ai: Default::default(),
            ai_profiles: BTreeMap::new(),
            shortcut: "Ctrl+Alt+Space".into(),
            clipboard_on_startup: true,
            selection_on_startup: true,
            excluded_apps: [
                "keepass.exe",
                "keepassxc.exe",
                "bitwarden.exe",
                "1password.exe",
                "credentialuibroker.exe",
            ]
            .iter()
            .map(|v| v.to_string())
            .collect(),
            disabled_builtin_groups: Vec::new(),
            extra_translation_languages: vec!["en".into()],
        }
    }
}
impl Settings {
    pub fn profile(&self, id: &str) -> &Profile {
        match self.mode {
            Mode::Mirrored | Mode::FollowFocus => &self.default_profile,
            _ => self.profiles.get(id).unwrap_or(&self.default_profile),
        }
    }
    pub fn set_panel_source(&mut self, id: &str, prefer_selection: bool) {
        match self.mode {
            Mode::Mirrored | Mode::FollowFocus => {
                self.default_profile.prefer_selection = prefer_selection
            }
            _ => {
                let default = self.default_profile.clone();
                self.profiles
                    .entry(id.to_owned())
                    .or_insert(default)
                    .prefer_selection = prefer_selection;
            }
        }
    }
    pub fn ai_profile(&self, provider: crate::ai::Provider) -> crate::ai::AiConfig {
        if self.ai.provider == provider {
            return self.ai.clone();
        }
        self.ai_profiles
            .get(&provider)
            .cloned()
            .unwrap_or_else(|| crate::ai::AiConfig {
                provider,
                endpoint: crate::ai::default_endpoint(provider).into(),
                model: String::new(),
            })
    }
    pub fn save_ai(&mut self, config: crate::ai::AiConfig) {
        self.ai_profiles.insert(self.ai.provider, self.ai.clone());
        self.ai_profiles.insert(config.provider, config.clone());
        self.ai = config;
    }
    /// Local equality fingerprint for the capture policy, not an authorization token.
    pub fn capture_policy(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.excluded_apps.hash(&mut h);
        h.finish()
    }
    pub fn excludes(&self, name: &str) -> bool {
        capture_excludes(&self.excluded_apps, name)
    }
    pub fn validate(&self) -> Result<(), String> {
        self.history_policy.validate()?;
        if !valid_capture_exclusions(&self.excluded_apps) {
            return Err("Use executable basenames for capture exclusions".into());
        }
        if self.shortcut.trim().is_empty()
            || self.shortcut.len() > 80
            || self.shortcut.chars().any(char::is_control)
        {
            return Err("Invalid shortcut".into());
        }
        if !self.ai.endpoint.is_empty() {
            crate::ai::endpoint(&self.ai)?;
        }
        crate::ai::validate_model_name(&self.ai.model)?;
        if self.ai_profiles.len() > 12 {
            return Err("Too many AI provider profiles".into());
        }
        for (provider, config) in &self.ai_profiles {
            if *provider != config.provider {
                return Err("Invalid AI profile".into());
            }
            crate::ai::validate_model_name(&config.model)?;
            if !config.endpoint.is_empty() {
                crate::ai::endpoint(config)?;
            }
        }
        if !self.default_profile.enabled {
            return Err("Default panel must remain enabled".into());
        }
        if self.profiles.len() > 64
            || self
                .profiles
                .keys()
                .any(|k| k.len() > 512 || !k.starts_with("panel-"))
        {
            return Err("Invalid display profiles".into());
        }
        for p in std::iter::once(&self.default_profile).chain(self.profiles.values()) {
            if p.widget_order.len() != DEFAULT_WIDGETS.len()
                || DEFAULT_WIDGETS.iter().any(|w| !p.widget_order.contains(w))
            {
                return Err("Widget order must contain each group exactly once".into());
            }
            let unique_pins: std::collections::HashSet<_> = p.pinned_widgets.iter().collect();
            if p.pinned_widgets.len() > 9 || unique_pins.len() != p.pinned_widgets.len() {
                return Err("Pinned widgets must be unique".into());
            }
            if p.autohide && p.reserve_space {
                return Err("Auto-hide and reserved desktop space are mutually exclusive".into());
            }
            if !(64..=320).contains(&p.thickness) {
                return Err("Panel thickness must be 64–320 logical pixels".into());
            }
        }
        crate::translation_url("test", &self.translation_language)?;
        if self.extra_translation_languages.len() > 8 {
            return Err("Choose up to eight additional languages".into());
        }
        for lang in &self.extra_translation_languages {
            crate::translation_url("test", lang)?;
        }
        if self.disabled_builtin_groups.len() > 5 {
            return Err("Invalid built-in plugin groups".into());
        }
        if self.browser.len() > 1024
            || self.terminal_directory.len() > 1024
            || self.browser.chars().any(char::is_control)
            || self.terminal_directory.chars().any(char::is_control)
        {
            return Err("Path too long".into());
        }
        if self.quick_apps.len() > 30 {
            return Err("Too many quick launch apps".into());
        }
        let mut quick_ids = std::collections::HashSet::new();
        for app in &self.quick_apps {
            app.validate()?;
            if !quick_ids.insert(&app.id) {
                return Err("Duplicate quick launch ID".into());
            }
        }
        if self.actions.len() > 100
            || self.plugins.len() > 30
            || self
                .actions
                .len()
                .saturating_add(self.plugins.iter().map(|p| p.actions.len()).sum::<usize>())
                > 250
        {
            return Err("Too many extensions".into());
        }
        let mut ids = std::collections::HashSet::new();
        for a in &self.actions {
            a.validate()?;
            if !ids.insert(&a.id) {
                return Err("Duplicate custom action ID".into());
            }
        }
        ids.clear();
        for p in &self.plugins {
            p.validate()?;
            if !ids.insert(&p.id) {
                return Err("Duplicate plugin ID".into());
            }
        }
        Ok(())
    }
}
pub fn edge_rect(work: Rect, scale: f64, thickness: u32, edge: Edge) -> Option<Rect> {
    if work.width == 0 || work.height == 0 || !scale.is_finite() || scale <= 0. || thickness == 0 {
        return None;
    }
    let px = ((thickness as f64 * scale).round() as u32).max(1);
    let horizontal = matches!(edge, Edge::Top | Edge::Bottom);
    let width = if horizontal {
        work.width
    } else {
        px.min(work.width)
    };
    let height = if horizontal {
        px.min(work.height)
    } else {
        work.height
    };
    let x = i32::try_from(
        i64::from(work.x)
            + if edge == Edge::Right {
                i64::from(work.width - width)
            } else {
                0
            },
    )
    .ok()?;
    let y = i32::try_from(
        i64::from(work.y)
            + if edge == Edge::Bottom {
                i64::from(work.height - height)
            } else {
                0
            },
    )
    .ok()?;
    Some(Rect {
        x,
        y,
        width,
        height,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_edges_and_dpi() {
        let w = Rect {
            x: -1600,
            y: -200,
            width: 1600,
            height: 900,
        };
        assert_eq!(
            edge_rect(w, 1.5, 80, Edge::Right),
            Some(Rect {
                x: -120,
                y: -200,
                width: 120,
                height: 900
            })
        );
        assert_eq!(edge_rect(w, 1., 80, Edge::Top).unwrap().y, -200);
        assert_eq!(edge_rect(w, 1., 80, Edge::Bottom).unwrap().y, 620);
        assert_eq!(edge_rect(w, 1., 80, Edge::Left).unwrap().x, -1600);
        assert!(edge_rect(w, f64::NAN, 80, Edge::Left).is_none());
    }
    #[test]
    fn profiles_and_validation() {
        let mut s = Settings::default();
        let p = Profile {
            edge: Edge::Left,
            ..Default::default()
        };
        s.profiles.insert("panel-a".into(), p);
        assert_eq!(s.profile("panel-a").edge, Edge::Bottom);
        s.mode = Mode::Independent;
        assert_eq!(s.profile("panel-a").edge, Edge::Left);
        assert!(s.validate().is_ok());
        assert!(s.excludes("KeePassXC.EXE"));
        assert!(!s.excludes("chrome.exe"));
        s.default_profile.thickness = 0;
        assert!(s.validate().is_err());
    }
}

#[cfg(test)]
mod profile_tests {
    use super::*;
    #[test]
    fn source_policy_follows_mode() {
        let mut s = Settings::default();
        s.set_panel_source("panel-a", false);
        assert!(!s.profile("panel-b").prefer_selection);
        s.mode = Mode::Independent;
        s.set_panel_source("panel-a", true);
        assert!(s.profile("panel-a").prefer_selection);
        assert!(!s.profile("panel-b").prefer_selection);
    }
    #[test]
    fn rejects_duplicate_widget_groups() {
        let mut s = Settings::default();
        s.default_profile.widget_order[0] = Widget::Media;
        assert!(s.validate().is_err());
    }
}

#[cfg(test)]
mod ai_profile_tests {
    use super::*;
    #[test]
    fn invalid_model_names_cannot_be_persisted() {
        let mut s = Settings::default();
        assert!(s.validate().is_ok()); // Empty model is a permitted incomplete configuration.
        s.ai.model = "model\nname".into();
        assert!(s.validate().is_err());
        s.ai.model = "local".into();
        s.ai_profiles.insert(
            crate::ai::Provider::OpenAi,
            crate::ai::AiConfig {
                provider: crate::ai::Provider::OpenAi,
                endpoint: crate::ai::default_endpoint(crate::ai::Provider::OpenAi).into(),
                model: "bad\0model".into(),
            },
        );
        assert!(s.validate().is_err());
    }
    #[test]
    fn retains_each_provider() {
        use crate::ai::{AiConfig, Provider};
        let mut s = Settings::default();
        let ollama = AiConfig {
            model: "local".into(),
            ..Default::default()
        };
        s.save_ai(ollama.clone());
        let openai = AiConfig {
            provider: Provider::OpenAi,
            endpoint: "https://api.openai.com/v1".into(),
            model: "example".into(),
        };
        s.save_ai(openai.clone());
        assert_eq!(s.ai_profile(Provider::Ollama), ollama);
        assert_eq!(s.ai_profile(Provider::OpenAi), openai);
        assert!(s.validate().is_ok());
    }
}

/// Physical containment uses half-open bounds and handles negative virtual-desktop coordinates.
pub fn contains(rect: Rect, point: (i32, i32)) -> bool {
    let (x, y) = (i64::from(point.0), i64::from(point.1));
    let (left, top) = (i64::from(rect.x), i64::from(rect.y));
    x >= left && y >= top && x < left + i64::from(rect.width) && y < top + i64::from(rect.height)
}
/// Only the thin reveal strip triggers a collapsed panel. An expanded panel
/// remains open while the pointer is over it, or while it owns keyboard focus.
pub fn autohide_geometry(
    full: Rect,
    strip: Rect,
    was_expanded: bool,
    focused: bool,
    cursor: Option<(i32, i32)>,
) -> (Rect, bool) {
    let hit = cursor.is_some_and(|p| contains(if was_expanded { full } else { strip }, p));
    let expanded = focused || hit;
    (if expanded { full } else { strip }, expanded)
}
#[cfg(test)]
mod autohide_tests {
    use super::*;
    #[test]
    fn does_not_reveal_from_interior_when_collapsed() {
        let work = Rect {
            x: -1600,
            y: -100,
            width: 1600,
            height: 1000,
        };
        for edge in [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right] {
            let full = edge_rect(work, 1.5, 92, edge).unwrap();
            let strip = edge_rect(work, 1.5, 6, edge).unwrap();
            let inside = match edge {
                Edge::Bottom => (full.x + 1, full.y + 1),
                Edge::Top => (full.x + 1, full.y + strip.height as i32 + 1),
                Edge::Left => (full.x + strip.width as i32 + 1, full.y + 1),
                Edge::Right => (full.x + 1, full.y + 1),
            };
            assert!(contains(full, inside));
            assert!(!contains(strip, inside));
            assert_eq!(
                autohide_geometry(full, strip, false, false, Some(inside)),
                (strip, false)
            );
            assert_eq!(
                autohide_geometry(full, strip, true, false, Some(inside)),
                (full, true)
            );
            assert_eq!(
                autohide_geometry(full, strip, false, false, Some((strip.x, strip.y))),
                (full, true)
            );
            assert_eq!(
                autohide_geometry(full, strip, true, false, Some((100, 100))),
                (strip, false)
            );
            assert_eq!(
                autohide_geometry(full, strip, false, true, None),
                (full, true)
            );
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct QuickApp {
    pub id: String,
    pub name: String,
    pub executable: String,
}
impl QuickApp {
    pub fn validate(&self) -> Result<(), String> {
        if !self.id.starts_with("app-")
            || self.id.len() > 68
            || !self
                .id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        {
            return Err("Invalid quick app ID".into());
        }
        if self.name.trim().is_empty()
            || self.name.len() > 80
            || self.name.chars().any(char::is_control)
        {
            return Err("Invalid quick app label".into());
        }
        let bytes = self.executable.as_bytes();
        let drive_absolute = bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'\\' | b'/');
        if self.executable.len() > 1024
            || !drive_absolute
            || self.executable.chars().any(|c| c.is_control() || c == '"')
            || !self.executable.to_ascii_lowercase().ends_with(".exe")
        {
            return Err("Choose a local absolute Windows executable".into());
        }
        Ok(())
    }
}
#[cfg(test)]
mod launcher_tests {
    use super::*;
    #[test]
    fn validates_app() {
        let mut a = QuickApp {
            id: "app-test".into(),
            name: "Editor".into(),
            executable: "C:\\Tools\\editor.exe".into(),
        };
        assert!(a.validate().is_ok());
        a.executable = "cmd.exe".into();
        assert!(a.validate().is_err());
        a.executable = "\\\\server\\app.exe".into();
        assert!(a.validate().is_err());
        for path in [
            "//server/share/app.exe",
            "/app.exe",
            "C:relative.exe",
            " C:/app.exe",
            "C:/bad\nname.exe",
            "C:/\"bad.exe",
        ] {
            a.executable = path.into();
            assert!(a.validate().is_err(), "{path}");
        }
        a.executable = "C:/Tools/editor.EXE".into();
        assert!(a.validate().is_ok());
    }
}

/// Clamp and center a utility window inside the physical monitor work area.
/// Width/height are outer dimensions, not webview logical dimensions.
pub fn fit_window(work: Rect, width: u32, height: u32) -> Option<Rect> {
    if work.width == 0 || work.height == 0 || width == 0 || height == 0 {
        return None;
    }
    let width = width.min(work.width);
    let height = height.min(work.height);
    let x = i32::try_from(i64::from(work.x) + i64::from((work.width - width) / 2)).ok()?;
    let y = i32::try_from(i64::from(work.y) + i64::from((work.height - height) / 2)).ok()?;
    Some(Rect {
        x,
        y,
        width,
        height,
    })
}
#[cfg(test)]
mod utility_geometry_tests {
    use super::*;
    #[test]
    fn clamps_on_small_negative_monitor() {
        let w = Rect {
            x: -800,
            y: -100,
            width: 800,
            height: 600,
        };
        assert_eq!(fit_window(w, 1000, 900), Some(w));
        assert_eq!(
            fit_window(w, 400, 300),
            Some(Rect {
                x: -600,
                y: 50,
                width: 400,
                height: 300
            })
        );
        assert!(fit_window(w, 0, 100).is_none());
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct HistoryPolicy {
    pub max_items: u32,
    pub retention_days: u32,
    pub max_megabytes: u32,
}
impl Default for HistoryPolicy {
    fn default() -> Self {
        Self {
            max_items: 100,
            retention_days: 7,
            max_megabytes: 64,
        }
    }
}
impl HistoryPolicy {
    pub fn validate(&self) -> Result<(), String> {
        if !(10..=500).contains(&self.max_items)
            || !(1..=30).contains(&self.retention_days)
            || !(8..=128).contains(&self.max_megabytes)
        {
            return Err("History limits: 10–500 items, 1–30 days, 8–128 MiB".into());
        }
        Ok(())
    }
    pub fn ttl_seconds(self) -> i64 {
        i64::from(self.retention_days) * 86400
    }
    pub fn bytes(self) -> i64 {
        i64::from(self.max_megabytes) * 1024 * 1024
    }
}
#[cfg(test)]
mod history_policy_tests {
    use super::*;
    #[test]
    fn safe_limits_and_legacy_defaults() {
        let mut p: HistoryPolicy = serde_json::from_str("{}").unwrap();
        assert_eq!(p, HistoryPolicy::default());
        assert!(p.validate().is_ok());
        p.retention_days = 0;
        assert!(p.validate().is_err());
    }
}

#[cfg(test)]
mod widget_migration_tests {
    use super::*;
    #[test]
    fn legacy_order_is_preserved_and_new_widgets_are_appended() {
        let mut settings = Settings::default();
        settings.default_profile = serde_json::from_str(
            r#"{"widget_order":["media","desktop","files","call","clipboard","custom"]}"#,
        )
        .unwrap();
        assert_eq!(
            settings.default_profile.widget_order,
            vec![
                Widget::Media,
                Widget::Desktop,
                Widget::Files,
                Widget::Call,
                Widget::Clipboard,
                Widget::Custom,
                Widget::Metrics,
                Widget::Countdown
            ]
        );
        assert!(settings.validate().is_ok());
        let serialized = serde_json::to_string(&settings).unwrap();
        assert_eq!(
            serde_json::from_str::<Settings>(&serialized).unwrap(),
            settings
        );
        settings.default_profile = serde_json::from_str(
            r#"{"widget_order":["media","media","files","call","clipboard","custom"]}"#,
        )
        .unwrap();
        assert!(settings.validate().is_err());
    }
    #[test]
    fn pins_are_per_profile_and_legacy_profiles_are_quiet() {
        let legacy: Profile = serde_json::from_str("{}").unwrap();
        assert!(legacy.pinned_widgets.is_empty());
        assert!(!legacy.show_context_info && !legacy.show_brand);
        let mut settings = Settings::default();
        settings.mode = Mode::Independent;
        let mut override_profile = settings.default_profile.clone();
        override_profile.pinned_widgets = vec![PinnedWidget::Microphone, PinnedWidget::Playback];
        override_profile.show_context_info = true;
        settings.profiles.insert("panel-test".into(), override_profile);
        assert!(settings.validate().is_ok());
        assert_eq!(settings.profile("panel-test").pinned_widgets.len(), 2);
        assert!(settings.profile("panel-other").pinned_widgets.is_empty());
        settings.mode = Mode::Mirrored;
        assert!(settings.profile("panel-test").pinned_widgets.is_empty());
        settings.profiles.get_mut("panel-test").unwrap().pinned_widgets.push(PinnedWidget::Microphone);
        assert!(settings.validate().is_err());
    }
    #[test]
    fn fresh_profiles_reserve_space_and_legacy_overlay_is_preserved() {
        assert!(Profile::default().reserve_space);
        let overlay: Profile = serde_json::from_str(r#"{"reserve_space":false}"#).unwrap();
        assert!(!overlay.reserve_space);
        let hidden: Profile = serde_json::from_str(r#"{"autohide":true}"#).unwrap();
        assert!(hidden.autohide && !hidden.reserve_space);
    }
    #[test]
    fn missing_order_uses_all_defaults() {
        let p: Profile = serde_json::from_str("{}").unwrap();
        assert_eq!(p.widget_order, DEFAULT_WIDGETS.to_vec());
    }
}

#[cfg(test)]
mod capture_validation_tests {
    use super::*;
    #[test]
    fn rejects_invisible_or_ambiguous_exclusions() {
        let mut s = Settings::default();
        for name in [
            " keepass.exe",
            "keepass.exe ",
            "keep\nass.exe",
            "C:\\keepass.exe",
            "\t",
        ] {
            s.excluded_apps = vec![name.into()];
            assert!(s.validate().is_err(), "{name:?}");
        }
        s.excluded_apps = vec!["KeePass.exe".into()];
        assert!(s.validate().is_ok());
    }
}

#[cfg(test)]
mod startup_privacy_tests {
    use super::*;
    #[test]
    fn legacy_settings_keep_existing_capture_defaults() {
        let value: Settings = serde_json::from_str("{}").unwrap();
        assert!(value.clipboard_on_startup && value.selection_on_startup);
        assert!(value.validate().is_ok());
    }
    #[test]
    fn independent_startup_capture_preferences_round_trip() {
        for (clipboard, selection) in [(false, false), (true, false), (false, true), (true, true)] {
            let value = Settings {
                clipboard_on_startup: clipboard,
                selection_on_startup: selection,
                ..Default::default()
            };
            let json = serde_json::to_string(&value).unwrap();
            let decoded: Settings = serde_json::from_str(&json).unwrap();
            assert_eq!(decoded, value);
            assert!(decoded.validate().is_ok());
        }
    }
}

#[cfg(test)]
mod capture_exclusion_tests {
    use super::*;
    #[test]
    fn native_and_settings_validation_share_limits() {
        let mut settings = Settings::default();
        for names in [
            vec![],
            vec!["x.exe".into(); 100],
            vec!["x.exe".into(); 101],
            vec!["x".repeat(260)],
            vec!["x".repeat(261)],
            vec!["bad\\name.exe".into()],
            vec!["bad/name.exe".into()],
            vec![" bad.exe".into()],
            vec!["bad\0name".into()],
        ] {
            settings.excluded_apps = names;
            assert_eq!(
                settings.validate().is_ok(),
                valid_capture_exclusions(&settings.excluded_apps)
            );
        }
        let excluded = vec!["KeePass.exe".into()];
        assert!(capture_excludes(&excluded, "keepass.EXE"));
        assert!(!capture_excludes(&excluded, ""));
        assert!(!capture_excludes(&excluded, "notepad.exe"));
    }
}
