//! Bounded native clipboard capture and opt-in history coordination.
//! Explicit clipboard writes are handled by a separate worker.
use crate::clipboard_formats::Bundle;
use opensill_core::{actions::InputSource, classify, ContextKind};
use serde::{Deserialize, Serialize};
#[path = "clipboard_capture.rs"]
mod native_capture;
pub(crate) use native_capture::{read_bundle, CaptureMode, NativeCaptureError};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CaptureStatus {
    #[serde(rename = "waiting")]
    Waiting,
    #[serde(rename = "reading")]
    Reading,
    #[serde(rename = "paused")]
    Paused,
    #[serde(rename = "Clipboard owner is delayed; waiting for Windows")]
    Delayed,
    #[serde(rename = "Clipboard sequence unavailable")]
    SequenceUnavailable,
    #[serde(rename = "ready")]
    Ready,
    #[serde(rename = "private clipboard")]
    Private,
    #[serde(rename = "excluded application")]
    Excluded,
    #[serde(rename = "invalid clipboard format")]
    InvalidFormat,
    #[serde(rename = "image copied")]
    Image,
    #[serde(rename = "files copied")]
    Files,
    #[serde(rename = "image or rich text copied")]
    Rich,
    #[serde(rename = "no supported clipboard format")]
    UnsupportedFormat,
    #[serde(rename = "Windows adapter only")]
    UnsupportedPlatform,
    #[serde(rename = "context hidden on this display")]
    Hidden,
    #[serde(rename = "context hidden or changed")]
    Changed,
    #[serde(rename = "busy")]
    Busy,
    #[serde(rename = "Clipboard capture changed")]
    Cancelled,
    #[serde(rename = "Clipboard owner timed out; recovering with backoff. Refresh to retry.")]
    Timeout,
    #[serde(rename = "Clipboard reader unavailable; recovering with backoff.")]
    Unavailable,
}
impl CaptureStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Reading => "reading",
            Self::Paused => "paused",
            Self::Delayed => "Clipboard owner is delayed; waiting for Windows",
            Self::SequenceUnavailable => "Clipboard sequence unavailable",
            Self::Ready => "ready",
            Self::Private => "private clipboard",
            Self::Excluded => "excluded application",
            Self::InvalidFormat => "invalid clipboard format",
            Self::Image => "image copied",
            Self::Files => "files copied",
            Self::Rich => "image or rich text copied",
            Self::UnsupportedFormat => "no supported clipboard format",
            Self::UnsupportedPlatform => "Windows adapter only",
            Self::Hidden => "context hidden on this display",
            Self::Changed => "context hidden or changed",
            Self::Busy => "busy",
            Self::Cancelled => "Clipboard capture changed",
            Self::Timeout => {
                "Clipboard owner timed out; recovering with backoff. Refresh to retry."
            }
            Self::Unavailable => "Clipboard reader unavailable; recovering with backoff.",
        }
    }

    fn recordable(self) -> bool {
        matches!(self, Self::Ready | Self::Image | Self::Files | Self::Rich)
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct Snapshot {
    pub text: String,
    pub kind: ContextKind,
    pub status: CaptureStatus,
    pub source: InputSource,
    pub files: Vec<String>,
    pub image_available: bool,
    #[serde(default)]
    pub sequence: Option<u32>,
    // Host-only identity; neither worker IPC nor the UI receives it.
    #[serde(skip)]
    pub(crate) capture_owner: Option<CaptureOwner>,
}
impl Snapshot {
    pub(crate) fn empty(status: CaptureStatus) -> Self {
        Self {
            text: String::new(),
            kind: ContextKind::Empty,
            status,
            source: InputSource::Clipboard,
            files: Vec::new(),
            image_available: false,
            sequence: None,
            capture_owner: None,
        }
    }
    fn text(text: String) -> Self {
        Self {
            kind: classify(&text),
            text,
            status: CaptureStatus::Ready,
            source: InputSource::Clipboard,
            files: Vec::new(),
            image_available: false,
            sequence: None,
            capture_owner: None,
        }
    }
}
#[derive(Default)]
struct Counters {
    reads: AtomicU64,
    busy: AtomicU64,
    timeouts: AtomicU64,
    unavailable: AtomicU64,
    discarded: AtomicU64,
    history_dropped: AtomicU64,
}
#[derive(Serialize)]
pub struct CaptureDiagnostics {
    enabled: bool,
    status: String,
    reads: u64,
    busy: u64,
    timeouts: u64,
    unavailable: u64,
    discarded: u64,
    history_dropped: u64,
}
// A queued recording carries both independent epochs. History opt-in and
// capture refresh/pause must not revive obsolete queued clipboard payloads.
struct PendingHistory {
    bundle: Bundle,
    history_generation: u64,
    capture_generation: u64,
    policy: u64,
}
struct CaptureSlot {
    snapshot: Snapshot,
    generation: u64,
    owner: CaptureOwner,
    policy: u64,
    reading_since: Option<std::time::Instant>,
}

impl CaptureSlot {
    fn new(mut snapshot: Snapshot, generation: u64, owner: CaptureOwner, policy: u64) -> Self {
        snapshot.capture_owner = (snapshot.source == InputSource::Clipboard
            && snapshot.sequence.is_some())
        .then_some(owner);
        let reading_since =
            (snapshot.status == CaptureStatus::Reading).then(std::time::Instant::now);
        Self {
            snapshot,
            generation,
            owner,
            policy,
            reading_since,
        }
    }
}

#[derive(Clone)]
pub struct ClipboardState {
    snapshot: Arc<Mutex<CaptureSlot>>,
    counters: Arc<Counters>,
    refresh: Arc<AtomicBool>,
    enabled: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
    reader: Arc<Mutex<crate::clipboard_worker::Reader>>,
}
impl Default for ClipboardState {
    fn default() -> Self {
        Self {
            snapshot: Arc::new(Mutex::new(CaptureSlot::new(
                Snapshot::empty(CaptureStatus::Waiting),
                0,
                CaptureOwner::default(),
                0,
            ))),
            counters: Arc::new(Counters::default()),
            refresh: Arc::new(AtomicBool::new(true)),
            enabled: Arc::new(AtomicBool::new(true)),
            generation: Arc::new(AtomicU64::new(0)),
            reader: Arc::new(Mutex::new(crate::clipboard_worker::Reader::default())),
        }
    }
}
impl ClipboardState {
    pub fn diagnostics(&self, policy: u64) -> CaptureDiagnostics {
        let c = &self.counters;
        let load = |v: &AtomicU64| v.load(Ordering::Relaxed);
        CaptureDiagnostics {
            enabled: self.enabled(),
            status: self.current(policy).status.label().into(),
            reads: load(&c.reads),
            busy: load(&c.busy),
            timeouts: load(&c.timeouts),
            unavailable: load(&c.unavailable),
            discarded: load(&c.discarded),
            history_dropped: load(&c.history_dropped),
        }
    }
    pub fn snapshot(&self) -> Snapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .snapshot
            .clone()
    }

    fn is_reading(&self) -> bool {
        self.snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .snapshot
            .status
            == CaptureStatus::Reading
    }

    fn refresh_locked(&self, slot: &mut CaptureSlot, enabled: bool) {
        let epoch = self
            .generation
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1);
        self.refresh.store(true, Ordering::Release);
        // Immediately release the old payload and its read deadline.
        let status = if enabled {
            CaptureStatus::Reading
        } else {
            CaptureStatus::Paused
        };
        *slot = CaptureSlot::new(Snapshot::empty(status), epoch, CaptureOwner::default(), 0);
        slot.reading_since = None;
    }

    pub fn refresh(&self) {
        let mut slot = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        self.refresh_locked(&mut slot, self.enabled());
    }

    pub(crate) fn current(&self, policy: u64) -> Snapshot {
        let live_sequence = sequence();
        let slot = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        if !self.enabled() {
            return Snapshot::empty(CaptureStatus::Paused);
        }
        if live_sequence.is_none() {
            return Snapshot::empty(CaptureStatus::SequenceUnavailable);
        }
        if self.refresh.load(Ordering::Acquire) || slot.generation != self.generation() {
            return Snapshot::empty(CaptureStatus::Reading);
        }
        if slot.snapshot.status == CaptureStatus::Reading
            && slot
                .reading_since
                .is_some_and(|at| at.elapsed() > Duration::from_secs(2))
        {
            return Snapshot::empty(CaptureStatus::Delayed);
        }
        if !same_known_sequence(slot.snapshot.sequence, live_sequence)
            || slot.owner != CaptureOwner::current()
            || sequence() != live_sequence
            || slot.policy != policy
        {
            return Snapshot::empty(CaptureStatus::Reading);
        }
        // Clone only after all cheap freshness checks have succeeded.
        slot.snapshot.clone()
    }
    pub(crate) fn checked_current(&self, expected: &Snapshot, policy: u64) -> Result<(), String> {
        let current = self.current(policy);
        if !matches_reviewed_capture(expected, &current)
            || sequence() != expected.sequence
            || expected.capture_owner != Some(CaptureOwner::current())
        {
            return Err("Clipboard changed. Refresh the panel and retry.".into());
        }
        Ok(())
    }
    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }
    pub(crate) fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }
    fn allows_recording(&self, generation: u64) -> bool {
        self.enabled() && self.generation() == generation
    }
    pub fn set_enabled(&self, enabled: bool) {
        let mut slot = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        // Pause before invalidation; resume only after the new epoch and
        // empty slot are published. No reader can revive the old payload.
        if !enabled {
            self.enabled.store(false, Ordering::Release);
        }
        self.refresh_locked(&mut slot, enabled);
        if enabled {
            self.enabled.store(true, Ordering::Release);
        }
    }

    #[cfg(test)]
    fn publish(&self, value: Snapshot) {
        let mut slot = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        let value = if self.enabled() {
            value
        } else {
            Snapshot::empty(CaptureStatus::Paused)
        };
        *slot = CaptureSlot::new(value, self.generation(), CaptureOwner::current(), 0);
    }

    fn publish_status(
        &self,
        status: CaptureStatus,
        generation: u64,
        captured_owner: CaptureOwner,
        policy: u64,
    ) -> bool {
        let mut slot = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        if !self.enabled()
            || self.generation() != generation
            || self.refresh.load(Ordering::Acquire)
        {
            return false;
        }
        *slot = CaptureSlot::new(Snapshot::empty(status), generation, captured_owner, policy);
        true
    }

    fn publish_capture(
        &self,
        value: Snapshot,
        generation: u64,
        captured_owner: CaptureOwner,
        policy: u64,
    ) -> bool {
        let mut slot = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        if !self.enabled()
            || self.generation() != generation
            || self.refresh.load(Ordering::Acquire)
            || !same_known_sequence(value.sequence, sequence())
            || CaptureOwner::current() != captured_owner
        {
            return false;
        }
        *slot = CaptureSlot::new(value, generation, captured_owner, policy);
        true
    }
    pub fn start(&self, history: crate::history::History, app: tauri::AppHandle) {
        use tauri::Manager;
        let state = self.clone();
        let (record_tx, record_rx) = std::sync::mpsc::sync_channel::<PendingHistory>(4);
        let writer = history.clone();
        let writer_app = app.clone();
        let writer_capture = self.clone();
        std::thread::spawn(move || {
            while let Ok(pending) = record_rx.recv() {
                if writer
                    .record_generation_if(&pending.bundle, pending.history_generation, || {
                        crate::ensure_running(&writer_app).is_ok()
                            && writer_capture.allows_recording(pending.capture_generation)
                            && writer_app
                                .state::<crate::settings::Preferences>()
                                .shared()
                                .0
                                .capture_policy()
                                == pending.policy
                    })
                    .is_err()
                {
                    writer_capture
                        .counters
                        .history_dropped
                        .fetch_add(1, Ordering::Relaxed);
                    eprintln!("Clipboard history write failed");
                }
            }
        });
        let events = crate::clipboard_listener::start();
        std::thread::spawn(move || {
            let mut last = None;
            let mut last_owner = CaptureOwner::default();
            let mut previous_capture = None;
            let mut last_policy = None;
            let mut retry = 0;
            let mut observed_once = false;
            let mut was_enabled = false;
            let mut record_change = false;
            let mut generation = history.generation();
            let mut capture_generation = state.generation.load(Ordering::Acquire);
            let mut retry_at: Option<std::time::Instant> = None;
            let mut recovery_attempts = 0u32;
            let mut notified = false;
            while crate::ensure_running(&app).is_ok() {
                if state.enabled() {
                    if !was_enabled {
                        observed_once = false;
                        record_change = false;
                        previous_capture = None;
                    }
                    was_enabled = true;
                    let seq = sequence();
                    let clipboard_owner = CaptureOwner::current();
                    // Zero means Windows could not establish the clipboard sequence.
                    // Do not display unversioned content or record the first copy
                    // observed after access recovers as a known new copy.
                    if seq.is_none() {
                        let _ = state.publish_status(
                            CaptureStatus::SequenceUnavailable,
                            state.generation(),
                            clipboard_owner,
                            0,
                        );
                        observed_once = false;
                        record_change = false;
                        previous_capture = None;
                        last = None;
                        last_owner = clipboard_owner;
                        retry = 0;
                        retry_at = None;
                        recovery_attempts = 0;
                        notified = true;
                        std::thread::sleep(Duration::from_millis(350));
                        continue;
                    }
                    let prefs = app.state::<crate::settings::Preferences>().shared().0;
                    let policy = prefs.capture_policy();
                    let policy_changed = last_policy != Some(policy);
                    let force = state.refresh.swap(false, Ordering::AcqRel);
                    let recovery = retry_at.is_some_and(|at| std::time::Instant::now() >= at);
                    let changed = seq != last || clipboard_owner != last_owner;
                    let observe =
                        should_observe(force, policy_changed, changed, recovery, notified, retry);
                    // A queued notification or delayed-render notification
                    // is a refresh hint, not proof of a new user copy.
                    let decision = if observe {
                        recording_decision(
                            force || policy_changed,
                            changed,
                            observed_once,
                            seq,
                            history.enabled(),
                        )
                    } else {
                        None
                    };
                    // Always establish a missing opt-in baseline on the first
                    // known observation, even if it is not eligible for history.
                    // Otherwise the *next* genuine copy would become the baseline.
                    let ticket =
                        history.recording_ticket(seq, decision == Some(true) && seq != last);
                    if observe {
                        if decision.is_some() {
                            record_change = ticket.is_some();
                            if let Some(ticket) = ticket {
                                generation = ticket;
                            }
                        }
                        if force || policy_changed || changed {
                            recovery_attempts = 0;
                        }
                        notified = false;
                        retry_at = None;
                        capture_generation = state.generation.load(Ordering::Acquire);
                        observed_once = true;
                        // Invalidate old text before any potentially delayed native rendering.
                        if !state.publish_status(
                            CaptureStatus::Reading,
                            capture_generation,
                            clipboard_owner,
                            policy,
                        ) {
                            notified = true;
                            continue;
                        }
                        last = seq;
                        last_owner = clipboard_owner;
                        last_policy = Some(policy);
                        retry = 0;
                    }
                    if state.is_reading() {
                        // Delayed rendering itself can increment the sequence. Do not
                        // terminate a healthy render merely because it materialized data.
                        // Bind the worker's initial clipboard lock to the
                        // observation that created this recording ticket.
                        let Some(baseline) = CaptureBaseline::observe(last, last_owner) else {
                            notified = true;
                            continue;
                        };
                        let initial_owner = baseline.owner;
                        let stale = || {
                            crate::ensure_running(&app).is_err()
                                || !state.enabled()
                                || !baseline.owner_current()
                                || state.refresh.load(Ordering::Acquire)
                                || state.generation.load(Ordering::Acquire) != capture_generation
                                || app
                                    .state::<crate::settings::Preferences>()
                                    .shared()
                                    .0
                                    .capture_policy()
                                    != policy
                        };
                        let retain_history = record_change
                            && history.enabled()
                            && history.generation() == generation;
                        // The worker checks privacy after materializing supported formats
                        // in one clipboard lock. No preliminary content is published.
                        let result = state.reader.lock().unwrap_or_else(|e| e.into_inner()).read(
                            baseline,
                            CaptureMode::for_history(retain_history),
                            &prefs.excluded_apps,
                            &stale,
                        );
                        match result {
                            Ok((value, bundle)) => {
                                state.counters.reads.fetch_add(1, Ordering::Relaxed);
                                // Discard a capture if the clipboard changed during read.
                                let captured = value.sequence;
                                if same_known_sequence(captured, sequence()) && !stale() {
                                    let should_record = retain_history
                                        && history.enabled()
                                        && history.generation() == generation
                                        && history_eligible(&value);
                                    retry = 0;
                                    recovery_attempts = 0;
                                    retry_at = None;
                                    let different =
                                        previous_capture != Some((captured, initial_owner));
                                    if !state.publish_capture(
                                        value,
                                        capture_generation,
                                        initial_owner,
                                        policy,
                                    ) {
                                        state.counters.discarded.fetch_add(1, Ordering::Relaxed);
                                        notified = true;
                                        continue;
                                    }
                                    record_change = false;
                                    previous_capture = Some((captured, initial_owner));
                                    last = captured;
                                    last_owner = initial_owner;
                                    if should_record
                                        && different
                                        && !bundle.parts.is_empty()
                                        && !stale()
                                        && sequence() == captured
                                        && history.enabled()
                                        && history.generation() == generation
                                    {
                                        if record_tx
                                            .try_send(PendingHistory {
                                                bundle,
                                                history_generation: generation,
                                                capture_generation,
                                                policy,
                                            })
                                            .is_err()
                                        {
                                            state
                                                .counters
                                                .history_dropped
                                                .fetch_add(1, Ordering::Relaxed);
                                            eprintln!(
                                                "Clipboard history queue full or unavailable"
                                            );
                                        }
                                    }
                                } else {
                                    state.counters.discarded.fetch_add(1, Ordering::Relaxed);
                                    notified = true;
                                }
                            }
                            Err(crate::clipboard_worker::ReadError::Cancelled) => {
                                state.counters.discarded.fetch_add(1, Ordering::Relaxed);
                                notified = true;
                                continue;
                            }
                            Err(error) => {
                                use crate::clipboard_worker::ReadError;
                                let counter = match error {
                                    ReadError::Busy => &state.counters.busy,
                                    ReadError::Timeout => &state.counters.timeouts,
                                    ReadError::Unavailable => &state.counters.unavailable,
                                    ReadError::Cancelled => &state.counters.discarded,
                                };
                                counter.fetch_add(1, Ordering::Relaxed);
                                retry += 1;
                                if error == crate::clipboard_worker::ReadError::Timeout {
                                    // Do not repeatedly start a new process for an unresponsive owner of this sequence.
                                    retry = 3;
                                }
                                if retry >= 3 {
                                    let mut value = Snapshot::empty(error.capture_status());
                                    value.sequence = seq;
                                    if !state.publish_capture(
                                        value,
                                        capture_generation,
                                        initial_owner,
                                        policy,
                                    ) {
                                        state.counters.discarded.fetch_add(1, Ordering::Relaxed);
                                        notified = true;
                                        continue;
                                    }
                                    // A transient lock held by another clipboard manager must not
                                    // permanently hide otherwise unchanged clipboard content.
                                    // Slow owners and broken helpers are retried at bounded backoff.
                                    if recovery_attempts < 4 {
                                        retry_at = Some(
                                            std::time::Instant::now()
                                                + Duration::from_secs(2u64 << recovery_attempts),
                                        );
                                        recovery_attempts += 1;
                                    }
                                }
                            }
                        }
                    }
                } else {
                    if let Ok(mut reader) = state.reader.try_lock() {
                        reader.reset();
                    }
                    was_enabled = false;
                    retry_at = None;
                    recovery_attempts = 0;
                    notified = false;
                    retry = 0;
                }
                // Notifications wake capture immediately; timeout handles retry and lost events.
                let wait = Duration::from_millis(if retry > 0 && retry < 3 { 100 } else { 350 });
                match events.recv_timeout(wait) {
                    Ok(()) => notified = true,
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                        std::thread::sleep(wait)
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                }
            }
            state
                .reader
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .reset();
            state.refresh();
        });
    }
}

// Same-version notifications may be caused by delayed rendering itself.
// They must not restart the fast retry counter or bypass exhausted backoff.
// A genuine new version, policy change or explicit refresh starts a new cycle.
fn should_observe(
    force: bool,
    policy_changed: bool,
    changed: bool,
    recovery_due: bool,
    notified: bool,
    failures: u32,
) -> bool {
    force || policy_changed || changed || recovery_due || (notified && failures == 0)
}

fn matches_reviewed_capture(expected: &Snapshot, current: &Snapshot) -> bool {
    expected.source == InputSource::Clipboard
        && expected.sequence.is_some()
        && expected.capture_owner.is_some()
        && expected == current
}

fn history_eligible(snapshot: &Snapshot) -> bool {
    snapshot.sequence.is_some() && snapshot.status.recordable()
}
fn same_known_sequence(a: Option<u32>, b: Option<u32>) -> bool {
    a.is_some_and(|n| n != 0 && b == Some(n))
}
// None preserves the current recording decision for a retry of the same copy.
// A notification alone must not opt in retroactively.
fn recording_decision(
    reset: bool,
    changed: bool,
    observed: bool,
    sequence: Option<u32>,
    enabled: bool,
) -> Option<bool> {
    if reset {
        Some(false)
    } else if changed {
        Some(observed && sequence.is_some() && enabled)
    } else {
        None
    }
}

#[cfg(windows)]
fn owner() -> isize {
    (unsafe { windows_sys::Win32::System::DataExchange::GetClipboardOwner() }) as isize
}
#[cfg(not(windows))]
fn owner() -> isize {
    0
}
#[cfg(windows)]
pub(crate) fn sequence() -> Option<u32> {
    let n = unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() };
    (n != 0).then_some(n)
}
#[cfg(not(windows))]
pub(crate) fn sequence() -> Option<u32> {
    None
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) struct CaptureOwner {
    hwnd: isize,
    pid: Option<u32>,
}

impl CaptureOwner {
    fn current() -> Self {
        let hwnd = owner();
        Self {
            hwnd,
            pid: crate::foreground::window_pid(hwnd),
        }
    }
}

/// Internal worker baseline. A new copy from the same owner must not be
/// mistaken for a sequence increment caused by rendering the reviewed copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CaptureBaseline {
    sequence: u32,
    owner: CaptureOwner,
}

impl CaptureBaseline {
    #[cfg(test)]
    pub(crate) fn test_baseline(sequence: u32) -> Self {
        Self {
            sequence,
            owner: CaptureOwner { hwnd: 0, pid: None },
        }
    }

    pub(crate) fn valid(self) -> bool {
        self.sequence != 0
            && self.owner.pid != Some(0)
            && (self.owner.hwnd != 0 || self.owner.pid.is_none())
    }

    fn matches_initial(self, sequence: Option<u32>, owner: CaptureOwner) -> bool {
        self.valid() && sequence == Some(self.sequence) && owner == self.owner
    }

    fn observe(expected_sequence: Option<u32>, expected_owner: CaptureOwner) -> Option<Self> {
        let baseline = Self {
            sequence: expected_sequence?,
            owner: expected_owner,
        };
        baseline
            .matches_initial(sequence(), CaptureOwner::current())
            .then_some(baseline)
    }

    fn owner_current(self) -> bool {
        CaptureOwner::current() == self.owner
    }
}

/// The opaque owner token includes HWND and PID because delayed rendering
/// can postpone sequence increments and Windows can reuse window handles.
/// Keep the token a string to preserve the JavaScript IPC contract.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Version {
    pub sequence: u32,
    pub owner: String,
}
/// Never replace a newer clipboard item with an asynchronous action result.
/// The caller's observed version is only a compare-and-write baseline; it
/// does not authorize input. A native clipboard snapshot must agree too.
pub(crate) fn reviewed_output_version(
    snapshot: &Snapshot,
    expected: Option<Version>,
    before: Option<&Version>,
    after: Option<&Version>,
) -> Option<Version> {
    expected.filter(|v| {
        v.sequence != 0
            && before == Some(v)
            && after == Some(v)
            && (snapshot.source != InputSource::Clipboard
                || snapshot
                    .capture_owner
                    .and_then(|owner| version_for_owner(snapshot.sequence?, owner))
                    .as_ref()
                    == Some(v))
    })
}
fn version_for_owner(sequence: u32, owner: CaptureOwner) -> Option<Version> {
    if sequence == 0 || (owner.hwnd != 0 && owner.pid.is_none()) {
        return None;
    }
    Some(Version {
        sequence,
        owner: format!("{:x}:{:x}", owner.hwnd as usize, owner.pid.unwrap_or(0)),
    })
}

pub(crate) fn version() -> Option<Version> {
    let seq = sequence()?;
    let owner = CaptureOwner::current();
    if sequence() != Some(seq) || CaptureOwner::current() != owner {
        return None;
    }
    version_for_owner(seq, owner)
}

fn with_sequence(mut snapshot: Snapshot, sequence: Option<u32>) -> Snapshot {
    snapshot.sequence = sequence;
    snapshot
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capture_status_roundtrips_with_legacy_json_labels_and_binary_ipc() {
        for status in [
            CaptureStatus::Ready,
            CaptureStatus::Private,
            CaptureStatus::Reading,
            CaptureStatus::Timeout,
        ] {
            let snapshot = Snapshot::empty(status);
            assert_eq!(
                serde_json::to_value(&snapshot).unwrap()["status"],
                status.label()
            );
            let bytes = bincode::serialize(&snapshot).unwrap();
            let decoded: Snapshot = bincode::deserialize(&bytes).unwrap();
            assert_eq!(decoded.status, status);
        }
    }

    #[test]
    fn typed_capture_source_preserves_json_labels_and_worker_frames() {
        for (source, label) in [
            (InputSource::Clipboard, "clipboard"),
            (InputSource::Selection, "selection"),
        ] {
            let mut snapshot = Snapshot::empty(CaptureStatus::Ready);
            snapshot.source = source;
            assert_eq!(serde_json::to_value(&snapshot).unwrap()["source"], label);
            let bytes = bincode::serialize(&snapshot).unwrap();
            let decoded: Snapshot = bincode::deserialize(&bytes).unwrap();
            assert_eq!(decoded.source, source);
        }
        let mut json = serde_json::to_value(Snapshot::empty(CaptureStatus::Ready)).unwrap();
        json["source"] = serde_json::Value::String("unknown".into());
        assert!(serde_json::from_value::<Snapshot>(json).is_err());
    }

    #[test]
    fn history_rejects_private_excluded_invalid_or_unversioned_capture() {
        for reason in [
            CaptureStatus::Private,
            CaptureStatus::Excluded,
            CaptureStatus::InvalidFormat,
            CaptureStatus::Reading,
            CaptureStatus::Timeout,
            CaptureStatus::Unavailable,
        ] {
            assert!(!history_eligible(&with_sequence(
                Snapshot::empty(reason),
                Some(42)
            )));
        }
        assert!(!history_eligible(&Snapshot::text("value".into())));
        assert!(history_eligible(&with_sequence(
            Snapshot::text("value".into()),
            Some(42)
        )));
    }

    #[test]
    fn unknown_sequence_never_authorizes_content() {
        assert!(!same_known_sequence(None, None));
        assert!(!same_known_sequence(Some(0), Some(0)));
        assert!(!same_known_sequence(Some(1), None));
        assert!(!same_known_sequence(Some(1), Some(2)));
        assert!(same_known_sequence(Some(1), Some(1)));
    }
    #[test]
    fn same_version_notifications_cannot_reset_failed_capture_backoff() {
        assert!(should_observe(false, false, false, false, true, 0));
        for failures in 1..=4 {
            assert!(!should_observe(false, false, false, false, true, failures));
            assert!(should_observe(false, false, false, true, true, failures));
            assert!(should_observe(true, false, false, false, true, failures));
            assert!(should_observe(false, true, false, false, true, failures));
            assert!(should_observe(false, false, true, false, true, failures));
        }
    }

    #[test]
    fn notification_only_does_not_create_new_history_eligibility() {
        assert_eq!(recording_decision(false, false, true, Some(12), true), None);
        assert_eq!(
            recording_decision(false, true, false, Some(12), true),
            Some(false)
        );
        assert_eq!(
            recording_decision(false, true, true, None, true),
            Some(false)
        );
        assert_eq!(
            recording_decision(false, true, true, Some(12), false),
            Some(false)
        );
        assert_eq!(
            recording_decision(false, true, true, Some(12), true),
            Some(true)
        );
        assert_eq!(
            recording_decision(true, true, true, Some(12), true),
            Some(false)
        );
    }
    #[test]
    fn refresh_revokes_read_status_and_its_deadline() {
        let state = ClipboardState::default();
        state.refresh.store(false, Ordering::Release);
        let epoch = state.generation();
        assert!(state.publish_status(CaptureStatus::Reading, epoch, CaptureOwner::default(), 0));
        assert!(state.snapshot.lock().unwrap().reading_since.is_some());
        state.refresh();
        assert!(state.snapshot.lock().unwrap().reading_since.is_none());
        assert!(!state.publish_status(CaptureStatus::Reading, epoch, CaptureOwner::default(), 0));
        state.set_enabled(false);
        assert!(state.snapshot.lock().unwrap().reading_since.is_none());
        assert_eq!(state.snapshot().status, CaptureStatus::Paused);
        state.set_enabled(true);
        assert!(!state.publish_status(CaptureStatus::Busy, epoch, CaptureOwner::default(), 0));
        assert_eq!(state.snapshot().status, CaptureStatus::Reading);
    }

    #[test]
    fn explicit_refresh_releases_previous_payload_and_rejects_old_capture() {
        let state = ClipboardState::default();
        state.publish(Snapshot::text("previous private payload".into()));
        let epoch = state.generation();
        state.refresh();
        assert_ne!(state.generation(), epoch);
        assert!(state.snapshot().text.is_empty());
        assert!(state.is_reading());
        assert!(!state.publish_capture(
            Snapshot::text("late".into()),
            epoch,
            CaptureOwner::current(),
            0
        ));
        state.set_enabled(false);
        state.refresh();
        assert!(!state.is_reading());
        assert_eq!(state.snapshot().status, CaptureStatus::Paused);
    }
    #[test]
    fn disabling_clears_and_prevents_publication() {
        let s = ClipboardState::default();
        s.publish(Snapshot::text("secret".into()));
        s.set_enabled(false);
        s.publish(Snapshot::text("stale".into()));
        assert_eq!(s.snapshot().status, CaptureStatus::Paused);
        assert!(s.snapshot().text.is_empty());
    }
    #[test]
    fn diagnostics_do_not_serialize_capture_content() {
        let s = ClipboardState::default();
        s.publish(Snapshot::text("unique-secret-marker".into()));
        let json = serde_json::to_string(&s.diagnostics(0)).unwrap();
        assert!(!json.contains("unique-secret-marker"));
        assert!(json.contains("history_dropped"));
    }
    #[test]
    fn old_generation_cannot_publish_after_resume() {
        let s = ClipboardState::default();
        let old = s.generation.load(Ordering::Acquire);
        s.set_enabled(false);
        s.set_enabled(true);
        s.refresh.store(false, Ordering::Release);
        let mut value = Snapshot::text("old".into());
        value.sequence = sequence();
        assert!(!s.publish_capture(value, old, CaptureOwner::current(), 0));
        assert!(s.snapshot().text.is_empty());
    }
    #[test]
    fn capture_keeps_native_sequence() {
        assert_eq!(
            with_sequence(Snapshot::empty(CaptureStatus::Ready), Some(42)).sequence,
            Some(42)
        );
    }
    #[test]
    fn distinguishes_clipboard_source() {
        assert_eq!(
            Snapshot::text("https://example.org".into()).kind,
            ContextKind::Url
        );
        assert_eq!(Snapshot::text("text".into()).source, InputSource::Clipboard);
    }
}

// InvalidFormat describes malformed retained text/files after the privacy
// gate. An independently advertised image may still be read in image mode.
fn image_capture_eligible(snapshot: &Snapshot) -> bool {
    snapshot.image_available
        && (snapshot.status.recordable() || snapshot.status == CaptureStatus::InvalidFormat)
}

impl CaptureSlot {
    fn image_baseline(
        &self,
        expected: Option<u32>,
        generation: u64,
        policy: u64,
    ) -> Option<CaptureBaseline> {
        if self.generation != generation
            || self.policy != policy
            || !image_capture_eligible(&self.snapshot)
            || !same_known_sequence(self.snapshot.sequence, expected)
        {
            return None;
        }
        let baseline = CaptureBaseline {
            sequence: expected?,
            owner: self.owner,
        };
        baseline.valid().then_some(baseline)
    }
}

impl ClipboardState {
    pub(crate) fn image_parts(
        &self,
        expected: &Snapshot,
        policy: u64,
        excluded: &[String],
        policy_changed: impl Fn() -> bool,
    ) -> Result<Bundle, String> {
        let generation = self.generation();
        // Derive the native request from the already published capture,
        // never from a fresh owner observation that could identify a new copy.
        let baseline = {
            let slot = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
            if !self.enabled() || self.refresh.load(Ordering::Acquire) {
                return Err("Clipboard capture is paused or refreshing".into());
            }
            if !matches_reviewed_capture(expected, &slot.snapshot) {
                return Err("Clipboard image changed; retry".into());
            }
            slot.image_baseline(expected.sequence, generation, policy)
                .ok_or("No current allowed clipboard image; retry")?
        };
        let stale = || {
            !self.enabled()
                || self.generation() != generation
                || self.refresh.load(Ordering::Acquire)
                || !baseline.matches_initial(sequence(), CaptureOwner::current())
                || policy_changed()
        };
        let mut reader = self
            .reader
            .try_lock()
            .map_err(|_| "Clipboard reader busy; retry")?;
        let (snapshot, bundle) = reader
            .read(baseline, CaptureMode::Image, excluded, &stale)
            .map_err(|e| e.status().to_owned())?;
        if stale() {
            return Err("Clipboard capture changed; retry".into());
        }
        if snapshot.sequence != expected.sequence
            || !snapshot.status.recordable()
            || !snapshot.image_available
            || bundle.parts.is_empty()
        {
            return Err("Clipboard image unavailable, private, or exceeds 64 MB".into());
        }
        Ok(bundle)
    }
}

#[cfg(test)]
mod output_version_tests {
    use super::*;
    #[test]
    fn image_reread_requires_the_published_owner_sequence_and_policy() {
        let owner = CaptureOwner {
            hwnd: 123,
            pid: Some(42),
        };
        let mut snapshot = Snapshot::empty(CaptureStatus::Image);
        snapshot.sequence = Some(10);
        snapshot.image_available = true;
        let mut slot = CaptureSlot::new(snapshot, 2, owner, 5);
        let baseline = slot.image_baseline(Some(10), 2, 5).unwrap();
        assert_eq!(baseline.owner, owner);
        assert!(!baseline.matches_initial(
            Some(10),
            CaptureOwner {
                hwnd: 123,
                pid: Some(43)
            }
        ));
        assert!(slot.image_baseline(Some(11), 2, 5).is_none());
        assert!(slot.image_baseline(Some(10), 3, 5).is_none());
        assert!(slot.image_baseline(Some(10), 2, 6).is_none());
        assert!(slot.image_baseline(None, 2, 5).is_none());
        slot.snapshot.status = CaptureStatus::InvalidFormat;
        assert!(slot.image_baseline(Some(10), 2, 5).is_some());
        for status in [
            CaptureStatus::Private,
            CaptureStatus::Excluded,
            CaptureStatus::Reading,
            CaptureStatus::Unavailable,
        ] {
            slot.snapshot.status = status;
            assert!(slot.image_baseline(Some(10), 2, 5).is_none());
        }
    }

    #[test]
    fn native_capture_baseline_rejects_new_copy_and_reused_hwnd_before_rendering() {
        let owner = CaptureOwner {
            hwnd: 123,
            pid: Some(42),
        };
        let baseline = CaptureBaseline {
            sequence: 10,
            owner,
        };
        assert!(baseline.matches_initial(Some(10), owner));
        assert!(!baseline.matches_initial(Some(11), owner));
        assert!(!baseline.matches_initial(None, owner));
        assert!(!baseline.matches_initial(
            Some(10),
            CaptureOwner {
                hwnd: 123,
                pid: Some(43)
            }
        ));
        assert!(!baseline.matches_initial(
            Some(10),
            CaptureOwner {
                hwnd: 124,
                pid: Some(42)
            }
        ));
        let zero = CaptureBaseline { sequence: 0, owner };
        assert!(!zero.valid());
        let bytes = bincode::serialize(&baseline).unwrap();
        assert_eq!(
            bincode::deserialize::<CaptureBaseline>(&bytes).unwrap(),
            baseline
        );
    }

    #[test]
    fn host_snapshot_identity_rejects_recycled_owner_and_changed_payload() {
        let owner = CaptureOwner {
            hwnd: 123,
            pid: Some(42),
        };
        let mut snapshot = Snapshot::text("reviewed".into());
        snapshot.sequence = Some(10);
        let slot = CaptureSlot::new(snapshot, 2, owner, 5);
        let reviewed = &slot.snapshot;
        assert!(matches_reviewed_capture(reviewed, reviewed));
        let mut changed = reviewed.clone();
        changed.capture_owner = Some(CaptureOwner {
            hwnd: 123,
            pid: Some(43),
        });
        assert!(!matches_reviewed_capture(reviewed, &changed));
        changed.capture_owner = reviewed.capture_owner;
        changed.text = "replacement".into();
        assert!(!matches_reviewed_capture(reviewed, &changed));
        let encoded = bincode::serialize(reviewed).unwrap();
        let decoded: Snapshot = bincode::deserialize(&encoded).unwrap();
        assert!(decoded.capture_owner.is_none());
        assert!(!matches_reviewed_capture(reviewed, &decoded));
    }

    #[test]
    fn clipboard_output_baseline_requires_exact_owner_sequence_and_native_input() {
        let owner = CaptureOwner {
            hwnd: 123,
            pid: Some(42),
        };
        let first = version_for_owner(42, owner).unwrap();
        let changed = version_for_owner(
            42,
            CaptureOwner {
                hwnd: 123,
                pid: Some(43),
            },
        )
        .unwrap();
        let mut snapshot = Snapshot::empty(CaptureStatus::Ready);
        snapshot.sequence = Some(42);
        snapshot.capture_owner = Some(owner);
        assert!(reviewed_output_version(
            &snapshot,
            Some(changed.clone()),
            Some(&changed),
            Some(&changed)
        )
        .is_none());
        assert!(version_for_owner(
            42,
            CaptureOwner {
                hwnd: 123,
                pid: None
            }
        )
        .is_none());
        assert_eq!(
            reviewed_output_version(&snapshot, Some(first.clone()), Some(&first), Some(&first)),
            Some(first.clone())
        );
        assert!(reviewed_output_version(
            &snapshot,
            Some(first.clone()),
            Some(&first),
            Some(&changed)
        )
        .is_none());
        assert!(reviewed_output_version(
            &snapshot,
            Some(first.clone()),
            Some(&changed),
            Some(&changed)
        )
        .is_none());
        assert!(
            reviewed_output_version(&snapshot, Some(first.clone()), None, Some(&first)).is_none()
        );
        snapshot.sequence = Some(41);
        assert!(reviewed_output_version(
            &snapshot,
            Some(first.clone()),
            Some(&first),
            Some(&first)
        )
        .is_none());
        snapshot.source = InputSource::Selection;
        snapshot.sequence = None;
        assert_eq!(
            reviewed_output_version(&snapshot, Some(first.clone()), Some(&first), Some(&first)),
            Some(first.clone())
        );
        let zero = Version {
            sequence: 0,
            owner: "ab".into(),
        };
        assert!(
            reviewed_output_version(&snapshot, Some(zero.clone()), Some(&zero), Some(&zero))
                .is_none()
        );
        assert!(reviewed_output_version(&snapshot, None, Some(&first), Some(&first)).is_none());
    }
}

#[cfg(test)]
mod queued_capture_tests {
    use super::*;
    #[test]
    fn queued_history_cannot_be_revived_by_refresh_or_pause_resume() {
        let dir = tempfile::tempdir().unwrap();
        let history = crate::history::History::default();
        history.init(dir.path().into()).unwrap();
        history.set_enabled(true).unwrap();
        let capture = ClipboardState::default();
        let history_generation = history.generation();
        let first = capture.generation();
        capture.refresh();
        history
            .record_generation_if(&Bundle::text("obsolete"), history_generation, || {
                capture.allows_recording(first)
            })
            .unwrap();
        assert!(history.entries().unwrap().is_empty());
        let next = capture.generation();
        capture.set_enabled(false);
        capture.set_enabled(true);
        history
            .record_generation_if(&Bundle::text("paused"), history_generation, || {
                capture.allows_recording(next)
            })
            .unwrap();
        assert!(history.entries().unwrap().is_empty());
        let fresh = capture.generation();
        history
            .record_generation_if(&Bundle::text("fresh"), history_generation, || {
                capture.allows_recording(fresh)
            })
            .unwrap();
        assert_eq!(history.entries().unwrap().len(), 1);
    }
}
