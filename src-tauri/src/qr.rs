//! QR preview ownership, native clipboard export and non-overwriting save.
use crate::{
    clipboard_formats, clipboard_write, files, require_current_window, require_utility,
    require_utility_label, utility,
};
use std::sync::Mutex;
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

#[derive(Default)]
pub(crate) struct QrPreview(Mutex<QrStore>, utility::Busy);
impl QrPreview {
    pub(crate) fn clear(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).record = None;
    }
}
#[derive(Default)]
struct QrStore {
    generation: u64,
    record: Option<QrRecord>,
}
struct QrRecord {
    svg: String,
    png: Vec<u8>,
    dib: Vec<u8>,
    token: String,
}
#[derive(serde::Serialize)]
pub struct QrView {
    svg: String,
    token: String,
}
impl QrStore {
    fn publish(&mut self, svg: String, png: Vec<u8>, dib: Vec<u8>) {
        self.generation = self.generation.wrapping_add(1);
        self.record = Some(QrRecord {
            svg,
            png,
            dib,
            token: self.generation.to_string(),
        });
    }
    fn checked(&self, token: &str) -> Result<&QrRecord, String> {
        self.record
            .as_ref()
            .filter(|r| r.token == token)
            .ok_or("QR changed or closed; reload it first".into())
    }
    fn view(&self) -> Result<QrView, String> {
        let r = self.record.as_ref().ok_or("QR unavailable")?;
        Ok(QrView {
            svg: r.svg.clone(),
            token: r.token.clone(),
        })
    }
}
fn qr_pixels(text: &str) -> Result<(Vec<u8>, Vec<u8>), String> {
    let image = opensill_core::qr_bitmap(text)?;
    let png = opensill_core::images::encode(&image, "png", 100)?;
    let bmp = opensill_core::images::encode(&image, "bmp", 100)?;
    // CF_DIB is a packed bitmap without the 14-byte BITMAPFILEHEADER.
    // The encoder receives RGB8, so no palette or external pixel data.
    if bmp.len() < 54 || !bmp.starts_with(b"BM") {
        return Err("Invalid QR bitmap".into());
    }
    Ok((png, bmp[14..].to_vec()))
}
pub(crate) fn show_qr(
    app: &tauri::AppHandle,
    monitor: Option<tauri::window::Monitor>,
    text: &str,
    current: impl Fn() -> Result<(), String>,
) -> Result<(), String> {
    let _lease = app.state::<QrPreview>().1.acquire()?;
    current()?;
    let svg = opensill_core::qr_svg(text)?;
    let (png, dib) = qr_pixels(text)?;
    current()?;
    app.state::<QrPreview>()
        .0
        .lock()
        .map_err(|_| "QR state unavailable")?
        .publish(svg, png, dib);
    if let Err(e) = utility::show(
        app,
        monitor,
        "utility-qr",
        "qr.html",
        "OpenSill — QR",
        340.,
        420.,
        true,
    ) {
        app.state::<QrPreview>().clear();
        return Err(e);
    }
    Ok(())
}
#[tauri::command]
pub fn qr_data(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, QrPreview>,
) -> Result<QrView, String> {
    require_utility_label(window.label(), "utility-qr")?;
    require_current_window(&app, &window)?;
    state.0.lock().map_err(|_| "QR state unavailable")?.view()
}
fn require_qr(
    app: &tauri::AppHandle,
    window: &tauri::WebviewWindow,
    token: &str,
) -> Result<(), String> {
    require_utility(app, window, "utility-qr")?;
    app.state::<QrPreview>()
        .0
        .lock()
        .map_err(|_| "QR state unavailable")?
        .checked(token)?;
    Ok(())
}
#[tauri::command]
pub async fn copy_qr(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    expected_token: String,
) -> Result<(), String> {
    require_qr(&app, &window, &expected_token)?;
    let lease = app.state::<QrPreview>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        require_qr(&app, &window, &expected_token)?;
        use clipboard_formats::{Bundle, Format, Part};
        let bundle = {
            let state = app.state::<QrPreview>();
            let store = state.0.lock().map_err(|_| "QR state unavailable")?;
            let r = store.checked(&expected_token)?;
            Bundle {
                parts: vec![
                    Part {
                        format: Format::Png,
                        bytes: r.png.clone(),
                    },
                    Part {
                        format: Format::Dib,
                        bytes: r.dib.clone(),
                    },
                ],
            }
        };
        clipboard_write::bundle_checked(bundle, || {
            require_qr(&app, &window, &expected_token).is_err()
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn save_qr(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    expected_token: String,
) -> Result<Option<String>, String> {
    require_qr(&app, &window, &expected_token)?;
    let lease = app.state::<QrPreview>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        require_qr(&app, &window, &expected_token)?;
        let Some(folder) = app.dialog().file().blocking_pick_folder() else {
            return Ok(None);
        };
        let folder = folder.into_path().map_err(|e| e.to_string())?;
        require_qr(&app, &window, &expected_token)?;
        let png = {
            let state = app.state::<QrPreview>();
            let store = state.0.lock().map_err(|_| "QR state unavailable")?;
            store.checked(&expected_token)?.png.clone()
        };
        files::write_new_checked(&folder, "OpenSill-QR", "png", &png, || {
            require_qr(&app, &window, &expected_token)
        })
        .map(Some)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[cfg(test)]
mod qr_export_tests {
    use super::*;
    #[test]
    fn export_bitmap_has_matching_png_and_native_dib_pixels() {
        use clipboard_formats::{Format, Part};
        let (png, dib) = qr_pixels("https://example.org/").unwrap();
        let a = clipboard_formats::decode_image(&Part {
            format: Format::Png,
            bytes: png.clone(),
        })
        .unwrap();
        let b = clipboard_formats::decode_image(&Part {
            format: Format::Dib,
            bytes: dib.clone(),
        })
        .unwrap();
        assert_eq!(a.to_rgb8(), b.to_rgb8());
        let mut state = QrStore::default();
        state.publish("first".into(), png.clone(), dib.clone());
        let first = state.view().unwrap();
        assert_eq!(state.checked(&first.token).unwrap().png, png);
        state.record = None;
        assert!(state.checked(&first.token).is_err());
        state.publish("second".into(), png, dib);
        assert!(state.checked(&first.token).is_err());
        assert_ne!(state.view().unwrap().token, first.token);
    }
}
