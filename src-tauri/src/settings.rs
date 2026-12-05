use opensill_core::settings::Settings;
use std::{
    io::Write,
    path::PathBuf,
    sync::{Arc, Mutex, RwLock},
};
const SETTINGS_LIMIT: usize = 256 * 1024;
fn encode_settings(value: &Settings) -> Result<Vec<u8>, String> {
    let pretty = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    if pretty.len() <= SETTINGS_LIMIT {
        return Ok(pretty);
    }
    // A compact file accepted by init must not become unsavable solely
    // because pretty printing increases its size.
    let compact = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    if compact.len() > SETTINGS_LIMIT {
        return Err("Settings exceed 256 KiB; remove unused extensions".into());
    }
    Ok(compact)
}
#[derive(Default)]
pub struct Preferences {
    state: RwLock<(Arc<Settings>, u64)>,
    path: Mutex<Option<PathBuf>>,
    writer: Mutex<()>,
}
/// The general settings editor receives and can mutate only its own domain.
/// AI endpoint configurations, custom rules, manifests, pins and retention
/// policy are intentionally absent from this IPC DTO.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PanelSettings {
    pub mode: opensill_core::settings::Mode,
    pub default_profile: opensill_core::settings::Profile,
    pub profiles: std::collections::BTreeMap<String, opensill_core::settings::Profile>,
    pub translation_language: String,
    pub browser: String,
    pub terminal_directory: String,
    pub shortener: opensill_core::shortener::Provider,
    pub excluded_apps: Vec<String>,
    pub disabled_builtin_groups: Vec<opensill_core::builtins::Group>,
    pub extra_translation_languages: Vec<String>,
    pub shortcut: String,
    pub clipboard_on_startup: bool,
    pub selection_on_startup: bool,
}
impl From<&Settings> for PanelSettings {
    fn from(s: &Settings) -> Self {
        Self {
            mode: s.mode.clone(),
            default_profile: s.default_profile.clone(),
            profiles: s.profiles.clone(),
            translation_language: s.translation_language.clone(),
            browser: s.browser.clone(),
            terminal_directory: s.terminal_directory.clone(),
            shortener: s.shortener.clone(),
            excluded_apps: s.excluded_apps.clone(),
            disabled_builtin_groups: s.disabled_builtin_groups.clone(),
            extra_translation_languages: s.extra_translation_languages.clone(),
            shortcut: s.shortcut.clone(),
            clipboard_on_startup: s.clipboard_on_startup.clone(),
            selection_on_startup: s.selection_on_startup.clone(),
        }
    }
}
impl PanelSettings {
    pub fn apply(self, s: &mut Settings) {
        s.mode = self.mode;
        s.default_profile = self.default_profile;
        s.profiles = self.profiles;
        s.translation_language = self.translation_language;
        s.browser = self.browser;
        s.terminal_directory = self.terminal_directory;
        s.shortener = self.shortener;
        s.excluded_apps = self.excluded_apps;
        s.disabled_builtin_groups = self.disabled_builtin_groups;
        s.extra_translation_languages = self.extra_translation_languages;
        s.shortcut = self.shortcut;
        s.clipboard_on_startup = self.clipboard_on_startup;
        s.selection_on_startup = self.selection_on_startup;
    }
    pub fn validate(&self) -> Result<(), String> {
        let mut candidate = Settings::default();
        self.clone().apply(&mut candidate);
        candidate.validate()
    }
}
/// Saving unrelated settings cannot invalidate a general panel editor.
pub fn editor_token(s: &Settings) -> String {
    use sha2::{Digest, Sha256};
    let bytes =
        serde_json::to_vec(&PanelSettings::from(s)).expect("serializable panel preferences");
    format!("{:x}", Sha256::digest(bytes))
}
/// Separate optimistic concurrency token for custom actions and plugin manifests.
pub fn extensions_token(s: &Settings) -> String {
    use sha2::{Digest, Sha256};
    let bytes = serde_json::to_vec(&(&s.actions, &s.plugins)).expect("serializable extensions");
    format!("{:x}", Sha256::digest(bytes))
}
impl Preferences {
    #[cfg(test)]
    pub fn update_extensions(
        &self,
        expected: &str,
        actions: Vec<opensill_core::actions::Rule>,
        plugins: Vec<opensill_core::actions::Manifest>,
    ) -> Result<String, String> {
        self.update_extensions_checked(expected, actions, plugins, || Ok(()))
    }
    pub fn update_extensions_checked(
        &self,
        expected: &str,
        actions: Vec<opensill_core::actions::Rule>,
        plugins: Vec<opensill_core::actions::Manifest>,
        current: impl Fn() -> Result<(), String>,
    ) -> Result<String, String> {
        let _writer = self.writer.lock().map_err(|_| "Settings unavailable")?;
        current()?;
        let mut value = self.get();
        if extensions_token(&value) != expected {
            return Err("Extensions changed elsewhere. Reload before saving.".into());
        }
        opensill_core::actions::validate_active_catalog(&actions, &plugins)?;
        value.actions = actions;
        value.plugins = plugins;
        let token = extensions_token(&value);
        self.persist_checked(value, current)?;
        Ok(token)
    }
    pub fn init(&self, dir: PathBuf) -> Result<(), String> {
        let _writer = self.writer.lock().map_err(|_| "Settings unavailable")?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join("settings.json");
        // Leave persistence disabled until the existing file has been read and validated.
        // A corrupt or incompatible settings file must not be overwritten by defaults.
        *self.path.lock().map_err(|_| "Settings unavailable")? = None;
        if path.try_exists().map_err(|e| e.to_string())? {
            use std::io::Read;
            let mut bytes = Vec::new();
            std::fs::File::open(&path)
                .map_err(|e| e.to_string())?
                .take(SETTINGS_LIMIT as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|e| e.to_string())?;
            if bytes.len() > SETTINGS_LIMIT {
                return Err("Settings file too large".into());
            }
            let value: Settings = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            value.validate()?;
            self.publish(value);
        }
        *self.path.lock().map_err(|_| "Settings unavailable")? = Some(path);
        Ok(())
    }
    pub fn shared(&self) -> (Arc<Settings>, u64) {
        self.state.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub fn get(&self) -> Settings {
        (*self.shared().0).clone()
    }
    pub fn persistence_available(&self) -> bool {
        self.path.lock().map(|p| p.is_some()).unwrap_or(false)
    }
    pub fn update(&self, edit: impl FnOnce(&mut Settings)) -> Result<(), String> {
        self.try_update(|value| {
            edit(value);
            Ok(())
        })
    }
    /// Validate mutation preconditions under the same writer lock as persistence.
    pub fn try_update(
        &self,
        edit: impl FnOnce(&mut Settings) -> Result<(), String>,
    ) -> Result<(), String> {
        self.try_update_checked(edit, || Ok(()))
    }
    /// A deferred UI save must still be authorized after waiting for the
    /// settings writer, and after flushing the temporary file. After the
    /// atomic replacement starts, finish publication to keep disk and RAM
    /// consistent rather than treating a late window close as rollback.
    pub fn try_update_checked(
        &self,
        edit: impl FnOnce(&mut Settings) -> Result<(), String>,
        current: impl Fn() -> Result<(), String>,
    ) -> Result<(), String> {
        let _writer = self.writer.lock().map_err(|_| "Settings unavailable")?;
        current()?;
        let mut value = self.get();
        edit(&mut value)?;
        self.persist_checked(value, current)
    }
    #[cfg(test)]
    pub fn update_editor(
        &self,
        expected: &str,
        edit: impl FnOnce(&mut Settings),
    ) -> Result<String, String> {
        self.update_editor_checked(expected, edit, || Ok(()))
    }
    pub fn update_editor_checked(
        &self,
        expected: &str,
        edit: impl FnOnce(&mut Settings),
        current: impl Fn() -> Result<(), String>,
    ) -> Result<String, String> {
        let _writer = self.writer.lock().map_err(|_| "Settings unavailable")?;
        current()?;
        let mut value = self.get();
        if editor_token(&value) != expected {
            return Err("Panel settings changed elsewhere. Reload settings before saving.".into());
        }
        edit(&mut value);
        let token = editor_token(&value);
        self.persist_checked(value, current)?;
        Ok(token)
    }
    pub fn save(&self, value: Settings) -> Result<(), String> {
        let _writer = self.writer.lock().map_err(|_| "Settings unavailable")?;
        self.persist(value)
    }
    fn publish(&self, value: Settings) {
        let mut state = self.state.write().unwrap_or_else(|e| e.into_inner());
        if *state.0 != value {
            state.0 = Arc::new(value);
            state.1 = state.1.wrapping_add(1);
        }
    }
    fn persist(&self, value: Settings) -> Result<(), String> {
        self.persist_checked(value, || Ok(()))
    }
    fn persist_checked(
        &self,
        value: Settings,
        current: impl Fn() -> Result<(), String>,
    ) -> Result<(), String> {
        value.validate()?;
        current()?;
        let path = self
            .path
            .lock()
            .map_err(|_| "Settings unavailable")?
            .clone()
            .ok_or("Settings unavailable: check the settings file and restart before saving")?;
        // Never hold the readers' lock during serialization, fsync or atomic replacement.
        let dir = path.parent().ok_or("No settings parent")?;
        let bytes = encode_settings(&value)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
        tmp.write_all(&bytes)
            .and_then(|_| tmp.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        current()?;
        tmp.persist(path).map_err(|e| e.to_string())?;
        self.publish(value);
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_round_trip() {
        let d = tempfile::tempdir().unwrap();
        let p = Preferences::default();
        p.init(d.path().into()).unwrap();
        let (old, revision) = p.shared();
        let mut s = p.get();
        s.translation_language = "de".into();
        p.save(s.clone()).unwrap();
        assert_ne!(p.shared().1, revision);
        assert_ne!(old.translation_language, "de");
        let q = Preferences::default();
        q.init(d.path().into()).unwrap();
        assert_eq!(q.get(), s);
    }
    #[test]
    fn identical_settings_save_persists_without_revoking_live_context() {
        let d = tempfile::tempdir().unwrap();
        let p = Preferences::default();
        p.init(d.path().into()).unwrap();
        let (old, revision) = p.shared();
        p.save(p.get()).unwrap();
        assert!(d.path().join("settings.json").is_file());
        assert_eq!(p.shared().1, revision);
        assert!(Arc::ptr_eq(&old, &p.shared().0));
        p.try_update(|s| {
            s.translation_language = s.translation_language.clone();
            Ok(())
        })
        .unwrap();
        assert_eq!(p.shared().1, revision);
        p.update(|s| s.translation_language = "de".into()).unwrap();
        assert_ne!(p.shared().1, revision);
    }
    #[test]
    fn rejected_precondition_never_persists_partial_mutation() {
        let d = tempfile::tempdir().unwrap();
        let p = Preferences::default();
        p.init(d.path().into()).unwrap();
        p.save(p.get()).unwrap();
        let revision = p.shared().1;
        let before = std::fs::read(d.path().join("settings.json")).unwrap();
        assert!(p
            .try_update(|s| {
                s.translation_language = "de".into();
                Err("stale edit".into())
            })
            .is_err());
        assert_eq!(p.shared().1, revision);
        assert_eq!(
            std::fs::read(d.path().join("settings.json")).unwrap(),
            before
        );
    }
    #[test]
    fn compact_settings_near_limit_can_be_loaded_and_saved() {
        use opensill_core::actions::{Action, Rule, Trigger};
        let make = |length: usize| {
            let mut s = Settings::default();
            s.actions = (0..80)
                .map(|i| Rule {
                    id: format!("r-{i}"),
                    name: "Copy".into(),
                    enabled: true,
                    trigger: Trigger::Always,
                    action: Action::Copy {
                        template: "x".repeat(length),
                    },
                })
                .collect();
            s
        };
        let mut low = 1;
        let mut high = 4096;
        while low < high {
            let mid = (low + high + 1) / 2;
            if serde_json::to_vec(&make(mid)).unwrap().len() <= SETTINGS_LIMIT {
                low = mid;
            } else {
                high = mid - 1;
            }
        }
        let value = make(low);
        value.validate().unwrap();
        assert!(serde_json::to_vec_pretty(&value).unwrap().len() > SETTINGS_LIMIT);
        let compact = serde_json::to_vec(&value).unwrap();
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("settings.json");
        std::fs::write(&path, &compact).unwrap();
        let p = Preferences::default();
        p.init(d.path().into()).unwrap();
        let revision = p.shared().1;
        p.update(|s| s.translation_language = "de".into()).unwrap();
        assert_ne!(p.shared().1, revision);
        let q = Preferences::default();
        q.init(d.path().into()).unwrap();
        assert_eq!(q.get(), p.get());
        assert_eq!(q.get().translation_language, "de");
        let before = std::fs::read(&path).unwrap();
        let revision = p.shared().1;
        assert!(p.save(make(4096)).is_err());
        assert_eq!(std::fs::read(path).unwrap(), before);
        assert_eq!(p.shared().1, revision);
    }
    #[test]
    fn revocation_after_flush_leaves_disk_memory_and_temporary_files_unchanged() {
        let d = tempfile::tempdir().unwrap();
        let p = Preferences::default();
        p.init(d.path().into()).unwrap();
        p.save(p.get()).unwrap();
        let before = std::fs::read(d.path().join("settings.json")).unwrap();
        let revision = p.shared().1;
        let checks = std::cell::Cell::new(0);
        let result = p.try_update_checked(
            |s| {
                s.translation_language = "de".into();
                Ok(())
            },
            || {
                checks.set(checks.get() + 1);
                if checks.get() == 3 {
                    Err("revoked".into())
                } else {
                    Ok(())
                }
            },
        );
        assert_eq!(result.unwrap_err(), "revoked");
        assert_eq!(checks.get(), 3);
        assert_eq!(
            std::fs::read(d.path().join("settings.json")).unwrap(),
            before
        );
        assert_eq!(p.shared().1, revision);
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);
    }
    #[test]
    fn revoked_editor_and_extensions_never_publish() {
        let d = tempfile::tempdir().unwrap();
        let p = Preferences::default();
        p.init(d.path().into()).unwrap();
        let value = p.get();
        let checks = std::cell::Cell::new(0);
        let current = || {
            checks.set(checks.get() + 1);
            if checks.get() == 3 {
                Err("revoked".into())
            } else {
                Ok(())
            }
        };
        assert_eq!(
            p.update_editor_checked(
                &editor_token(&value),
                |s| s.translation_language = "de".into(),
                &current
            )
            .unwrap_err(),
            "revoked"
        );
        checks.set(0);
        assert_eq!(
            p.update_extensions_checked(&extensions_token(&value), vec![], vec![], &current)
                .unwrap_err(),
            "revoked"
        );
        assert_eq!(p.get(), value);
        assert!(!d.path().join("settings.json").exists());
    }
    #[test]
    fn rejected_update_does_not_publish() {
        let d = tempfile::tempdir().unwrap();
        let p = Preferences::default();
        p.init(d.path().into()).unwrap();
        let revision = p.shared().1;
        assert!(p.update(|s| s.default_profile.thickness = 0).is_err());
        assert_eq!(p.shared().1, revision);
        assert!(p.get().default_profile.thickness > 0);
    }
}

#[cfg(test)]
mod editor_tests {
    use super::*;
    #[test]
    fn panel_editor_projection_does_not_expose_or_overwrite_other_domains() {
        let mut settings = Settings::default();
        settings.ai.model = "private-model".into();
        settings.ai.endpoint = "https://private.example/v1".into();
        settings.quick_apps.push(opensill_core::settings::QuickApp {
            id: "app-test".into(),
            name: "Private tool".into(),
            executable: "C:/private.exe".into(),
        });
        let original = settings.clone();
        let mut projection = PanelSettings::from(&settings);
        let serialized = serde_json::to_value(&projection).unwrap();
        for field in [
            "ai",
            "ai_profiles",
            "actions",
            "plugins",
            "quick_apps",
            "history_policy",
        ] {
            assert!(serialized.get(field).is_none(), "{field}");
        }
        assert!(!serialized.to_string().contains("private.example"));
        let mut invalid = serialized.clone();
        invalid["ai"] = serde_json::json!({});
        assert!(serde_json::from_value::<PanelSettings>(invalid).is_err());
        projection.translation_language = "de".into();
        projection.apply(&mut settings);
        assert_eq!(settings.translation_language, "de");
        assert_eq!(settings.ai, original.ai);
        assert_eq!(settings.quick_apps, original.quick_apps);
        assert_eq!(settings.history_policy, original.history_policy);
    }
    #[test]
    fn rejects_stale_display_edits_but_preserves_unrelated_changes() {
        let d = tempfile::tempdir().unwrap();
        let p = Preferences::default();
        p.init(d.path().into()).unwrap();
        let token = editor_token(&p.get());
        p.update(|s| s.ai.model = "local-model".into()).unwrap();
        let new = p
            .update_editor(&token, |s| s.translation_language = "de".into())
            .unwrap();
        assert_ne!(new, token);
        assert_eq!(p.get().ai.model, "local-model");
        assert!(p
            .update_editor(&token, |s| s.translation_language = "en".into())
            .is_err());
        assert_eq!(p.get().translation_language, "de");
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    #[test]
    fn invalid_settings_are_never_overwritten() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("settings.json");
        std::fs::write(&file, b"{invalid").unwrap();
        let p = Preferences::default();
        assert!(p.init(d.path().into()).is_err());
        assert!(p.save(Settings::default()).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"{invalid");
    }
}

#[cfg(test)]
mod extension_editor_tests {
    use super::*;
    #[test]
    fn rejects_stale_extension_edits_without_overwriting_other_settings() {
        use opensill_core::actions::{Action, Rule, Trigger};
        let d = tempfile::tempdir().unwrap();
        let prefs = Preferences::default();
        prefs.init(d.path().into()).unwrap();
        let original = extensions_token(&prefs.get());
        prefs
            .update(|s| s.translation_language = "de".into())
            .unwrap();
        let rule = Rule {
            id: "one".into(),
            name: "One".into(),
            enabled: true,
            trigger: Trigger::Always,
            action: Action::Copy {
                template: "value".into(),
            },
        };
        let next = prefs
            .update_extensions(&original, vec![rule.clone()], vec![])
            .unwrap();
        assert_ne!(original, next);
        assert!(prefs.update_extensions(&original, vec![], vec![]).is_err());
        assert_eq!(prefs.get().actions, vec![rule]);
        assert_eq!(prefs.get().translation_language, "de");
        assert!(prefs.update_extensions(&next, vec![], vec![]).is_ok());
    }
}

/// Only changed paths are checked at save time. An unplugged disk or removed
/// browser must not make unrelated settings impossible to edit or recover.
pub fn validate_path_edits(current: &Settings, proposed: &Settings) -> Result<(), String> {
    use std::path::Path;
    if proposed.browser != current.browser && !proposed.browser.is_empty() {
        crate::local_path::executable_directory(Path::new(&proposed.browser))
            .map_err(|e| format!("Browser executable: {e}"))?;
    }
    if proposed.terminal_directory != current.terminal_directory
        && !proposed.terminal_directory.is_empty()
    {
        let dir = Path::new(&proposed.terminal_directory);
        if !crate::local_path::existing(dir) || !dir.is_dir() {
            return Err("Terminal directory must be an existing local folder".into());
        }
    }
    Ok(())
}
#[tauri::command]
pub async fn choose_setting_path(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    kind: String,
) -> Result<Option<String>, String> {
    crate::require_utility(&app, &window, "utility-settings")?;
    use tauri::Manager;
    use tauri_plugin_dialog::DialogExt;
    let lease = app.state::<crate::SettingsSave>().0.acquire()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        crate::require_utility(&app, &window, "utility-settings")?;
        let picked = match kind.as_str() {
            "browser" => app
                .dialog()
                .file()
                .add_filter("Windows executable", &["exe"])
                .blocking_pick_file(),
            "terminal_directory" => app.dialog().file().blocking_pick_folder(),
            _ => return Err("Unknown path setting".into()),
        };
        let Some(picked) = picked else {
            return Ok(None);
        };
        let path = picked.into_path().map_err(|e| e.to_string())?;
        if kind == "browser" {
            crate::local_path::executable_directory(&path)?;
        } else if !crate::local_path::existing(&path) || !path.is_dir() {
            return Err("Choose an existing local directory".into());
        }
        let value = path.to_str().ok_or("Unsupported path encoding")?;
        if value.len() > 1024 || value.chars().any(char::is_control) {
            return Err("Path is too long or contains control characters".into());
        }
        crate::require_utility(&app, &window, "utility-settings")?;
        Ok(Some(value.to_owned()))
    })
    .await
    .map_err(|e| e.to_string())?
}
#[cfg(test)]
mod path_edit_tests {
    use super::*;
    #[test]
    fn only_changed_paths_require_native_validation() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir
            .path()
            .join("missing.exe")
            .to_string_lossy()
            .into_owned();
        let old = Settings {
            browser: missing.clone(),
            terminal_directory: missing.clone(),
            ..Default::default()
        };
        assert!(validate_path_edits(&old, &old).is_ok());
        let mut next = old.clone();
        next.browser = String::new();
        next.terminal_directory = String::new();
        assert!(validate_path_edits(&old, &next).is_ok());
        let existing = dir.path().join("browser.exe");
        std::fs::write(&existing, b"fixture").unwrap();
        next.browser = existing.to_string_lossy().into_owned();
        next.terminal_directory = dir.path().to_string_lossy().into_owned();
        assert!(validate_path_edits(&old, &next).is_ok());
        next.terminal_directory = next.browser.clone();
        assert!(validate_path_edits(&old, &next).is_err());
        next.terminal_directory = String::new();
        next.browser = dir.path().join("other.exe").to_string_lossy().into_owned();
        assert!(validate_path_edits(&old, &next).is_err());
    }
}

#[cfg(test)]
mod startup_privacy_tests {
    use super::*;
    #[test]
    fn startup_privacy_is_persisted_and_part_of_editor_conflict_detection() {
        let d = tempfile::tempdir().unwrap();
        let prefs = Preferences::default();
        prefs.init(d.path().into()).unwrap();
        let token = editor_token(&prefs.get());
        let next = prefs
            .update_editor(&token, |s| {
                s.clipboard_on_startup = false;
                s.selection_on_startup = false;
            })
            .unwrap();
        assert_ne!(token, next);
        assert!(prefs
            .update_editor(&token, |s| s.clipboard_on_startup = true)
            .is_err());
        let recovered = Preferences::default();
        recovered.init(d.path().into()).unwrap();
        assert!(!recovered.get().clipboard_on_startup && !recovered.get().selection_on_startup);
    }
}
