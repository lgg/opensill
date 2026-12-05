//! Native widget commands for audio, playback, calls and countdowns.
use crate::{
    audio, confirm_native, current_window, displays, ensure_running, foreground, input,
    media_state, panel_context, require_current_window, require_utility_label, settings, timer,
};
use tauri::Manager;

#[tauri::command]
pub async fn microphone(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    muted: Option<bool>,
    expected_device: Option<String>,
    state: tauri::State<'_, media_state::MediaState>,
) -> Result<audio::Microphone, String> {
    panel_context::require_widget(&app, &window, |p| p.show_call)?;
    let Some(muted) = muted else {
        return state
            .get()
            .microphone
            .ok_or("Microphone unavailable".into());
    };
    let state = state.inner().clone();
    let expected = expected_device
        .filter(|s| audio::valid_device_token(s))
        .ok_or("Refresh microphone before changing it")?;
    tauri::async_runtime::spawn_blocking(move || {
        panel_context::require_widget(&app, &window, |p| p.show_call)?;
        state.change_mic(muted, expected, || {
            panel_context::require_widget(&app, &window, |p| p.show_call).is_err()
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn speaker_volume(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, media_state::MediaState>,
    volume: Option<u8>,
    muted: Option<bool>,
    delta: Option<i8>,
    expected_device: Option<String>,
) -> Result<audio::Speaker, String> {
    panel_context::require_desktop_or_widget(&app, &window, |p| p.show_media || p.show_call)?;
    if volume.is_none() && muted.is_none() && delta.is_none() {
        return state.get().speaker.ok_or("Speaker unavailable".into());
    }
    if !audio::valid_speaker_request(volume, muted, delta) {
        return Err("Choose one valid speaker operation".into());
    }
    let state = state.inner().clone();
    let expected = expected_device
        .filter(|s| audio::valid_device_token(s))
        .ok_or("Refresh speaker before changing it")?;
    tauri::async_runtime::spawn_blocking(move || {
        panel_context::require_desktop_or_widget(&app, &window, |p| p.show_media || p.show_call)?;
        state.change_speaker(volume, muted, delta, expected, || {
            panel_context::require_desktop_or_widget(&app, &window, |p| p.show_media || p.show_call)
                .is_err()
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub fn timer_set(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, timer::CallTimer>,
    running: bool,
    expected_token: String,
) -> Result<timer::CallStatus, String> {
    panel_context::require_widget(&app, &window, |p| p.show_call)?;
    state.set(running, &expected_token)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MediaAction {
    Play,
    Pause,
    PlayPause,
    Next,
    Previous,
    Mute,
    VolumeUp,
    VolumeDown,
}

impl MediaAction {
    fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "play" => Self::Play,
            "pause" => Self::Pause,
            "play_pause" => Self::PlayPause,
            "next" => Self::Next,
            "previous" => Self::Previous,
            "mute" => Self::Mute,
            "volume_up" => Self::VolumeUp,
            "volume_down" => Self::VolumeDown,
            _ => return None,
        })
    }

    fn session_command(self) -> Option<&'static str> {
        match self {
            Self::Play => Some("play"),
            Self::Pause => Some("pause"),
            Self::PlayPause => Some("play_pause"),
            Self::Next => Some("next"),
            Self::Previous => Some("previous"),
            Self::Mute | Self::VolumeUp | Self::VolumeDown => None,
        }
    }

    fn visible(self, profile: &opensill_core::settings::Profile) -> bool {
        profile.show_media || (self.session_command().is_none() && profile.show_call)
    }

    fn fallback_key(self, expected_app: Option<&str>) -> Option<u16> {
        // Never send a global playback key for a reviewed specific session
        // that disappeared, and never emulate exact play/pause with a toggle.
        match self {
            Self::PlayPause if expected_app.is_none() => Some(0xb3),
            Self::Next if expected_app.is_none() => Some(0xb0),
            Self::Previous if expected_app.is_none() => Some(0xb1),
            Self::Mute => Some(0xad),
            Self::VolumeUp => Some(0xaf),
            Self::VolumeDown => Some(0xae),
            _ => None,
        }
    }
}

#[tauri::command]
pub async fn media_key(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    action: String,
    expected_app: Option<String>,
    state: tauri::State<'_, media_state::MediaState>,
) -> Result<(), String> {
    let action = MediaAction::parse(&action).ok_or("Unknown media action")?;
    panel_context::require_widget(&app, &window, |p| action.visible(p))?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let allowed = || panel_context::require_widget(&app, &window, |p| action.visible(p));
        allowed()?;
        if let Some(command) = action.session_command() {
            match state.control(command, expected_app.as_deref(), || allowed().is_err())? {
                Some(true) => return Ok(()),
                Some(false) => return Err("The active media session rejected this action".into()),
                None => {}
            }
        }
        let key = action
            .fallback_key(expected_app.as_deref())
            .ok_or("Media session disappeared; refresh before retrying")?;
        allowed()?;
        input::send_checked(&[key], || allowed().is_ok())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn end_call(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    executable: String,
    target_token: String,
) -> Result<bool, String> {
    panel_context::require_widget(&app, &window, |p| p.show_call)?;
    let control = opensill_core::calls::end_control(&executable)
        .ok_or("No verified default shortcut for this application")?;
    let (target, pid) = panel_context::checked_target(&app, &window, Some(&target_token))?;
    if !foreground::window_executable(target).eq_ignore_ascii_case(&executable) {
        return Err("Target application changed".into());
    }
    let topology = app.state::<displays::DisplayState>().topology_generation();
    tauri::async_runtime::spawn_blocking(move||{
        panel_context::require_widget(&app,&window,|p|p.show_call)?;
        if app.state::<displays::DisplayState>().topology_generation()!=topology||panel_context::checked_target(&app,&window,Some(&target_token))? != (target,pid){
            return Err("Call target or monitor changed; choose the action again".into());
        }
        let question=format!("Send {} to the active {} window?\nThis uses the application's default shortcut. It may end an active call. If you changed the app's shortcuts, cancel.",control.shortcut,executable);
        if !confirm_native(&app,control.name,&question)?{return Ok(false);}
        let allowed=||{
            let prefs=app.state::<settings::Preferences>().shared().0;
            app.state::<displays::DisplayState>().topology_generation()==topology&&current_window(&app,&window)&&prefs.profile(window.label()).enabled&&prefs.profile(window.label()).show_call&&ensure_running(&app).is_ok()
        };
        if !allowed(){return Err("Call controls or display changed; no shortcut sent".into());}
        if foreground::window_pid(target)!=Some(pid)||!foreground::restore_target(target)||!foreground::executable().eq_ignore_ascii_case(&executable){return Err("Target window lost focus; no shortcut sent".into());}
        input::send_to_target_checked(&opensill_core::actions::parse_chord(control.shortcut)?,target,pid,||allowed()&&foreground::window_executable(target).eq_ignore_ascii_case(&executable))?;
        Ok(true)
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
pub fn countdown_start(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, timer::Countdown>,
    minutes: u32,
    expected_token: String,
) -> Result<timer::CountdownStatus, String> {
    panel_context::require_desktop_or_widget(&app, &window, |p| p.show_countdown)?;
    state.start(minutes, &expected_token)
}
#[tauri::command]
pub fn countdown_set_paused(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, timer::Countdown>,
    paused: bool,
    expected_token: String,
) -> Result<timer::CountdownStatus, String> {
    panel_context::require_desktop_or_widget(&app, &window, |p| p.show_countdown)?;
    state.set_paused(paused, &expected_token)
}
#[tauri::command]
pub fn countdown_stop(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, timer::Countdown>,
    expected_token: String,
) -> Result<timer::CountdownStatus, String> {
    panel_context::require_desktop_or_widget(&app, &window, |p| p.show_countdown)?;
    state.stop(&expected_token)
}
#[tauri::command]
pub fn countdown_status(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, timer::Countdown>,
) -> Result<timer::CountdownStatus, String> {
    require_utility_label(window.label(), "utility-desktop")?;
    require_current_window(&app, &window)?;
    Ok(state.status())
}

#[cfg(test)]
mod media_scope_tests {
    use super::*;
    fn media_action_visible(profile: &opensill_core::settings::Profile, action: &str) -> bool {
        MediaAction::parse(action).is_some_and(|action| action.visible(profile))
    }

    #[test]
    fn only_generic_playback_actions_may_fall_back_to_global_keys() {
        for (command, key) in [("play_pause", 0xb3), ("next", 0xb0), ("previous", 0xb1)] {
            let action = MediaAction::parse(command).unwrap();
            assert_eq!(action.session_command(), Some(command));
            assert_eq!(action.fallback_key(None), Some(key));
            assert_eq!(action.fallback_key(Some("player.exe")), None);
        }
        for command in ["play", "pause"] {
            let action = MediaAction::parse(command).unwrap();
            assert_eq!(action.fallback_key(None), None);
            assert_eq!(action.fallback_key(Some("player.exe")), None);
        }
        for command in ["mute", "volume_up", "volume_down"] {
            let action = MediaAction::parse(command).unwrap();
            assert!(action.session_command().is_none());
            assert!(action.fallback_key(None).is_some());
        }
        assert!(MediaAction::parse("invalid").is_none());
    }

    #[test]
    fn call_only_profiles_can_control_speaker_without_enabling_playback() {
        let mut p = opensill_core::settings::Profile::default();
        p.show_media = false;
        p.show_call = true;
        for action in ["volume_up", "volume_down", "mute"] {
            assert!(media_action_visible(&p, action));
        }
        for action in ["play", "pause", "play_pause", "next", "previous", "invalid"] {
            assert!(!media_action_visible(&p, action));
        }
        p.show_call = false;
        assert!(!media_action_visible(&p, "volume_up"));
        p.show_media = true;
        assert!(media_action_visible(&p, "volume_up"));
        assert!(media_action_visible(&p, "play"));
        assert!(!media_action_visible(&p, "invalid"));
    }
}
