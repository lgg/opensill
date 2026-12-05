//! Image-operation identity, progress and cancellation, independent of Tauri.
//! The active lease is the only authority to publish progress.
use serde::Serialize;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Phase {
    ChooseFolder,
    PreparePdf,
    SavePdf,
    Convert,
    Ocr,
}

#[derive(Clone, Default)]
pub(crate) struct Operations(Arc<Mutex<OperationState>>);

#[derive(Default)]
struct OperationState {
    revision: Option<u64>,
    last_counter: u64,
    active: Option<(String, Arc<AtomicBool>)>,
    progress: Option<OperationProgress>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct OperationProgress {
    phase: Phase,
    completed: usize,
    total: usize,
    cancelled: bool,
}

pub(crate) struct Operation {
    owner: Operations,
    id: String,
    cancelled: Arc<AtomicBool>,
}

impl Operations {
    pub(crate) fn begin(&self, revision: &str, id: &str) -> Result<Operation, String> {
        let suffix = id
            .strip_prefix(revision)
            .and_then(|s| s.strip_prefix(':'))
            .ok_or("Invalid image operation identity")?;
        if id.len() > 64 || suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
            return Err("Invalid image operation identity".into());
        }
        let generation = revision
            .parse::<u64>()
            .map_err(|_| "Invalid image revision")?;
        let counter = suffix
            .parse::<u64>()
            .map_err(|_| "Invalid image operation counter")?;
        if revision != generation.to_string() || suffix != counter.to_string() || counter == 0 {
            return Err("Invalid image operation identity".into());
        }
        let mut slot = self.0.lock().map_err(|_| "Image operation unavailable")?;
        if slot.active.is_some() {
            return Err("Another image operation is active".into());
        }
        if slot.revision.is_some_and(|previous| generation < previous) {
            return Err("Obsolete image revision".into());
        }
        if slot.revision == Some(generation) && counter <= slot.last_counter {
            return Err("Image operation identity already used".into());
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        slot.revision = Some(generation);
        slot.last_counter = counter;
        slot.active = Some((id.to_owned(), cancelled.clone()));
        slot.progress = None;
        Ok(Operation {
            owner: self.clone(),
            id: id.to_owned(),
            cancelled,
        })
    }

    pub(crate) fn progress(&self, id: &str) -> Option<OperationProgress> {
        let slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let (_, flag) = slot.active.as_ref().filter(|(active, _)| active == id)?;
        let mut progress = slot.progress.clone()?;
        progress.cancelled = flag.load(Ordering::Acquire);
        Some(progress)
    }

    pub(crate) fn cancel(&self, id: &str) -> bool {
        let slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, flag)) = slot.active.as_ref().filter(|(active, _)| active == id) {
            flag.store(true, Ordering::Release);
            true
        } else {
            false
        }
    }
}

impl Operation {
    pub(crate) fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    pub(crate) fn progress(&self, phase: Phase, completed: usize, total: usize) {
        let mut slot = self.owner.0.lock().unwrap_or_else(|e| e.into_inner());
        if slot
            .active
            .as_ref()
            .is_some_and(|(active, _)| active == &self.id)
        {
            slot.progress = Some(OperationProgress {
                phase,
                completed: completed.min(total),
                total,
                cancelled: self.cancelled(),
            });
        }
    }
}

impl Drop for Operation {
    fn drop(&mut self) {
        let mut slot = self.owner.0.lock().unwrap_or_else(|e| e.into_inner());
        if slot
            .active
            .as_ref()
            .is_some_and(|(active, _)| active == &self.id)
        {
            slot.active = None;
            slot.progress = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn progress_and_cancellation_are_bound_to_live_operation() {
        let jobs = Operations::default();
        let first = jobs.begin("1", "1:1").unwrap();
        assert!(jobs.progress("1:1").is_none());
        first.progress(Phase::ChooseFolder, 0, 3);
        assert_eq!(jobs.progress("1:1").unwrap().phase, Phase::ChooseFolder);
        first.progress(Phase::Convert, 2, 3);
        assert_eq!(jobs.progress("1:1").unwrap().completed, 2);
        assert!(jobs.progress("1:2").is_none());
        assert!(!jobs.cancel("1:2"));
        assert!(!jobs.progress("1:1").unwrap().cancelled);
        assert!(jobs.cancel("1:1"));
        assert!(jobs.progress("1:1").unwrap().cancelled);
        drop(first);
        assert!(jobs.progress("1:1").is_none());
        let next = jobs.begin("1", "1:2").unwrap();
        next.progress(Phase::Ocr, 99, 4);
        assert_eq!(jobs.progress("1:2").unwrap().completed, 4);
        assert!(jobs.progress("1:1").is_none());
    }

    #[test]
    fn phases_keep_the_existing_wire_names() {
        for (phase, expected) in [
            (Phase::ChooseFolder, "choose_folder"),
            (Phase::PreparePdf, "prepare_pdf"),
            (Phase::SavePdf, "save_pdf"),
            (Phase::Convert, "convert"),
            (Phase::Ocr, "ocr"),
        ] {
            assert_eq!(
                serde_json::to_value(phase).unwrap(),
                serde_json::Value::String(expected.into())
            );
        }
    }
}
