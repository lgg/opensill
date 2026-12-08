//! Recovery and lifetime controls are reachable even when all panels are hidden.
#[cfg(windows)]
pub fn install(app: &tauri::AppHandle) -> tauri::Result<()> {
    use tauri::{
        menu::{Menu, MenuItem},
        tray::TrayIconBuilder,
        Manager,
    };
    let settings = MenuItem::with_id(app, "settings", "Open settings", true, None::<&str>)?;
    let focus = MenuItem::with_id(app, "focus", "Focus panel", true, None::<&str>)?;
    let pause = MenuItem::with_id(
        app,
        "pause",
        "Pause / resume clipboard capture",
        true,
        None::<&str>,
    )?;
    let pause_selection = MenuItem::with_id(
        app,
        "pause-selection",
        "Pause / resume selected-text capture",
        true,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", "Quit OpenSill", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&settings, &focus, &pause, &pause_selection, &quit])?;
    let icon = app.default_window_icon().cloned().unwrap_or_else(|| {
        let mut pixels = Vec::with_capacity(16 * 16 * 4);
        for y in 0..16 {
            for x in 0..16 {
                let color = if (3..13).contains(&x) && (4..12).contains(&y) {
                    [117, 197, 255, 255]
                } else {
                    [26, 44, 64, 255]
                };
                pixels.extend_from_slice(&color);
            }
        }
        tauri::image::Image::new_owned(pixels, 16, 16)
    });
    TrayIconBuilder::with_id("opensill-tray")
        .icon(icon)
        .tooltip("OpenSill")
        .menu(&menu)
        .on_menu_event(|app, event| {
            match event.id().as_ref() {
                "settings" => {
                    let handle = app.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Err(e) = crate::show_settings_at(handle, None).await {
                            eprintln!("Settings: {e}");
                        }
                    });
                }
                "focus" => crate::displays::keyboard_focus(app),
                "pause" => {
                    let state = app
                        .state::<crate::clipboard::ClipboardState>()
                        .inner()
                        .clone();
                    let history = app.state::<crate::history::History>().inner().clone();
                    // Use the same transition gate as the panel IPC. Invert the
                    // current value under that gate, not a stale menu snapshot.
                    tauri::async_runtime::spawn_blocking(move || {
                        if let Err(e) = history.capture_transition(|| {
                            state.set_enabled(!state.enabled());
                            Ok(())
                        }) {
                            eprintln!("Clipboard capture toggle: {e}");
                        }
                    });
                }
                "pause-selection" => {
                    let state = app.state::<crate::selection::SelectionState>();
                    if !state.toggle() {
                        app.state::<crate::panel_context::KeyboardContext>()
                            .discard_selection();
                    }
                }
                "quit" => crate::quit_at(app.clone()),
                _ => {}
            }
        })
        .build(app)?;
    Ok(())
}
#[cfg(not(windows))]
pub fn install(_: &tauri::AppHandle) -> tauri::Result<()> {
    Ok(())
}
