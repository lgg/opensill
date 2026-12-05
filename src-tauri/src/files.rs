use crate::image_operations::{OperationProgress, Operations, Phase};
use crate::local_path::checked_document;
use opensill_core::images;
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;
#[derive(Default)]
pub struct Files(Mutex<FileBatch>, crate::utility::Busy, Operations);
#[tauri::command]
pub fn image_operation_progress(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, Files>,
    operation_id: String,
) -> Result<Option<OperationProgress>, String> {
    crate::require_utility(&app, &window, "utility-files")?;
    Ok(state.2.progress(&operation_id))
}
#[tauri::command]
pub fn cancel_image_operation(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, Files>,
    operation_id: String,
) -> Result<bool, String> {
    crate::require_utility_label(window.label(), "utility-files")?;
    crate::require_current_window(&app, &window)?;
    Ok(state.2.cancel(&operation_id))
}
impl Files {
    pub fn clear(&self) {
        let previous = {
            let mut batch = self.0.lock().unwrap_or_else(|e| e.into_inner());
            let revision = batch.revision.wrapping_add(1);
            std::mem::replace(
                &mut *batch,
                FileBatch {
                    revision,
                    ..Default::default()
                },
            )
        };
        // A clipboard image may live in a temporary directory on a slow
        // volume. Do not remove it in the native window-destroy callback.
        if previous._temp.is_some() {
            tauri::async_runtime::spawn_blocking(move || drop(previous));
        }
    }
    fn reload(&self) -> Result<ImageSelection, String> {
        let mut batch = self.0.lock().map_err(|_| "Files unavailable")?;
        // A WebView reload restarts the JS operation counter. Rotate the
        // native revision even if the selected paths did not change.
        batch.revision = batch.revision.wrapping_add(1);
        batch.ocr_result = None;
        batch.output = None;
        Ok(batch.selection())
    }
    fn revision(&self) -> Result<u64, String> {
        Ok(self.0.lock().map_err(|_| "Files unavailable")?.revision)
    }
    fn has_batch(&self, revision: u64) -> Result<bool, String> {
        let batch = self.0.lock().map_err(|_| "Files unavailable")?;
        if batch.revision != revision {
            return Err("Image selection changed; choose again".into());
        }
        Ok(!batch.paths.is_empty() || batch.output.is_some() || batch.ocr_result.is_some())
    }
    fn replace(&self, value: FileBatch) -> Result<ImageSelection, String> {
        self.replace_at(value, None)
    }
    fn replace_at(
        &self,
        mut value: FileBatch,
        expected: Option<u64>,
    ) -> Result<ImageSelection, String> {
        let mut batch = self.0.lock().map_err(|_| "Files unavailable")?;
        if expected.is_some_and(|r| r != batch.revision) {
            return Err("Image window closed or selection changed; reopen and choose again".into());
        }
        value.revision = batch.revision.wrapping_add(1);
        let selection = value.selection();
        let old = std::mem::replace(&mut *batch, value);
        drop(batch);
        drop(old);
        Ok(selection)
    }
    fn append(&self, expected: &str, paths: Vec<PathBuf>) -> Result<PickOutcome, String> {
        let mut batch = self.0.lock().map_err(|_| "Files unavailable")?;
        if batch.revision.to_string() != expected {
            return Err("Image selection changed; reload before adding".into());
        }
        let mut combined = batch.paths.clone();
        for path in paths {
            // Preserve explicit page order and skip duplicate path spellings.
            // Different aliases are allowed: they may intentionally form separate pages.
            if !combined.contains(&path) {
                combined.push(path);
            }
        }
        if combined.len() > 20 {
            return Ok(PickOutcome::Rejected {
                message: "Choose up to 20 images in total".into(),
            });
        }
        if combined != batch.paths {
            batch.paths = combined;
            batch.revision = batch.revision.wrapping_add(1);
            batch.ocr_result = None;
            batch.output = None;
        }
        Ok(PickOutcome::Selected {
            selection: batch.selection(),
        })
    }
    fn edit(
        &self,
        expected: &str,
        index: usize,
        operation: &str,
    ) -> Result<ImageSelection, String> {
        let mut batch = self.0.lock().map_err(|_| "Files unavailable")?;
        if batch.revision.to_string() != expected {
            return Err("Image selection changed; reload before editing".into());
        }
        if index >= batch.paths.len() {
            return Err("Image index unavailable".into());
        }
        match operation {
            "up" if index > 0 => batch.paths.swap(index, index - 1),
            "down" if index + 1 < batch.paths.len() => batch.paths.swap(index, index + 1),
            "remove" => {
                batch.paths.remove(index);
            }
            _ => return Err("Invalid image edit".into()),
        }
        batch.revision = batch.revision.wrapping_add(1);
        batch.ocr_result = None;
        batch.output = None;
        let released = if batch.paths.is_empty() {
            batch._temp.take()
        } else {
            None
        };
        let selection = batch.selection();
        drop(batch);
        drop(released);
        Ok(selection)
    }
    fn begin_output(&self, expected: &str) -> Result<FileBatch, String> {
        // Keep the last committed output until the new operation publishes.
        // Every output mutation acquires the same exclusive utility lease.
        // A failed PDF encoder or destination validation cannot erase a
        // previously reviewed result that was already written to disk.
        self.checked(expected)
    }
    fn publish_output(
        &self,
        revision: u64,
        operation: &str,
        paths: &[String],
    ) -> Result<Option<String>, String> {
        let mut batch = self.0.lock().map_err(|_| "Files unavailable")?;
        // Completed files remain on disk even when the editor has closed.
        // Never attach their buttons to the replacement batch or page.
        if batch.revision != revision {
            return Ok(None);
        }
        if paths.is_empty() {
            batch.output = None;
            return Ok(None);
        }
        let token = operation.to_owned();
        batch.output = Some(OutputRecord {
            token: token.clone(),
            paths: paths.to_vec(),
        });
        Ok(Some(token))
    }
    fn output_path(&self, token: &str, index: usize) -> Result<String, String> {
        let batch = self.0.lock().map_err(|_| "Files unavailable")?;
        batch
            .output
            .as_ref()
            .filter(|output| output.token == token)
            .and_then(|output| output.paths.get(index))
            .cloned()
            .ok_or("Output changed; select a current result".into())
    }
    fn output_paths(&self, token: &str) -> Result<Vec<String>, String> {
        let batch = self.0.lock().map_err(|_| "Files unavailable")?;
        batch
            .output
            .as_ref()
            .filter(|output| output.token == token && !output.paths.is_empty())
            .map(|output| output.paths.clone())
            .ok_or("Output changed; select a current result".into())
    }
    fn begin_ocr(&self, expected: &str) -> Result<(FileBatch, String), String> {
        let mut batch = self.0.lock().map_err(|_| "Files unavailable")?;
        if batch.revision.to_string() != expected || batch.paths.is_empty() {
            return Err("Image selection changed. Reload images before OCR.".into());
        }
        batch.ocr_epoch = batch.ocr_epoch.wrapping_add(1);
        batch.ocr_result = None;
        let token = batch.ocr_token();
        Ok((batch.clone(), token))
    }
    fn publish_ocr(&self, token: &str, text: &str) -> Result<(), String> {
        let mut batch = self.0.lock().map_err(|_| "Files unavailable")?;
        if batch.ocr_token() != token || batch.paths.is_empty() {
            return Err("Image selection changed or window closed; OCR cancelled".into());
        }
        batch.ocr_result = (!text.trim().is_empty()).then(|| Arc::<str>::from(text));
        Ok(())
    }
    fn checked_ocr(&self, token: &str) -> Result<Option<Arc<str>>, String> {
        let batch = self.0.lock().map_err(|_| "Files unavailable")?;
        Ok(if batch.ocr_token() == token {
            batch.ocr_result.clone()
        } else {
            None
        })
    }
    fn checked(&self, expected: &str) -> Result<FileBatch, String> {
        let batch = self.0.lock().map_err(|_| "Files unavailable")?;
        if batch.revision.to_string() != expected {
            return Err("Image selection changed. Reload images before processing.".into());
        }
        if batch.paths.is_empty() {
            return Err("Choose images first".into());
        }
        Ok(batch.clone())
    }
}
#[derive(Clone, Default)]
struct FileBatch {
    paths: Vec<PathBuf>,
    _temp: Option<Arc<tempfile::TempDir>>,
    revision: u64,
    ocr_epoch: u64,
    ocr_result: Option<Arc<str>>,
    output: Option<OutputRecord>,
}
#[derive(Clone)]
struct OutputRecord {
    token: String,
    paths: Vec<String>,
}
impl FileBatch {
    fn local(paths: Vec<PathBuf>) -> Self {
        Self {
            paths,
            ..Default::default()
        }
    }
    fn ocr_token(&self) -> String {
        format!("{:016x}:{:016x}", self.revision, self.ocr_epoch)
    }
    fn selection(&self) -> ImageSelection {
        ImageSelection {
            files: info(&self.paths),
            token: self.revision.to_string(),
        }
    }
}
#[derive(Serialize)]
pub struct ImageSelection {
    files: Vec<FileInfo>,
    token: String,
}
/// A rejected user choice is distinct from an unknown IPC failure. The
/// former never changes the reviewed selection or its existing results.
#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum PickOutcome {
    Cancelled,
    Rejected { message: String },
    Selected { selection: ImageSelection },
}
#[cfg(test)]
impl PickOutcome {
    fn selection(self) -> ImageSelection {
        match self {
            Self::Selected { selection } => selection,
            _ => panic!("Expected selection"),
        }
    }
}
#[derive(Serialize)]
pub struct FileInfo {
    pub name: String,
    pub path: String,
}
fn info(paths: &[PathBuf]) -> Vec<FileInfo> {
    paths
        .iter()
        .map(|p| FileInfo {
            name: p.file_name().unwrap_or_default().to_string_lossy().into(),
            path: p.to_string_lossy().into(),
        })
        .collect()
}
fn local(path: &Path) -> bool {
    crate::local_path::existing(path)
}
#[tauri::command]
pub async fn choose_images(
    app: AppHandle,
    window: tauri::WebviewWindow,
) -> Result<PickOutcome, String> {
    crate::require_utility(&app, &window, "utility-files")?;
    let lease = app.state::<Files>().1.acquire()?;
    let revision = app.state::<Files>().revision()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        crate::require_utility(&app, &window, "utility-files")?;
        let picked = app
            .dialog()
            .file()
            .add_filter(
                "Images",
                &["png", "jpg", "jpeg", "webp", "bmp", "gif", "tif", "tiff"],
            )
            .blocking_pick_files();
        crate::require_utility(&app, &window, "utility-files")?;
        if app.state::<Files>().revision()? != revision {
            return Err("Image selection changed; reload before choosing".into());
        }
        let Some(paths) = picked else {
            return Ok(PickOutcome::Cancelled);
        };
        let paths: Vec<PathBuf> = paths
            .into_iter()
            .map(|p| p.into_path().map_err(|e| e.to_string()))
            .collect::<Result<_, _>>()?;
        if paths.is_empty() || paths.len() > 20 || paths.iter().any(|p| !is_image(p)) {
            return Ok(PickOutcome::Rejected {
                message: "Choose up to 20 local image files".into(),
            });
        }
        crate::require_utility(&app, &window, "utility-files")?;
        Ok(PickOutcome::Selected {
            selection: app
                .state::<Files>()
                .replace_at(FileBatch::local(paths), Some(revision))?,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn append_images(
    app: AppHandle,
    window: tauri::WebviewWindow,
    expected_token: String,
) -> Result<PickOutcome, String> {
    crate::require_utility(&app, &window, "utility-files")?;
    let lease = app.state::<Files>().1.acquire()?;
    // Check revision even if the existing batch is empty.
    if app.state::<Files>().revision()?.to_string() != expected_token {
        return Err("Image selection changed; reload before adding".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        crate::require_utility(&app, &window, "utility-files")?;
        let picked = app
            .dialog()
            .file()
            .add_filter(
                "Images",
                &["png", "jpg", "jpeg", "webp", "bmp", "gif", "tif", "tiff"],
            )
            .blocking_pick_files();
        crate::require_utility(&app, &window, "utility-files")?;
        if app.state::<Files>().revision()?.to_string() != expected_token {
            return Err("Image selection changed; reload before adding".into());
        }
        let Some(paths) = picked else {
            return Ok(PickOutcome::Cancelled);
        };
        let paths: Vec<PathBuf> = paths
            .into_iter()
            .map(|p| p.into_path().map_err(|e| e.to_string()))
            .collect::<Result<_, _>>()?;
        if paths.is_empty() || paths.len() > 20 || paths.iter().any(|p| !is_image(p)) {
            return Ok(PickOutcome::Rejected {
                message: "Choose up to 20 local image files".into(),
            });
        }
        crate::require_utility(&app, &window, "utility-files")?;
        app.state::<Files>().append(&expected_token, paths)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub fn image_files(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, Files>,
) -> Result<ImageSelection, String> {
    crate::require_utility_label(window.label(), "utility-files")?;
    crate::require_current_window(&app, &window)?;
    state.reload()
}
#[tauri::command]
pub async fn edit_image_batch(
    app: AppHandle,
    window: tauri::WebviewWindow,
    expected_token: String,
    index: usize,
    operation: String,
) -> Result<ImageSelection, String> {
    crate::require_utility(&app, &window, "utility-files")?;
    let lease = app.state::<Files>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        crate::require_utility(&app, &window, "utility-files")?;
        app.state::<Files>()
            .edit(&expected_token, index, &operation)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[derive(Serialize)]
pub struct FileFailure {
    file: String,
    error: String,
}
#[derive(Serialize)]
struct SavedSize {
    input_bytes: u64,
    output_bytes: u64,
    width: Option<u32>,
    height: Option<u32>,
}
#[derive(Default, Serialize)]
pub struct ImageOutput {
    saved: Vec<String>,
    sizes: Vec<SavedSize>,
    failed: Vec<FileFailure>,
    cancelled: bool,
    token: Option<String>,
    preserved: bool,
    operation_id: Option<String>,
}
impl ImageOutput {
    fn push_saved(&mut self, path: String, size: SavedSize) {
        self.saved.push(path);
        self.sizes.push(size);
    }
    fn before_processing_cancelled(state: &Files, revision: u64) -> Self {
        Self {
            cancelled: true,
            preserved: state.revision().ok() == Some(revision),
            ..Default::default()
        }
    }
}
fn load_local_image(path: &Path) -> Result<(image::DynamicImage, u64), String> {
    // Open the canonical local target, not a mutable junction alias.
    let actual = crate::local_path::canonical_local(path)?;
    if !actual.is_file() {
        return Err("Image no longer available locally".into());
    }
    images::load_with_size(&actual)
}
#[derive(Serialize)]
pub struct ImagePreview {
    width: u32,
    height: u32,
    input_bytes: u64,
    thumbnail: String,
}
fn preview_image(path: &Path) -> Result<ImagePreview, String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let (image, input_bytes) = load_local_image(path)?;
    let (width, height) = (image.width(), image.height());
    let preview = if width <= 360 && height <= 220 {
        image
    } else {
        image.thumbnail(360, 220)
    };
    // Down-convert to RGBA8 before encoding so 16-bit input cannot inflate
    // a small UI thumbnail. Return only a bounded local PNG data URI.
    let bytes = images::encode(
        &image::DynamicImage::ImageRgba8(preview.to_rgba8()),
        "png",
        100,
    )?;
    if bytes.len() > 512 * 1024 {
        return Err("Image preview exceeds size limit".into());
    }
    Ok(ImagePreview {
        width,
        height,
        input_bytes,
        thumbnail: format!("data:image/png;base64,{}", STANDARD.encode(bytes)),
    })
}
#[tauri::command]
pub async fn preview_image_file(
    app: AppHandle,
    window: tauri::WebviewWindow,
    expected_token: String,
    index: usize,
) -> Result<ImagePreview, String> {
    crate::require_utility(&app, &window, "utility-files")?;
    let lease = app.state::<Files>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        crate::require_utility(&app, &window, "utility-files")?;
        let state = app.state::<Files>();
        let batch = state.checked(&expected_token)?;
        let path = batch.paths.get(index).ok_or("Image index unavailable")?;
        let preview = preview_image(path)?;
        crate::require_utility(&app, &window, "utility-files")?;
        ensure_batch_revision(state.revision()?, batch.revision)?;
        Ok(preview)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn process_images(
    app: AppHandle,
    window: tauri::WebviewWindow,
    format: String,
    resize_enabled: bool,
    width: u32,
    height: u32,
    quality: u8,
    expected_token: String,
    operation_id: String,
) -> Result<ImageOutput, String> {
    crate::require_utility(&app, &window, "utility-files")?;
    if !matches!(format.as_str(), "jpg" | "png" | "webp" | "bmp" | "pdf") {
        return Err("Unsupported format".into());
    }
    let bounds = if resize_enabled {
        images::validate_resize(width, height)?;
        Some((width, height))
    } else {
        None
    };
    if !(1..=100).contains(&quality) {
        return Err("Quality must be 1–100".into());
    }
    let lease = app.state::<Files>().1.acquire()?;
    let batch = app.state::<Files>().checked(&expected_token)?;
    let operation = app
        .state::<Files>()
        .2
        .begin(&expected_token, &operation_id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        crate::require_utility(&app, &window, "utility-files")?;
        let state = app.state::<Files>();
        let cancelled_before_start = || {
            let mut output = ImageOutput::before_processing_cancelled(&state, batch.revision);
            output.operation_id = Some(operation_id.clone());
            output
        };
        operation.progress(Phase::ChooseFolder, 0, batch.paths.len());
        if operation.cancelled() {
            return Ok(cancelled_before_start());
        }
        let Some(folder) = app.dialog().file().blocking_pick_folder() else {
            return Ok(cancelled_before_start());
        };
        if operation.cancelled() {
            return Ok(cancelled_before_start());
        }
        crate::require_utility(&app, &window, "utility-files")?;
        let folder = folder.into_path().map_err(|e| e.to_string())?;
        let reviewed_folder = crate::local_path::checked_directory(&folder)?;
        // The folder picker can outlive the image utility. Do not start writing
        // a batch that was cleared while the dialog was open.
        // The prior committed result remains available after a failed job.
        // The exclusive lease prevents its actions during processing.
        if operation.cancelled() {
            return Ok(cancelled_before_start());
        }
        let batch = state.begin_output(&expected_token)?;
        let paths = &batch.paths;
        let cancelled = || {
            operation.cancelled()
                || crate::ensure_running(&app).is_err()
                || state.revision().ok() != Some(batch.revision)
        };
        let current = || {
            if cancelled() {
                return Err("Image processing cancelled".into());
            }
            if crate::local_path::checked_directory(&folder)? != reviewed_folder {
                return Err("Output directory changed; choose it again".into());
            }
            Ok(())
        };
        let mut output = ImageOutput::default();
        if format == "pdf" {
            let mut input_bytes = 0u64;
            operation.progress(Phase::PreparePdf, 0, paths.len());
            let pages = paths.iter().enumerate().map(|(index, p)| {
                current()?;
                operation.progress(Phase::PreparePdf, index, paths.len());
                let (img, len) =
                    load_local_image(p).map_err(|e| format!("{}: {e}", p.display()))?;
                input_bytes = input_bytes.checked_add(len).ok_or("Input size overflow")?;
                images::prepare(img, bounds).map_err(|e| format!("{}: {e}", p.display()))
            });
            let result = images::pdf_iter(paths.len(), pages, quality).and_then(|bytes| {
                operation.progress(Phase::SavePdf, paths.len(), paths.len());
                let output_bytes = bytes.len() as u64;
                let path = write_new_checked(&folder, "OpenSill", "pdf", &bytes, &current)?;
                Ok((
                    path,
                    SavedSize {
                        input_bytes,
                        output_bytes,
                        width: None,
                        height: None,
                    },
                ))
            });
            match result {
                Ok((path, size)) => output.push_saved(path, size),
                Err(_) if cancelled() => output.cancelled = true,
                Err(error) => return Err(error),
            }
        } else {
            operation.progress(Phase::Convert, 0, paths.len());
            for (index, p) in paths.iter().enumerate() {
                if cancelled() {
                    output.cancelled = true;
                    break;
                }
                let result = (|| -> Result<(String, SavedSize), String> {
                    current()?;
                    let (img, input_bytes) = load_local_image(p)?;
                    let img = images::prepare(img, bounds)?;
                    let bytes = images::encode(&img, &format, quality)?;
                    let size = SavedSize {
                        input_bytes,
                        output_bytes: bytes.len() as u64,
                        width: Some(img.width()),
                        height: Some(img.height()),
                    };
                    let stem = p.file_stem().unwrap_or_default().to_string_lossy();
                    let path = write_new_checked(
                        &folder,
                        &format!("{stem}-opensill"),
                        &format,
                        &bytes,
                        &current,
                    )?;
                    Ok((path, size))
                })();
                match result {
                    Ok((path, size)) => output.push_saved(path, size),
                    Err(_) if cancelled() => {
                        output.cancelled = true;
                        break;
                    }
                    Err(error) => output.failed.push(FileFailure {
                        file: p.to_string_lossy().into(),
                        error,
                    }),
                }
                operation.progress(Phase::Convert, index + 1, paths.len());
            }
        }
        output.cancelled |= cancelled();
        if crate::ensure_running(&app).is_ok() {
            if output.cancelled && output.saved.is_empty() && output.failed.is_empty() {
                output.preserved = state.revision().ok() == Some(batch.revision);
            } else {
                output.token =
                    state.publish_output(batch.revision, &operation_id, &output.saved)?;
            }
        }
        output.operation_id = Some(operation_id.clone());
        Ok(output)
    })
    .await
    .map_err(|e| e.to_string())?
}
/// Reconcile a lost/failed processing acknowledgement without writing the
/// clipboard or accepting paths supplied by the UI. A still-running worker
/// owns the utility lease and cannot be bypassed by this query.
#[tauri::command]
pub fn image_output_available(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, Files>,
    expected_token: String,
) -> Result<bool, String> {
    crate::require_utility(&app, &window, "utility-files")?;
    let _lease = state.1.acquire()?;
    Ok(state.output_paths(&expected_token).is_ok())
}
#[tauri::command]
pub async fn reveal_output(
    app: AppHandle,
    window: tauri::WebviewWindow,
    expected_token: String,
    index: usize,
) -> Result<(), String> {
    crate::require_utility(&app, &window, "utility-files")?;
    let lease = app.state::<Files>().1.acquire()?;
    let monitor = crate::utility::anchor(&app, Some(&window));
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        crate::require_utility(&app, &window, "utility-files")?;
        let state = app.state::<Files>();
        let text = state.output_path(&expected_token, index)?;
        let path = crate::existing_local_path(&text)?;
        if !path.is_file() {
            return Err("Saved output no longer exists as a local file".into());
        }
        crate::local_directory_for(&path)?;
        crate::require_utility(&app, &window, "utility-files")?;
        if state.output_path(&expected_token, index)? != text {
            return Err("Output changed; select it again".into());
        }
        crate::shell_open::reveal(path, crate::launch::position(&app, monitor), move || {
            crate::require_utility(&app, &window, "utility-files")?;
            if app.state::<Files>().output_path(&expected_token, index)? != text {
                return Err("Output changed; select it again".into());
            }
            Ok(())
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn output_file_action(
    app: AppHandle,
    window: tauri::WebviewWindow,
    expected_token: String,
    index: usize,
    action: String,
) -> Result<String, String> {
    crate::require_utility(&app, &window, "utility-files")?;
    if !matches!(action.as_str(), "copy_path" | "open_document") {
        return Err("Unknown output action".into());
    }
    let lease = app.state::<Files>().1.acquire()?;
    let monitor = crate::utility::anchor(&app, Some(&window));
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        crate::require_utility(&app, &window, "utility-files")?;
        let text = app.state::<Files>().output_path(&expected_token, index)?;
        let current = || -> Result<(), String> {
            crate::require_utility(&app, &window, "utility-files")?;
            if app.state::<Files>().output_path(&expected_token, index)? != text {
                return Err("Output changed; select it again".into());
            }
            Ok(())
        };
        current()?;
        if action == "copy_path" {
            // The path comes from the committed output record, not from JS.
            crate::clipboard_write::text_checked(text.clone(), || current().is_err())?;
            return Ok("Output path copied".into());
        }
        let path = crate::existing_local_path(&text)?;
        let reviewed = checked_document(&path)?;
        if !crate::confirm_native(
            &app,
            "OpenSill — open output",
            &format!(
                "Open this saved file in its default application?\n{}\nResolved target: {}",
                path.display(),
                reviewed.display()
            ),
        )? {
            return Ok("Cancelled".into());
        }
        current()?;
        let position = crate::launch::position(&app, monitor);
        crate::shell_open::document(path, reviewed, position, move || {
            crate::require_utility(&app, &window, "utility-files")?;
            if app.state::<Files>().output_path(&expected_token, index)? != text {
                return Err("Output changed; select it again".into());
            }
            Ok(())
        })?;
        Ok("Opened".into())
    })
    .await
    .map_err(|e| e.to_string())?
}
/// Copy the complete committed output list, in native processing order.
/// The webview supplies only the reviewed result identity, never paths.
#[tauri::command]
pub async fn copy_output_paths(
    app: AppHandle,
    window: tauri::WebviewWindow,
    expected_token: String,
) -> Result<String, String> {
    crate::require_utility(&app, &window, "utility-files")?;
    let lease = app.state::<Files>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        crate::require_utility(&app, &window, "utility-files")?;
        let state = app.state::<Files>();
        let paths = state.output_paths(&expected_token)?;
        let current = || {
            crate::require_utility(&app, &window, "utility-files").is_ok()
                && state
                    .output_paths(&expected_token)
                    .is_ok_and(|actual| actual == paths)
        };
        crate::clipboard_write::text_checked(paths.join("\r\n"), || !current())?;
        Ok(format!("{} output path(s) copied", paths.len()))
    })
    .await
    .map_err(|e| e.to_string())?
}
#[cfg(test)]
mod image_size_tests {
    use super::*;
    #[test]
    fn output_path_list_is_ordered_and_bound_to_the_committed_result() {
        let state = Files::default();
        let selection = state
            .replace(FileBatch::local(vec!["input.png".into()]))
            .unwrap();
        let batch = state.begin_output(&selection.token).unwrap();
        assert!(state.output_paths("old").is_err());
        let paths = vec!["second.png".to_owned(), "first.png".to_owned()];
        state.publish_output(batch.revision, "1:1", &paths).unwrap();
        assert_eq!(state.output_paths("1:1").unwrap(), paths);
        state
            .publish_output(batch.revision, "1:2", &["new.pdf".into()])
            .unwrap();
        assert!(state.output_paths("1:1").is_err());
        assert_eq!(
            state.output_paths("1:2").unwrap(),
            vec!["new.pdf".to_owned()]
        );
        state.clear();
        assert!(state.output_paths("1:2").is_err());
    }
    #[test]
    fn cancelling_before_processing_preserves_only_the_current_output_record() {
        let state = Files::default();
        let selection = state
            .replace(FileBatch::local(vec!["input.png".into()]))
            .unwrap();
        let batch = state.begin_output(&selection.token).unwrap();
        state
            .publish_output(batch.revision, "1:1", &["saved.png".into()])
            .unwrap();
        let cancelled = ImageOutput::before_processing_cancelled(&state, batch.revision);
        assert!(cancelled.cancelled && cancelled.preserved);
        assert_eq!(state.output_path("1:1", 0).unwrap(), "saved.png");
        state.clear();
        assert!(!ImageOutput::before_processing_cancelled(&state, batch.revision).preserved);
        assert!(state.output_path("1:1", 0).is_err());
    }
    #[test]
    fn preview_reads_original_dimensions_and_encodes_only_bounded_local_thumbnail() {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("input.png");
        let bytes = images::encode(&image::DynamicImage::new_rgba8(720, 440), "png", 100).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        let preview = preview_image(&path).unwrap();
        assert_eq!(
            (preview.width, preview.height, preview.input_bytes),
            (720, 440, bytes.len() as u64)
        );
        let encoded = STANDARD
            .decode(
                preview
                    .thumbnail
                    .strip_prefix("data:image/png;base64,")
                    .unwrap(),
            )
            .unwrap();
        let img = image::load_from_memory(&encoded).unwrap();
        assert_eq!((img.width(), img.height()), (360, 220));
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        std::fs::write(&path, b"invalid image").unwrap();
        assert!(preview_image(&path).is_err());
    }
    #[test]
    fn records_encoded_input_size_and_committed_output_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let image = image::DynamicImage::new_rgba8(16, 8);
        let encoded = images::encode(&image, "png", 100).unwrap();
        let path = dir.path().join("input.png");
        std::fs::write(&path, &encoded).unwrap();
        let (loaded, bytes) = load_local_image(&path).unwrap();
        assert_eq!(
            (loaded.width(), loaded.height(), bytes),
            (16, 8, encoded.len() as u64)
        );
        let resized = images::resize(loaded, 8, 8).unwrap();
        let result = images::encode(&resized, "jpg", 80).unwrap();
        let mut output = ImageOutput::default();
        let saved = write_new(dir.path(), "result", "jpg", &result).unwrap();
        output.push_saved(
            saved.clone(),
            SavedSize {
                input_bytes: bytes,
                output_bytes: result.len() as u64,
                width: Some(8),
                height: Some(4),
            },
        );
        assert_eq!(output.saved, [saved.clone()]);
        assert_eq!(
            output.sizes[0].output_bytes,
            std::fs::metadata(saved).unwrap().len()
        );
        assert_eq!(output.sizes[0].input_bytes, bytes);
        let json = serde_json::to_value(&output).unwrap();
        assert_eq!(json["sizes"][0]["width"].as_u64(), Some(8));
        assert_eq!(json["sizes"][0]["height"].as_u64(), Some(4));
    }
}
fn ensure_batch_revision(actual: u64, expected: u64) -> Result<(), String> {
    if actual != expected {
        return Err("Image selection changed or window closed; conversion cancelled".into());
    }
    Ok(())
}
fn write_new(folder: &Path, stem: &str, ext: &str, bytes: &[u8]) -> Result<String, String> {
    write_new_checked(folder, stem, ext, bytes, || Ok(()))
}
pub(crate) fn write_new_checked(
    folder: &Path,
    stem: &str,
    ext: &str,
    bytes: &[u8],
    current: impl Fn() -> Result<(), String>,
) -> Result<String, String> {
    current()?;
    let reviewed = crate::local_path::checked_directory(folder)?;
    let resolved = crate::local_path::resolved_directory(folder)?;
    // Create and clean up temporary files at the resolved path, not through
    // a mutable alias. Revalidate the original selection before publication.
    if crate::local_path::checked_directory(&resolved)? != reviewed {
        return Err("Output directory changed; choose it again".into());
    }
    let stem: String = stem.chars().take(100).collect();
    if stem.is_empty()
        || stem.contains(['\\', '/'])
        || !matches!(ext, "jpg" | "png" | "webp" | "bmp" | "pdf" | "txt")
    {
        return Err("Invalid output filename".into());
    }
    if !crate::local_path::new_file(&resolved.join(format!("{stem}.{ext}"))) {
        return Err("Invalid local output destination".into());
    }
    let mut tmp = tempfile::NamedTempFile::new_in(&resolved).map_err(|e| e.to_string())?;
    tmp.write_all(bytes)
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    for i in 0..1000 {
        let filename = if i == 0 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem}-{i}.{ext}")
        };
        let path = resolved.join(filename);
        if !crate::local_path::new_file(&path) {
            return Err("Output destination no longer available locally".into());
        }
        // Encoding and flushing the temporary file can outlive the window.
        // Recheck immediately before publication; on cancellation the temp
        // file is dropped and already committed outputs remain untouched.
        current()?;
        if crate::local_path::checked_directory(folder)? != reviewed
            || crate::local_path::checked_directory(&resolved)? != reviewed
        {
            return Err("Output directory changed; choose it again".into());
        }
        // Directory validation may block on removable media. Recheck
        // authorization after it, not just before starting the probes.
        current()?;
        match tmp.persist_noclobber(&path) {
            Ok(_) => return Ok(path.to_string_lossy().into()),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
                tmp = e.file;
            }
            Err(e) => return Err(e.error.to_string()),
        }
    }
    Err("No free output filename".into())
}
#[tauri::command]
pub async fn show_files(app: AppHandle, window: tauri::WebviewWindow) -> Result<(), String> {
    crate::panel_context::require_desktop_or_widget(&app, &window, |p| p.show_files)?;
    let _lease = app.state::<Files>().1.acquire()?;
    show_files_at(&app, crate::utility::anchor(&app, Some(&window)), false)
}
/// Replacing an existing nonempty editor requires consent, rather than
/// silently losing the selected batch and its reviewed results. The caller
/// holds the image lease and must still revalidate its source after consent.
fn approve_image_replacement(app: &AppHandle, revision: u64) -> Result<bool, String> {
    if app.get_webview_window("utility-files").is_none()
        || !app.state::<Files>().has_batch(revision)?
    {
        return Ok(true);
    }
    crate::confirm_native(app,"OpenSill — replace image batch","Replace the current image selection? Unsaved editor changes and previews will be discarded. Already saved files will remain on disk.")
}
fn show_files_at(
    app: &AppHandle,
    monitor: Option<tauri::window::Monitor>,
    reload: bool,
) -> Result<(), String> {
    crate::utility::show(
        app,
        monitor,
        "utility-files",
        "files.html",
        "OpenSill — Images",
        560.,
        600.,
        reload,
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replacement_consent_is_bound_to_the_current_nonempty_batch() {
        let state = Files::default();
        let empty = state.revision().unwrap();
        assert!(!state.has_batch(empty).unwrap());
        state
            .replace(FileBatch::local(vec!["input.png".into()]))
            .unwrap();
        assert!(state.has_batch(empty).is_err());
        let current = state.revision().unwrap();
        assert!(state.has_batch(current).unwrap());
        state.clear();
        assert!(state.has_batch(current).is_err());
        assert!(!state.has_batch(state.revision().unwrap()).unwrap());
    }
    #[test]
    fn rejects_ambiguous_output_name() {
        let dir = tempfile::tempdir().unwrap();
        assert!(write_new(dir.path(), "../escaped", "png", b"data").is_err());
        assert!(write_new(dir.path(), "NUL", "png", b"data").is_err());
        assert!(write_new(dir.path(), "test", "exe", b"data").is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
    #[test]
    fn closing_batch_before_publication_discards_temporary_output() {
        let dir = tempfile::tempdir().unwrap();
        let state = Files::default();
        let revision = state.revision().unwrap();
        let calls = std::cell::Cell::new(0);
        let error = write_new_checked(dir.path(), "test", "png", b"data", || {
            calls.set(calls.get() + 1);
            if calls.get() == 2 {
                state.clear();
            }
            ensure_batch_revision(state.revision()?, revision)
        })
        .unwrap_err();
        assert!(error.contains("cancelled"));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
    #[test]
    fn cancellation_after_final_directory_validation_discards_temporary_output() {
        let dir = tempfile::tempdir().unwrap();
        let calls = std::cell::Cell::new(0);
        let result = write_new_checked(dir.path(), "test", "png", b"data", || {
            calls.set(calls.get() + 1);
            if calls.get() == 3 {
                Err("Review revoked".into())
            } else {
                Ok(())
            }
        });
        assert_eq!(result, Err("Review revoked".into()));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn no_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let a = write_new(dir.path(), "test", "png", b"one").unwrap();
        let b = write_new(dir.path(), "test", "png", b"two").unwrap();
        assert_ne!(a, b);
        assert_eq!(std::fs::read(a).unwrap(), b"one");
    }
}

#[derive(Default, Serialize)]
pub struct OcrOutput {
    text: String,
    recognized: usize,
    empty: usize,
    failed: Vec<FileFailure>,
    token: Option<String>,
    cancelled: bool,
    operation_id: Option<String>,
}
const OCR_LIMIT: usize = 256 * 1024;
fn ocr_timeout(elapsed: std::time::Duration) -> Result<std::time::Duration, String> {
    use std::time::Duration;
    let remaining = Duration::from_secs(90).saturating_sub(elapsed);
    if remaining.is_zero() {
        return Err("OCR batch time budget exceeded; process remaining images separately".into());
    }
    Ok(remaining.min(Duration::from_secs(30)))
}
#[cfg(test)]
fn ocr_batch(
    paths: &[PathBuf],
    recognize: impl FnMut(&Path) -> Result<String, String>,
) -> OcrOutput {
    ocr_batch_until(paths, recognize, || false)
}
fn ocr_batch_until(
    paths: &[PathBuf],
    mut recognize: impl FnMut(&Path) -> Result<String, String>,
    cancelled: impl Fn() -> bool,
) -> OcrOutput {
    let mut output = OcrOutput::default();
    for path in paths {
        if cancelled() {
            output.cancelled = true;
            break;
        }
        let result = recognize(path).and_then(|recognized| {
            if recognized.contains('\0') {
                return Err("OCR returned text with an embedded NUL".into());
            }
            if recognized.trim().is_empty() {
                return Ok(None);
            }
            let section = if paths.len() == 1 {
                recognized
            } else {
                format!(
                    "{}\n{}\n\n",
                    path.file_name().unwrap_or_default().to_string_lossy(),
                    recognized
                )
            };
            if section.len() > OCR_LIMIT.saturating_sub(output.text.len()) {
                return Err("Combined OCR output exceeds limit".into());
            }
            Ok(Some(section))
        });
        if cancelled() {
            output.cancelled = true;
            break;
        }
        match result {
            Ok(Some(section)) => {
                output.text.push_str(&section);
                output.recognized += 1;
            }
            Ok(None) => output.empty += 1,
            Err(error) => output.failed.push(FileFailure {
                file: path.to_string_lossy().into(),
                error,
            }),
        }
    }
    output
}
#[tauri::command]
pub async fn ocr_languages(
    app: AppHandle,
    window: tauri::WebviewWindow,
) -> Result<Vec<crate::winrt::OcrLanguage>, String> {
    crate::require_utility_label(window.label(), "utility-files")?;
    crate::require_current_window(&app, &window)?;
    let lease = app.state::<Files>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        crate::require_current_window(&app, &window)?;
        let languages = crate::winrt_worker::Worker::default().ocr_languages()?;
        crate::require_current_window(&app, &window)?;
        Ok(languages)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn recognize_images(
    app: AppHandle,
    window: tauri::WebviewWindow,
    expected_token: String,
    language: Option<String>,
    operation_id: String,
) -> Result<OcrOutput, String> {
    crate::require_utility(&app, &window, "utility-files")?;
    if language
        .as_deref()
        .is_some_and(|tag| !crate::winrt::valid_ocr_language(tag))
    {
        return Err("Invalid OCR language".into());
    }
    let lease = app.state::<Files>().1.acquire()?;
    app.state::<Files>().checked(&expected_token)?;
    let operation = app
        .state::<Files>()
        .2
        .begin(&expected_token, &operation_id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        crate::require_utility(&app, &window, "utility-files")?;
        let (batch, token) = app.state::<Files>().begin_ocr(&expected_token)?;
        let paths = &batch.paths;
        let mut worker = crate::winrt_worker::Worker::default();
        let start = std::time::Instant::now();
        let stale = || {
            crate::ensure_running(&app).is_err()
                || app.state::<Files>().revision().ok() != Some(batch.revision)
        };
        let cancelled = || operation.cancelled() || stale();
        operation.progress(Phase::Ocr, 0, paths.len());
        let mut completed = 0usize;
        let mut result = ocr_batch_until(
            paths,
            |path| {
                operation.progress(Phase::Ocr, completed, paths.len());
                completed += 1;
                if cancelled() {
                    return Err("Image window closed; OCR cancelled".into());
                }
                ocr_timeout(start.elapsed())?;
                let actual = crate::local_path::resolved_file(path)?;
                let len = std::fs::metadata(&actual).map_err(|e| e.to_string())?.len();
                if len == 0 || len > 100 * 1024 * 1024 {
                    return Err("Image is empty or exceeds 100 MB".into());
                }
                let timeout = ocr_timeout(start.elapsed())?;
                let text = worker.ocr(&actual, language.as_deref(), timeout, &cancelled)?;
                ocr_timeout(start.elapsed())?;
                Ok(text)
            },
            &cancelled,
        );
        if stale() {
            return Err("Image window closed; OCR cancelled".into());
        }
        result.cancelled |= operation.cancelled();
        app.state::<Files>().publish_ocr(&token, &result.text)?;
        result.token = Some(token);
        result.operation_id = Some(operation_id);
        Ok(result)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn copy_ocr_text(
    app: AppHandle,
    window: tauri::WebviewWindow,
    expected_token: String,
) -> Result<bool, String> {
    crate::require_utility(&app, &window, "utility-files")?;
    let lease = app.state::<Files>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        crate::require_utility(&app, &window, "utility-files")?;
        let state = app.state::<Files>();
        let Some(text) = state.checked_ocr(&expected_token)? else {
            return Ok(false);
        };
        if state.checked_ocr(&expected_token)?.as_deref() != Some(text.as_ref()) {
            return Ok(false);
        }
        crate::clipboard_write::text_checked(text.to_string(), || {
            crate::require_utility(&app, &window, "utility-files").is_err()
                || !state
                    .checked_ocr(&expected_token)
                    .is_ok_and(|value| value.is_some())
        })?;
        Ok(true)
    })
    .await
    .map_err(|e| e.to_string())?
}
/// Save exactly the reviewed OCR result as UTF-8 text, without overwriting
/// a prior file or using the webview's normalized textarea value.
#[tauri::command]
pub async fn save_ocr_text(
    app: AppHandle,
    window: tauri::WebviewWindow,
    expected_token: String,
) -> Result<Option<String>, String> {
    crate::require_utility(&app, &window, "utility-files")?;
    let lease = app.state::<Files>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        crate::require_utility(&app, &window, "utility-files")?;
        let state = app.state::<Files>();
        let text = state
            .checked_ocr(&expected_token)?
            .ok_or("OCR result changed; recognize images again")?;
        let current = || {
            crate::require_utility(&app, &window, "utility-files")?;
            if state.checked_ocr(&expected_token)?.as_deref() != Some(text.as_ref()) {
                return Err("OCR result changed; recognize images again".into());
            }
            Ok(())
        };
        current()?;
        let Some(folder) = app.dialog().file().blocking_pick_folder() else {
            return Ok(None);
        };
        let folder = folder.into_path().map_err(|e| e.to_string())?;
        write_new_checked(&folder, "OpenSill-OCR", "txt", text.as_bytes(), current).map(Some)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[cfg(test)]
mod ocr_tests {
    use super::*;
    #[test]
    fn ocr_text_export_preserves_exact_utf8_and_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let state = Files::default();
        let selection = state
            .replace(FileBatch::local(vec!["input.png".into()]))
            .unwrap();
        let (_, token) = state.begin_ocr(&selection.token).unwrap();
        let recognized = "Привет\r\n日本語\n";
        state.publish_ocr(&token, recognized).unwrap();
        let text = state.checked_ocr(&token).unwrap().unwrap();
        let first = write_new(dir.path(), "OpenSill-OCR", "txt", text.as_bytes()).unwrap();
        let second = write_new(dir.path(), "OpenSill-OCR", "txt", b"other").unwrap();
        assert_ne!(first, second);
        assert_eq!(std::fs::read(first).unwrap(), recognized.as_bytes());
        assert_eq!(std::fs::read(second).unwrap(), b"other");
        state.clear();
        assert!(state.checked_ocr(&token).unwrap().is_none());
    }
    #[test]
    fn last_image_receives_only_remaining_batch_budget() {
        use std::time::Duration;
        assert_eq!(
            ocr_timeout(Duration::ZERO).unwrap(),
            Duration::from_secs(30)
        );
        assert_eq!(
            ocr_timeout(Duration::from_millis(89_750)).unwrap(),
            Duration::from_millis(250)
        );
        assert!(ocr_timeout(Duration::from_secs(90)).is_err());
    }
    #[test]
    fn retains_successes_when_other_images_fail_or_are_empty() {
        let paths = ["ok.png", "error.png", "empty.png", "last.png"].map(PathBuf::from);
        let output = ocr_batch(&paths, |path| match path.to_str().unwrap() {
            "ok.png" => Ok("first".into()),
            "last.png" => Ok("last".into()),
            "empty.png" => Ok("  ".into()),
            _ => Err("decode failed".into()),
        });
        assert_eq!(
            (output.recognized, output.empty, output.failed.len()),
            (2, 1, 1)
        );
        assert!(output.text.contains("first") && output.text.contains("last"));
        assert!(!output.text.contains("error.png") && !output.text.contains("empty.png"));
    }
    #[test]
    fn invalid_ocr_does_not_poison_copyable_batch() {
        let paths = ["good.png", "bad.png"].map(PathBuf::from);
        let output = ocr_batch(&paths, |p| {
            if p == Path::new("good.png") {
                Ok("valid".into())
            } else {
                Ok("bad\0text".into())
            }
        });
        assert_eq!((output.recognized, output.failed.len()), (1, 1));
        assert!(output.text.contains("valid"));
        assert!(!output.text.contains('\0'));
    }
    #[test]
    fn oversized_result_does_not_discard_earlier_text() {
        let paths = ["one.png", "two.png"].map(PathBuf::from);
        let output = ocr_batch(&paths, |p| {
            if p == Path::new("one.png") {
                Ok("small".into())
            } else {
                Ok("x".repeat(OCR_LIMIT))
            }
        });
        assert_eq!(output.recognized, 1);
        assert_eq!(output.failed.len(), 1);
        assert!(output.text.contains("small"));
    }
}

// Check the source before filesystem probes, before requesting replacement
// consent and after the final probes. Do not authorize a newly stale review.
fn review_image_import(
    paths: &[PathBuf],
    current: impl Fn() -> Result<(), String>,
    validate: impl Fn(&Path) -> bool,
    approve: impl FnOnce() -> Result<bool, String>,
) -> Result<bool, String> {
    current()?;
    if paths.is_empty() || paths.len() > 20 || paths.iter().any(|p| !validate(p)) {
        return Err("Only existing local images are supported".into());
    }
    current()?;
    if !approve()? {
        return Ok(false);
    }
    current()?;
    if paths.iter().any(|p| !validate(p)) {
        return Err("Image selection changed; choose again".into());
    }
    current()?;
    Ok(true)
}

// Both panel imports and selected-path imports use the same consent and
// validation sequence. The caller owns the image lease and captured revision.
fn import_reviewed_images_at(
    app: &AppHandle,
    monitor: Option<tauri::window::Monitor>,
    paths: Vec<PathBuf>,
    revision: u64,
    current: impl Fn() -> Result<(), String>,
) -> Result<bool, String> {
    if !review_image_import(&paths, current, is_image, || {
        approve_image_replacement(app, revision)
    })? {
        return Ok(false);
    }
    app.state::<Files>()
        .replace_at(FileBatch::local(paths), Some(revision))?;
    if let Err(error) = show_files_at(app, monitor, true) {
        app.state::<Files>().clear();
        return Err(error);
    }
    Ok(true)
}

/// Import reviewed paths into the image utility without exposing its internal
/// lease, batch revision or storage types to other native modules.
pub(crate) fn open_reviewed_images(
    app: &AppHandle,
    monitor: Option<tauri::window::Monitor>,
    paths: Vec<PathBuf>,
    current: impl Fn() -> Result<(), String>,
) -> Result<bool, String> {
    let _image_lease = app.state::<Files>().1.acquire()?;
    let revision = app.state::<Files>().revision()?;
    import_reviewed_images_at(app, monitor, paths, revision, current)
}

fn is_image(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        opensill_core::builtins::IMAGE_EXTENSIONS
            .iter()
            .any(|allowed| ext.eq_ignore_ascii_case(allowed))
    }) && crate::local_path::canonical_local(path).is_ok_and(|actual| actual.is_file())
}

fn check_clipboard_review(
    app: &AppHandle,
    window: &tauri::WebviewWindow,
    expected: &crate::clipboard::Snapshot,
    review: &crate::actions::ReviewGuard,
) -> Result<(), String> {
    review.check(app, window)?;
    let policy = app
        .state::<crate::settings::Preferences>()
        .shared()
        .0
        .capture_policy();
    app.state::<crate::clipboard::ClipboardState>()
        .checked_current(expected, policy)?;
    review.check(app, window)
}

pub(crate) async fn context_images(
    app: AppHandle,
    window: tauri::WebviewWindow,
    paths: Vec<String>,
    expected: crate::clipboard::Snapshot,
    review: crate::actions::ReviewGuard,
) -> Result<bool, String> {
    let lease = app.state::<Files>().1.acquire()?;
    let revision = app.state::<Files>().revision()?;
    let monitor = crate::utility::anchor(&app, Some(&window));
    if paths.is_empty() || paths.len() > 20 {
        return Err("Choose 1–20 images".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        let current = || {
            if expected.source == opensill_core::actions::InputSource::Clipboard {
                check_clipboard_review(&app, &window, &expected, &review)
            } else {
                review.check(&app, &window)
            }
        };
        let paths = paths.into_iter().map(PathBuf::from).collect();
        import_reviewed_images_at(&app, monitor, paths, revision, current)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn clipboard_png(
    app: &AppHandle,
    expected: &crate::clipboard::Snapshot,
) -> Result<Vec<u8>, String> {
    let state = app.state::<crate::clipboard::ClipboardState>();
    let prefs = app.state::<crate::settings::Preferences>().shared().0;
    let policy = prefs.capture_policy();
    let changed = || {
        app.state::<crate::settings::Preferences>()
            .shared()
            .0
            .capture_policy()
            != policy
    };
    if !expected.image_available {
        return Err("No allowed clipboard image detected".into());
    }
    state.checked_current(expected, policy)?;
    let bundle = state.image_parts(expected, policy, &prefs.excluded_apps, &changed)?;
    state.checked_current(expected, policy)?;
    if changed() {
        return Err("Clipboard changed; retry".into());
    }
    let image = crate::clipboard_formats::decode_first_image(&bundle)?;
    images::encode(&image, "png", 100)
}
pub(crate) async fn save_clipboard_image(
    app: AppHandle,
    window: tauri::WebviewWindow,
    expected: crate::clipboard::Snapshot,
    review: crate::actions::ReviewGuard,
) -> Result<Option<String>, String> {
    let lease = app.state::<Files>().1.acquire()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        let current = || check_clipboard_review(&app, &window, &expected, &review);
        current()?;
        let data = clipboard_png(&app, &expected)?;
        current()?;
        let Some(folder) = app.dialog().file().blocking_pick_folder() else {
            return Ok(None);
        };
        let folder = folder.into_path().map_err(|e| e.to_string())?;
        current()?;
        Ok(Some(write_new_checked(
            &folder,
            "Clipboard-opensill",
            "png",
            &data,
            current,
        )?))
    })
    .await
    .map_err(|e| e.to_string())?
}
pub(crate) async fn clipboard_image_tools(
    app: AppHandle,
    window: tauri::WebviewWindow,
    expected: crate::clipboard::Snapshot,
    review: crate::actions::ReviewGuard,
) -> Result<bool, String> {
    let lease = app.state::<Files>().1.acquire()?;
    let revision = app.state::<Files>().revision()?;
    let monitor = crate::utility::anchor(&app, Some(&window));
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        let current = || check_clipboard_review(&app, &window, &expected, &review);
        current()?;
        let data = clipboard_png(&app, &expected)?;
        current()?;
        let temp = Arc::new(tempfile::tempdir().map_err(|e| e.to_string())?);
        let path = temp.path().join("Clipboard.png");
        std::fs::write(&path, data).map_err(|e| e.to_string())?;
        // In-flight OCR/convert tasks retain an Arc to the temporary input.
        current()?;
        if !approve_image_replacement(&app, revision)? {
            return Ok(false);
        }
        current()?;
        app.state::<Files>().replace_at(
            FileBatch {
                paths: vec![path],
                _temp: Some(temp),
                ..Default::default()
            },
            Some(revision),
        )?;
        if let Err(e) = show_files_at(&app, monitor, true) {
            app.state::<Files>().clear();
            return Err(e);
        }
        Ok(true)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod revision_tests {
    use super::*;

    #[test]
    fn reviewed_image_import_revokes_source_before_consent_and_after_final_probe() {
        use std::cell::Cell;
        let paths = vec![PathBuf::from("reviewed.png")];
        for revoke_on_probe in [1, 2] {
            let valid = Cell::new(true);
            let probes = Cell::new(0);
            let approvals = Cell::new(0);
            let result = review_image_import(
                &paths,
                || {
                    if valid.get() {
                        Ok(())
                    } else {
                        Err("source changed".into())
                    }
                },
                |_| {
                    probes.set(probes.get() + 1);
                    if probes.get() == revoke_on_probe {
                        valid.set(false);
                    }
                    true
                },
                || {
                    approvals.set(approvals.get() + 1);
                    Ok(true)
                },
            );
            assert_eq!(result, Err("source changed".into()));
            assert_eq!(approvals.get(), revoke_on_probe - 1);
        }
    }

    #[test]
    fn reviewed_image_import_cancel_does_not_repeat_probes() {
        use std::cell::Cell;
        let paths = vec![PathBuf::from("reviewed.png")];
        let probes = Cell::new(0);
        let result = review_image_import(
            &paths,
            || Ok(()),
            |_| {
                probes.set(probes.get() + 1);
                true
            },
            || Ok(false),
        );
        assert_eq!(result, Ok(false));
        assert_eq!(probes.get(), 1);
    }

    #[test]
    fn append_keeps_order_temporary_input_and_invalidates_old_results() {
        let state = Files::default();
        let dir = Arc::new(tempfile::tempdir().unwrap());
        let first = dir.path().join("clipboard.png");
        let other = PathBuf::from("other.png");
        let initial = state
            .replace(FileBatch {
                paths: vec![first.clone()],
                _temp: Some(dir.clone()),
                ..Default::default()
            })
            .unwrap();
        let (_, ocr) = state.begin_ocr(&initial.token).unwrap();
        state.publish_ocr(&ocr, "old text").unwrap();
        let unchanged = state
            .append(&initial.token, vec![first.clone()])
            .unwrap()
            .selection();
        assert_eq!(unchanged.token, initial.token);
        assert!(state.checked_ocr(&ocr).unwrap().is_some());
        let next = state
            .append(&initial.token, vec![other.clone(), first.clone()])
            .unwrap()
            .selection();
        assert_ne!(next.token, initial.token);
        assert!(state.checked_ocr(&ocr).unwrap().is_none());
        let batch = state.checked(&next.token).unwrap();
        assert_eq!(batch.paths, vec![first, other]);
        assert!(Arc::ptr_eq(batch._temp.as_ref().unwrap(), &dir));
        assert!(state
            .append(&initial.token, vec!["late.png".into()])
            .is_err());
    }
    #[test]
    fn picker_outcomes_are_distinct_and_never_serialize_paths_on_rejection() {
        let cancelled = serde_json::to_value(PickOutcome::Cancelled).unwrap();
        assert_eq!(cancelled, serde_json::json!({"status":"cancelled"}));
        let rejected = serde_json::to_value(PickOutcome::Rejected {
            message: "Too many".into(),
        })
        .unwrap();
        assert_eq!(
            rejected,
            serde_json::json!({"status":"rejected","message":"Too many"})
        );
        let selected = serde_json::to_value(PickOutcome::Selected {
            selection: ImageSelection {
                files: vec![FileInfo {
                    name: "input.png".into(),
                    path: "C:/input.png".into(),
                }],
                token: "17".into(),
            },
        })
        .unwrap();
        assert_eq!(
            selected,
            serde_json::json!({"status":"selected","selection":{"files":[{"name":"input.png","path":"C:/input.png"}],"token":"17"}})
        );
    }
    #[test]
    fn append_over_limit_is_atomic_and_closed_batch_rejects_late_picker() {
        let state = Files::default();
        let initial = state
            .replace(FileBatch::local(
                (0..20).map(|i| PathBuf::from(format!("{i}.png"))).collect(),
            ))
            .unwrap();
        let (_, ocr) = state.begin_ocr(&initial.token).unwrap();
        state.publish_ocr(&ocr, "previous OCR").unwrap();
        state
            .publish_output(
                initial.token.parse().unwrap(),
                "previous-output",
                &["saved.png".into()],
            )
            .unwrap();
        assert!(matches!(
            state
                .append(&initial.token, vec!["extra.png".into()])
                .unwrap(),
            PickOutcome::Rejected { .. }
        ));
        assert_eq!(
            state.checked_ocr(&ocr).unwrap().as_deref(),
            Some("previous OCR")
        );
        assert_eq!(
            state.output_path("previous-output", 0).unwrap(),
            "saved.png"
        );
        assert_eq!(state.checked(&initial.token).unwrap().paths.len(), 20);
        state.clear();
        assert!(state
            .append(&initial.token, vec!["late.png".into()])
            .is_err());
        let empty = state.reload().unwrap();
        assert_eq!(
            state
                .append(&empty.token, vec!["new.png".into()])
                .unwrap()
                .selection()
                .files
                .len(),
            1
        );
    }
    #[test]
    fn late_picker_cannot_repopulate_closed_window() {
        let state = Files::default();
        let revision = state.revision().unwrap();
        state.clear();
        assert!(state
            .replace_at(FileBatch::local(vec!["late.png".into()]), Some(revision))
            .is_err());
        assert!(state.0.lock().unwrap().paths.is_empty());
        let next = state.revision().unwrap();
        assert!(state
            .replace_at(FileBatch::local(vec!["new.png".into()]), Some(next))
            .is_ok());
    }
    #[test]
    fn replaced_and_closed_batches_reject_old_ui_tokens() {
        let state = Files::default();
        let first = state
            .replace(FileBatch::local(vec!["first.png".into()]))
            .unwrap();
        assert_eq!(
            state.checked(&first.token).unwrap().paths,
            vec![PathBuf::from("first.png")]
        );
        let second = state
            .replace(FileBatch::local(vec!["second.png".into()]))
            .unwrap();
        assert!(state.checked(&first.token).is_err());
        assert_eq!(
            state.checked(&second.token).unwrap().paths,
            vec![PathBuf::from("second.png")]
        );
        state.clear();
        assert!(state.checked(&second.token).is_err());
    }
}

#[cfg(test)]
mod ocr_identity_tests {
    use super::*;
    #[test]
    fn ocr_result_identity_changes_even_when_the_batch_is_unchanged() {
        let state = Files::default();
        let selection = state
            .replace(FileBatch::local(vec!["a.png".into()]))
            .unwrap();
        let (_, first) = state.begin_ocr(&selection.token).unwrap();
        assert!(state.checked_ocr(&first).unwrap().is_none());
        state.publish_ocr(&first, "a\r\nb").unwrap();
        assert_eq!(
            state.checked_ocr(&first).unwrap().as_deref(),
            Some("a\r\nb")
        );
        let (_, next) = state.begin_ocr(&selection.token).unwrap();
        assert_ne!(next, first);
        assert!(state.checked_ocr(&first).unwrap().is_none());
        assert!(state.publish_ocr(&first, "late").is_err());
        state.publish_ocr(&next, "new").unwrap();
        assert_eq!(state.checked_ocr(&next).unwrap().as_deref(), Some("new"));
        state.clear();
        assert!(state.checked_ocr(&next).unwrap().is_none());
        assert!(state.publish_ocr(&next, "late").is_err());
    }
    #[test]
    fn empty_ocr_and_replaced_batches_cannot_be_copied() {
        let state = Files::default();
        let selection = state
            .replace(FileBatch::local(vec!["a.png".into()]))
            .unwrap();
        let (_, token) = state.begin_ocr(&selection.token).unwrap();
        state.publish_ocr(&token, " \r\n").unwrap();
        assert!(state.checked_ocr(&token).unwrap().is_none());
        let next = state
            .replace(FileBatch::local(vec!["b.png".into()]))
            .unwrap();
        assert!(state.begin_ocr(&selection.token).is_err());
        let (_, other) = state.begin_ocr(&next.token).unwrap();
        assert_ne!(token, other);
    }
}

#[cfg(test)]
mod batch_edit_tests {
    use super::*;
    #[test]
    fn order_is_explicit_and_old_ocr_is_invalidated() {
        let state = Files::default();
        let selection = state
            .replace(FileBatch::local(vec![
                "a.png".into(),
                "b.png".into(),
                "c.png".into(),
            ]))
            .unwrap();
        let (_, ocr) = state.begin_ocr(&selection.token).unwrap();
        state.publish_ocr(&ocr, "old").unwrap();
        assert!(state.edit(&selection.token, 0, "up").is_err());
        assert_eq!(state.checked_ocr(&ocr).unwrap().as_deref(), Some("old"));
        let next = state.edit(&selection.token, 0, "down").unwrap();
        assert_eq!(
            state.checked(&next.token).unwrap().paths,
            vec![
                PathBuf::from("b.png"),
                PathBuf::from("a.png"),
                PathBuf::from("c.png")
            ]
        );
        assert!(state.checked_ocr(&ocr).unwrap().is_none());
        assert!(state.edit(&selection.token, 0, "remove").is_err());
        let next = state.edit(&next.token, 2, "up").unwrap();
        assert_eq!(
            state.checked(&next.token).unwrap().paths,
            vec![
                PathBuf::from("b.png"),
                PathBuf::from("c.png"),
                PathBuf::from("a.png")
            ]
        );
    }
    #[test]
    fn removal_only_edits_selection_and_releases_empty_temporary_batch() {
        let dir = Arc::new(tempfile::tempdir().unwrap());
        let path = dir.path().join("clip.png");
        std::fs::write(&path, b"image").unwrap();
        let state = Files::default();
        let selection = state
            .replace(FileBatch {
                paths: vec![path.clone()],
                _temp: Some(dir.clone()),
                ..Default::default()
            })
            .unwrap();
        let next = state.edit(&selection.token, 0, "remove").unwrap();
        assert!(next.files.is_empty());
        assert!(path.exists());
        assert!(state.0.lock().unwrap()._temp.is_none());
        assert!(state.checked(&next.token).is_err());
        drop(dir);
        assert!(!path.exists());
    }
}

#[cfg(test)]
mod cancellation_tests {
    use super::*;
    #[test]
    fn reload_preserves_paths_but_revokes_old_operations_and_ocr() {
        let state = Files::default();
        let old = state
            .replace(FileBatch::local(vec!["a.png".into()]))
            .unwrap();
        let (_, ocr) = state.begin_ocr(&old.token).unwrap();
        state.publish_ocr(&ocr, "old").unwrap();
        let old_job = format!("{}:1", old.token);
        let first = state.2.begin(&old.token, &old_job).unwrap();
        let next = state.reload().unwrap();
        assert_ne!(old.token, next.token);
        assert!(state.checked(&old.token).is_err());
        assert_eq!(
            state.checked(&next.token).unwrap().paths,
            vec![PathBuf::from("a.png")]
        );
        assert!(state.checked_ocr(&ocr).unwrap().is_none());
        assert!(state.publish_ocr(&ocr, "late").is_err());
        drop(first);
        let next_job = format!("{}:1", next.token);
        let second = state.2.begin(&next.token, &next_job).unwrap();
        assert!(!state.2.cancel(&old_job));
        assert!(!second.cancelled());
    }
    #[test]
    fn delayed_cancel_does_not_affect_a_new_operation() {
        let state = Operations::default();
        assert!(state.begin("1", "2:1").is_err());
        assert!(state.begin("1", "1:").is_err());
        let first = state.begin("1", "1:1").unwrap();
        assert!(state.begin("1", "1:2").is_err());
        assert!(!state.cancel("1:2"));
        assert!(!first.cancelled());
        assert!(state.cancel("1:1"));
        assert!(first.cancelled());
        drop(first);
        let second = state.begin("1", "1:2").unwrap();
        assert!(!state.cancel("1:1"));
        assert!(!second.cancelled());
        drop(second);
        assert!(!state.cancel("1:2"));
        assert!(state.begin("1", "1:1").is_err());
        assert!(state.begin("1", "1:2").is_err());
        for invalid in ["1:0", "1:03", "1:18446744073709551616"] {
            assert!(state.begin("1", invalid).is_err());
        }
        let third = state.begin("1", "1:3").unwrap();
        drop(third);
        let fresh = state.begin("2", "2:1").unwrap();
        drop(fresh);
        assert!(state.begin("1", "1:4").is_err());
    }
    #[test]
    fn cancelled_ocr_preserves_completed_pages_and_discards_in_flight_result() {
        let count = std::cell::Cell::new(0);
        let paths = ["a.png", "b.png", "c.png"].map(PathBuf::from);
        let result = ocr_batch_until(
            &paths,
            |_| {
                count.set(count.get() + 1);
                Ok(format!("result-{}", count.get()))
            },
            || count.get() >= 2,
        );
        assert!(result.cancelled);
        assert_eq!(result.recognized, 1);
        assert_eq!(count.get(), 2);
        assert!(result.text.contains("result-1"));
        assert!(!result.text.contains("result-2"));
        assert!(result.failed.is_empty());
    }
}

#[cfg(all(test, unix))]
mod output_alias_tests {
    use super::*;
    #[test]
    fn changed_alias_does_not_publish_or_strand_temporary_output() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let first = root.path().join("first");
        let second = root.path().join("second");
        std::fs::create_dir(&first).unwrap();
        std::fs::create_dir(&second).unwrap();
        let alias = root.path().join("alias");
        symlink(&first, &alias).unwrap();
        let checks = std::cell::Cell::new(0);
        let result = write_new_checked(&alias, "output", "png", b"data", || {
            checks.set(checks.get() + 1);
            if checks.get() == 2 {
                std::fs::remove_file(&alias).unwrap();
                symlink(&second, &alias).unwrap();
            }
            Ok(())
        });
        assert!(result.unwrap_err().contains("changed"));
        assert_eq!(std::fs::read_dir(&first).unwrap().count(), 0);
        assert_eq!(std::fs::read_dir(&second).unwrap().count(), 0);
    }
}

#[cfg(test)]
mod output_identity_tests {
    use super::*;
    #[test]
    fn outputs_are_bound_to_committed_operation_and_revoked_by_publication_or_reload() {
        let state = Files::default();
        let selection = state
            .replace(FileBatch::local(vec!["a.png".into()]))
            .unwrap();
        let batch = state.begin_output(&selection.token).unwrap();
        let first = state
            .publish_output(batch.revision, "1:1", &["one.png".into(), "two.png".into()])
            .unwrap()
            .unwrap();
        assert_eq!(state.output_path(&first, 1).unwrap(), "two.png");
        assert!(state.output_path(&first, 2).is_err());
        state.begin_ocr(&selection.token).unwrap();
        assert_eq!(state.output_path(&first, 0).unwrap(), "one.png");
        state.begin_output(&selection.token).unwrap();
        assert_eq!(state.output_path(&first, 0).unwrap(), "one.png");
        let second = state
            .publish_output(batch.revision, "1:2", &["new.png".into()])
            .unwrap()
            .unwrap();
        assert!(state.output_path(&first, 0).is_err());
        assert_eq!(state.output_path(&second, 0).unwrap(), "new.png");
        state.reload().unwrap();
        assert!(state.output_path(&second, 0).is_err());
        assert!(state
            .publish_output(batch.revision, "1:3", &["late.png".into()])
            .unwrap()
            .is_none());
    }
}

#[cfg(test)]
mod output_transaction_tests {
    use super::*;
    #[test]
    fn failed_processing_retains_committed_output_until_replacement_is_published() {
        let state = Files::default();
        let selection = state
            .replace(FileBatch::local(vec!["input.png".into()]))
            .unwrap();
        let batch = state.begin_output(&selection.token).unwrap();
        let previous = state
            .publish_output(batch.revision, "1:1", &["old.png".into()])
            .unwrap()
            .unwrap();
        let lease = state.1.acquire().unwrap();
        assert!(state.1.acquire().is_err());
        let next = state.begin_output(&selection.token).unwrap();
        drop(next);
        drop(lease); // Simulate an encoder/destination failure before publication.
        assert_eq!(
            state.output_paths(&previous).unwrap(),
            vec!["old.png".to_owned()]
        );
        let next = state.begin_output(&selection.token).unwrap();
        assert!(state
            .publish_output(next.revision, "1:2", &[])
            .unwrap()
            .is_none());
        assert!(state.output_paths(&previous).is_err());
        state.clear();
        assert!(state
            .publish_output(next.revision, "1:3", &["late.png".into()])
            .unwrap()
            .is_none());
    }
}
