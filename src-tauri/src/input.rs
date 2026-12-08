//! Fixed or explicitly approved key chords. Batch injection reports failure rather
//! than silently claiming that an elevated application accepted an input event.
fn sequence(keys: &[u16]) -> Result<Vec<(u16, bool)>, String> {
    if keys.is_empty() || keys.len() > 5 || keys.iter().any(|k| *k == 0 || *k > 255) {
        return Err("Invalid keyboard chord".into());
    }
    let mut events = Vec::with_capacity(keys.len() * 2);
    for &k in keys {
        if events.iter().any(|&(v, _)| v == k) {
            return Err("Duplicate keyboard key".into());
        }
        events.push((k, false));
    }
    events.extend(keys.iter().rev().map(|&k| (k, true)));
    Ok(events)
}
#[cfg(windows)]
static INPUT_GATE: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// Serialize all injected batches, including recovery releases after a partial
/// SendInput. Revalidate a target immediately before injecting its chord.
#[cfg(windows)]
pub fn send_checked(keys: &[u16], allowed: impl FnOnce() -> bool) -> Result<(), String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    let events = sequence(keys)?;
    let _gate = INPUT_GATE
        .try_lock()
        .map_err(|_| "Another keyboard action is running; retry")?;
    let modifiers = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN];
    // Do not release a physical key held by the user or modify a shortcut with
    // an already-held modifier. Let the user release the key and explicitly retry.
    let released = || {
        modifiers
            .iter()
            .chain(keys)
            .all(|key| unsafe { GetAsyncKeyState(i32::from(*key)) } >= 0)
    };
    if !released() {
        return Err("Release held keyboard keys and retry".into());
    }
    let input = |(key, up): (u16, bool)| {
        let mut flags = if up { KEYEVENTF_KEYUP } else { 0 };
        if matches!(
            key,
            VK_LWIN
                | VK_RWIN
                | VK_MEDIA_PLAY_PAUSE
                | VK_MEDIA_NEXT_TRACK
                | VK_MEDIA_PREV_TRACK
                | VK_VOLUME_MUTE
                | VK_VOLUME_UP
                | VK_VOLUME_DOWN
        ) {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    };
    let items: Vec<_> = events.iter().copied().map(input).collect();
    let size = std::mem::size_of::<INPUT>() as i32;
    check_dispatch(allowed, released)?;
    let sent = unsafe { SendInput(items.len() as u32, items.as_ptr(), size) } as usize;
    if sent != items.len() {
        // Release only keys that our partial batch pressed but did not release.
        let mut down = Vec::new();
        for &(key, up) in events.iter().take(sent) {
            if up {
                down.retain(|v| *v != key);
            } else {
                down.push(key);
            }
        }
        let release: Vec<_> = down
            .into_iter()
            .rev()
            .map(|key| input((key, true)))
            .collect();
        if !release.is_empty() {
            unsafe {
                SendInput(release.len() as u32, release.as_ptr(), size);
            }
        }
        return Err(
            "Windows did not accept the complete shortcut (possibly an elevated target)".into(),
        );
    }
    Ok(())
}
#[cfg(not(windows))]
pub fn send_checked(_: &[u16], _: impl FnOnce() -> bool) -> Result<(), String> {
    Err("Windows adapter only".into())
}
// Review can involve native window queries. Check physical keyboard state
// again after that review, immediately before sending the key batch.
fn check_dispatch(
    allowed: impl FnOnce() -> bool,
    released: impl FnOnce() -> bool,
) -> Result<(), String> {
    if !allowed() {
        return Err("Action authorization or target changed; no shortcut sent".into());
    }
    if !released() {
        return Err("Release held keyboard keys and retry".into());
    }
    Ok(())
}
/// HWND and PID are both checked; a different window of the same application
/// must not receive the approved action.
fn target_matches(
    target: isize,
    pid: u32,
    foreground: Option<isize>,
    actual_pid: Option<u32>,
) -> bool {
    target != 0 && pid != 0 && foreground == Some(target) && actual_pid == Some(pid)
}
fn authorized_target(allowed: impl FnOnce() -> bool, live: impl FnOnce() -> bool) -> bool {
    allowed() && live()
}
pub fn send_to_target_checked(
    keys: &[u16],
    target: isize,
    pid: u32,
    allowed: impl FnOnce() -> bool,
) -> Result<(), String> {
    // Check policy inside the same gate as SendInput; obtain the actual
    // foreground identity *after* the potentially slow policy review.
    send_checked(keys, || {
        authorized_target(allowed, || {
            target_matches(
                target,
                pid,
                crate::foreground::target(),
                crate::foreground::window_pid(target),
            )
        })
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_window_and_process_are_required() {
        assert!(target_matches(10, 20, Some(10), Some(20)));
        assert!(!target_matches(10, 20, Some(11), Some(20)));
        assert!(!target_matches(10, 20, Some(10), Some(21)));
        assert!(!target_matches(10, 20, None, Some(20)));
        assert!(!target_matches(0, 0, Some(0), Some(0)));
    }
    #[test]
    fn keyboard_state_is_checked_after_authorization_and_rejected_if_changed() {
        let held = std::cell::Cell::new(false);
        assert!(check_dispatch(
            || {
                held.set(true);
                true
            },
            || !held.get()
        )
        .unwrap_err()
        .contains("Release held"));
        assert!(check_dispatch(|| false, || panic!("revoked dispatch checked keys")).is_err());
        assert!(check_dispatch(|| true, || true).is_ok());
    }
    #[test]
    fn revoked_policy_never_reads_or_injects_into_target() {
        assert!(!authorized_target(
            || false,
            || panic!("revoked operation inspected target")
        ));
        assert!(!authorized_target(|| true, || false));
        assert!(authorized_target(|| true, || true));
    }
    #[test]
    fn releases_in_reverse_order() {
        assert_eq!(
            sequence(&[17, 18, 77]).unwrap(),
            vec![
                (17, false),
                (18, false),
                (77, false),
                (77, true),
                (18, true),
                (17, true)
            ]
        );
        assert!(sequence(&[17, 17]).is_err());
        assert!(sequence(&[]).is_err());
    }
}
