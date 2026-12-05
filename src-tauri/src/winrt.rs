//! Native Windows 10 media and OCR adapters. Initialize COM per blocking operation.
use serde::{Deserialize, Serialize};
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct MediaInfo {
    pub title: String,
    pub artist: String,
    pub app: String,
    pub playing: bool,
    pub can_play: bool,
    pub can_pause: bool,
    pub can_toggle: bool,
    pub can_next: bool,
    pub can_previous: bool,
}
#[cfg(windows)]
pub(crate) struct Com;
#[cfg(windows)]
impl Com {
    pub(crate) fn init() -> Result<Self, String> {
        use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED).map_err(|e| e.to_string())?;
        }
        Ok(Self)
    }
}
#[cfg(windows)]
impl Drop for Com {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::WinRT::RoUninitialize() }
    }
}
fn bounded_media_label(value: String) -> String {
    value
        .chars()
        .filter(|c| !c.is_control() && !opensill_core::hidden_review_char(*c))
        .take(512)
        .collect()
}
pub(crate) fn valid_media_app(value: &str) -> bool {
    !value.trim().is_empty()
        && value.len() <= 1024
        && !value
            .chars()
            .any(|c| c.is_control() || opensill_core::hidden_review_char(c))
}
#[cfg(windows)]
pub fn media() -> Result<Option<MediaInfo>, String> {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    let _com = Com::init()?;
    let manager = Manager::RequestAsync()
        .and_then(|v| v.join())
        .map_err(|e| e.to_string())?;
    let session = match manager.GetCurrentSession() {
        Ok(session) => session,
        Err(e) if e.code() == windows::core::Error::empty().code() => return Ok(None),
        Err(e) => return Err(format!("Cannot query current media session: {e}")),
    };
    let info = session
        .TryGetMediaPropertiesAsync()
        .and_then(|v| v.join())
        .map_err(|e| e.to_string())?;
    let playback = session.GetPlaybackInfo().map_err(|e| e.to_string())?;
    let playing = playback.PlaybackStatus().map_err(|e| e.to_string())? == Status::Playing;
    let controls = playback.Controls().map_err(|e| e.to_string())?;
    let can_play = controls.IsPlayEnabled().unwrap_or(false);
    let can_pause = controls.IsPauseEnabled().unwrap_or(false);
    let can_toggle = controls.IsPlayPauseToggleEnabled().unwrap_or(false);
    let can_next = controls.IsNextEnabled().unwrap_or(false);
    let can_previous = controls.IsPreviousEnabled().unwrap_or(false);
    let app = session
        .SourceAppUserModelId()
        .map(|v| v.to_string_lossy())
        .unwrap_or_default();
    let identified = valid_media_app(&app);
    Ok(Some(MediaInfo {
        title: bounded_media_label(
            info.Title()
                .map(|v| v.to_string_lossy())
                .unwrap_or_default(),
        ),
        artist: bounded_media_label(
            info.Artist()
                .map(|v| v.to_string_lossy())
                .unwrap_or_default(),
        ),
        app: if identified { app } else { String::new() },
        playing,
        can_play: identified && can_play,
        can_pause: identified && can_pause,
        can_toggle: identified && can_toggle,
        can_next: identified && can_next,
        can_previous: identified && can_previous,
    }))
}
#[cfg(not(windows))]
pub fn media() -> Result<Option<MediaInfo>, String> {
    Err("Windows adapter only".into())
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct OcrLanguage {
    pub tag: String,
    pub name: String,
}
pub(crate) fn valid_ocr_language(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 85
        && tag.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && tag
            .split('-')
            .all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_alphanumeric()))
}
fn normalize_languages(values: impl IntoIterator<Item = OcrLanguage>) -> Vec<OcrLanguage> {
    let mut result = Vec::new();
    for mut item in values.into_iter().take(256) {
        if !valid_ocr_language(&item.tag)
            || result
                .iter()
                .any(|old: &OcrLanguage| old.tag.eq_ignore_ascii_case(&item.tag))
        {
            continue;
        }
        item.name = item
            .name
            .chars()
            .filter(|c| !c.is_control() && !opensill_core::hidden_review_char(*c))
            .take(128)
            .collect();
        if item.name.trim().is_empty() {
            item.name = item.tag.clone();
        }
        result.push(item);
    }
    result.sort_by(|a, b| a.tag.to_ascii_lowercase().cmp(&b.tag.to_ascii_lowercase()));
    result
}
#[cfg(windows)]
pub fn ocr_languages() -> Result<Vec<OcrLanguage>, String> {
    use windows::Media::Ocr::OcrEngine;
    let _com = Com::init()?;
    let installed = OcrEngine::AvailableRecognizerLanguages().map_err(|e| e.to_string())?;
    let count = installed.Size().map_err(|e| e.to_string())?;
    let mut result = Vec::new();
    for i in 0..count.min(256) {
        let language = installed.GetAt(i).map_err(|e| e.to_string())?;
        let tag = language
            .LanguageTag()
            .map_err(|e| e.to_string())?
            .to_string_lossy();
        let name = language
            .DisplayName()
            .map(|v| v.to_string_lossy())
            .unwrap_or_default();
        result.push(OcrLanguage { tag, name });
    }
    Ok(normalize_languages(result))
}
#[cfg(not(windows))]
pub fn ocr_languages() -> Result<Vec<OcrLanguage>, String> {
    Err("Windows adapter only".into())
}
fn valid_ocr_size(size: u64) -> bool {
    size > 0 && size <= 100 * 1024 * 1024
}
#[cfg(windows)]
pub fn ocr(path: &std::path::Path, language: Option<&str>) -> Result<String, String> {
    use windows::{
        core::HSTRING,
        Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat},
        Media::Ocr::OcrEngine,
        Storage::{FileAccessMode, StorageFile},
    };
    // Revalidate inside the isolated worker, not only in the requesting UI process.
    let path = crate::local_path::resolved_file(path)?;
    if !valid_ocr_size(std::fs::metadata(&path).map_err(|e| e.to_string())?.len()) {
        return Err("Image is empty or exceeds 100 MB".into());
    }
    let _com = Com::init()?;
    let engine = if let Some(tag) = language {
        if !valid_ocr_language(tag) {
            return Err("Invalid OCR language tag".into());
        }
        let language = windows::Globalization::Language::CreateLanguage(&HSTRING::from(tag))
            .map_err(|_| "Invalid OCR language")?;
        if !OcrEngine::IsLanguageSupported(&language).map_err(|e| e.to_string())? {
            return Err("Selected Windows OCR language is not installed; reload languages".into());
        }
        OcrEngine::TryCreateFromLanguage(&language)
            .map_err(|_| "Cannot create the selected Windows OCR recognizer")?
    } else {
        OcrEngine::TryCreateFromUserProfileLanguages()
            .map_err(|_| "Install a Windows OCR language pack")?
    };
    let path_text = path.to_str().ok_or("Unsupported path encoding")?;
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path_text))
        .and_then(|v| v.join())
        .map_err(|e| e.to_string())?;
    let stream = file
        .OpenAsync(FileAccessMode::Read)
        .and_then(|v| v.join())
        .map_err(|e| e.to_string())?;
    // Inspect the actual opened WinRT stream, not just the earlier path.
    let size = stream.Size().map_err(|e| e.to_string())?;
    if !valid_ocr_size(size) {
        return Err("Image is empty or exceeds 100 MB".into());
    }
    let decoder = BitmapDecoder::CreateAsync(&stream)
        .and_then(|v| v.join())
        .map_err(|e| e.to_string())?;
    let max = OcrEngine::MaxImageDimension().map_err(|e| e.to_string())?;
    let width = decoder.PixelWidth().map_err(|e| e.to_string())?;
    let height = decoder.PixelHeight().map_err(|e| e.to_string())?;
    if width == 0
        || height == 0
        || width > max
        || height > max
        || u64::from(width) * u64::from(height) > 40_000_000
    {
        return Err(format!(
            "Image exceeds Windows OCR limits ({max}px per side, 40 million pixels); resize first"
        ));
    }
    let bitmap = decoder
        .GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore)
        .and_then(|v| v.join())
        .map_err(|e| e.to_string())?;
    let result = engine
        .RecognizeAsync(&bitmap)
        .and_then(|v| v.join())
        .map_err(|e| e.to_string())?;
    result
        .Text()
        .map(|v| v.to_string_lossy())
        .map_err(|e| e.to_string())
}
#[cfg(not(windows))]
pub fn ocr(_: &std::path::Path, _: Option<&str>) -> Result<String, String> {
    Err("Windows adapter only".into())
}

// A generic fallback button was rendered without an identified native
// session. It must not silently become a targeted action on a new session.
fn same_media_session(expected_app: Option<&str>, actual: &str) -> bool {
    valid_media_app(actual) && expected_app == Some(actual)
}
fn playback_satisfied(action: &str, playing: bool) -> bool {
    matches!((action, playing), ("play", true) | ("pause", false))
}
#[cfg(windows)]
pub fn media_control(action: &str, expected_app: Option<&str>) -> Result<Option<bool>, String> {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    let _com = Com::init()?;
    let manager = Manager::RequestAsync()
        .and_then(|v| v.join())
        .map_err(|e| e.to_string())?;
    let session = match manager.GetCurrentSession() {
        Ok(session) => session,
        // windows-core projects a successful null interface as Error::empty(),
        // not an ordinary COM failure (such as access denied).
        Err(e) if e.code() == windows::core::Error::empty().code() => {
            return if expected_app.is_some() {
                Err("Media session changed; retry".into())
            } else {
                Ok(None)
            };
        }
        Err(e) => return Err(format!("Cannot query current media session: {e}")),
    };
    let actual = session
        .SourceAppUserModelId()
        .map_err(|e| e.to_string())?
        .to_string_lossy();
    if !same_media_session(expected_app, &actual) {
        return Err("Media session identity unavailable or changed; refresh and retry".into());
    }
    let playback = session.GetPlaybackInfo().map_err(|e| e.to_string())?;
    let playing = playback.PlaybackStatus().map_err(|e| e.to_string())? == Status::Playing;
    // The label "Play"/"Pause" expresses the intended state. A second
    // click from another monitor cannot reverse the first one.
    if playback_satisfied(action, playing) {
        return Ok(Some(true));
    }
    let controls = playback.Controls().map_err(|e| e.to_string())?;
    let supported = match action {
        "play" => controls.IsPlayEnabled(),
        "pause" => controls.IsPauseEnabled(),
        "next" => controls.IsNextEnabled(),
        "previous" => controls.IsPreviousEnabled(),
        // Only offered as a generic system key when no native session was
        // identified. Never toggle an identified session with this action.
        _ => return Err("Unknown targeted media action".into()),
    }
    .map_err(|e| e.to_string())?;
    if !supported {
        // Some players implement only TryTogglePlayPauseAsync. Preserve
        // compatibility but re-read the state and capability before toggling;
        // never toggle an already satisfied explicit Play/Pause request.
        if !matches!(action, "play" | "pause") {
            return Ok(Some(false));
        }
        let latest = session.GetPlaybackInfo().map_err(|e| e.to_string())?;
        let playing = latest.PlaybackStatus().map_err(|e| e.to_string())? == Status::Playing;
        if playback_satisfied(action, playing) {
            return Ok(Some(true));
        }
        if !latest
            .Controls()
            .and_then(|c| c.IsPlayPauseToggleEnabled())
            .map_err(|e| e.to_string())?
        {
            return Ok(Some(false));
        }
        return session
            .TryTogglePlayPauseAsync()
            .and_then(|v| v.join())
            .map(Some)
            .map_err(|e| e.to_string());
    }
    let result = match action {
        "play" => session.TryPlayAsync(),
        "pause" => session.TryPauseAsync(),
        "next" => session.TrySkipNextAsync(),
        "previous" => session.TrySkipPreviousAsync(),
        _ => return Err("Unknown media action".into()),
    }
    .and_then(|v| v.join())
    .map_err(|e| e.to_string())?;
    Ok(Some(result))
}
#[cfg(not(windows))]
pub fn media_control(_: &str, _: Option<&str>) -> Result<Option<bool>, String> {
    Err("Windows adapter only".into())
}

#[cfg(test)]
mod metadata_tests {
    use super::*;
    #[test]
    fn generic_control_does_not_target_newly_discovered_session() {
        assert!(!same_media_session(None, "player.exe"));
        assert!(!same_media_session(Some("old.exe"), "player.exe"));
        assert!(!same_media_session(Some(""), ""));
        assert!(same_media_session(Some("player.exe"), "player.exe"));
    }
    #[test]
    fn explicit_playback_does_not_reverse_already_satisfied_state() {
        assert!(playback_satisfied("play", true));
        assert!(playback_satisfied("pause", false));
        assert!(!playback_satisfied("play", false));
        assert!(!playback_satisfied("pause", true));
        for action in ["next", "previous", "play_pause"] {
            assert!(!playback_satisfied(action, true));
            assert!(!playback_satisfied(action, false));
        }
    }
    #[test]
    fn bounds_metadata_without_truncating_identity() {
        assert_eq!(bounded_media_label("😀".repeat(513)).chars().count(), 512);
        assert_eq!(bounded_media_label("a\0b".into()), "ab");
        assert_eq!(
            bounded_media_label("song\u{202e}name\u{2069}".into()),
            "songname"
        );
        assert!(!valid_media_app("player\u{202e}.exe"));
        assert!(valid_media_app("player.exe"));
        assert!(!valid_media_app(" "));
        assert!(!valid_media_app("a\0b"));
        assert!(!valid_media_app(&"x".repeat(1025)));
    }
}

#[cfg(test)]
mod ocr_language_tests {
    use super::*;
    #[test]
    fn ocr_encoded_size_checks_include_empty_and_opened_stream_boundary() {
        assert!(!valid_ocr_size(0));
        assert!(valid_ocr_size(1));
        assert!(valid_ocr_size(100 * 1024 * 1024));
        assert!(!valid_ocr_size(100 * 1024 * 1024 + 1));
        assert!(!valid_ocr_size(u64::MAX));
    }
    #[test]
    fn accepts_language_tags_not_paths_or_arbitrary_parameters() {
        for value in ["ru", "ru-RU", "en-US", "zh-Hans-CN", "es-419"] {
            assert!(valid_ocr_language(value));
        }
        for value in [
            "",
            "-en",
            "en-",
            "en--US",
            "en_US",
            "../en",
            "en\nUS",
            "1en",
            "русский",
        ] {
            assert!(!valid_ocr_language(value), "{value}");
        }
        assert!(!valid_ocr_language(&"a".repeat(86)));
    }
    #[test]
    fn installed_language_list_is_bounded_unique_and_safe_for_display() {
        let make = |tag: &str, name: &str| OcrLanguage {
            tag: tag.into(),
            name: name.into(),
        };
        let result = normalize_languages([
            make("ru-RU", "Русский"),
            make("RU-ru", "duplicate"),
            make("en-US", "English\u{202e}\n"),
            make("bad/tag", "bad"),
            make("de-DE", ""),
        ]);
        assert_eq!(
            result,
            vec![
                make("de-DE", "de-DE"),
                make("en-US", "English"),
                make("ru-RU", "Русский")
            ]
        );
        assert_eq!(
            normalize_languages((0..400).map(|i| make(&format!("x-{i}"), "test"))).len(),
            256
        );
    }
}
