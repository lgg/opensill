//! Bounded native clipboard capture and opt-in history coordination.
//! Explicit clipboard writes are handled by a separate worker.
use opensill_core::{classify, ContextKind, actions::InputSource};
use serde::{Deserialize,Serialize};
use crate::clipboard_formats::{Bundle,Part,Format,MAX_PAYLOAD};
use std::{sync::{Arc, Mutex, atomic::{AtomicBool,AtomicU64, Ordering}}, time::Duration};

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
            Self::Timeout => "Clipboard owner timed out; recovering with backoff. Refresh to retry.",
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
    #[serde(default)] pub sequence:Option<u32>,
}
impl Snapshot {
    pub(crate) fn empty(status: CaptureStatus) -> Self {
        Self { text: String::new(), kind: ContextKind::Empty, status, source: InputSource::Clipboard, files:Vec::new(),image_available:false,sequence:None }
    }
    fn text(text: String) -> Self {
        Self { kind: classify(&text), text, status: CaptureStatus::Ready, source: InputSource::Clipboard, files:Vec::new(),image_available:false,sequence:None }
    }
}
#[derive(Default)]
struct Counters{reads:AtomicU64,busy:AtomicU64,timeouts:AtomicU64,unavailable:AtomicU64,discarded:AtomicU64,history_dropped:AtomicU64}
#[derive(Serialize)]
pub struct CaptureDiagnostics{enabled:bool,status:String,reads:u64,busy:u64,timeouts:u64,unavailable:u64,discarded:u64,history_dropped:u64}
// A queued recording carries both independent epochs. History opt-in and
// capture refresh/pause must not revive obsolete queued clipboard payloads.
struct PendingHistory{bundle:Bundle,history_generation:u64,capture_generation:u64,policy:u64}
struct CaptureSlot {
    snapshot: Snapshot,
    generation: u64,
    owner: CaptureOwner,
    policy: u64,
    reading_since: Option<std::time::Instant>,
}

impl CaptureSlot {
    fn new(snapshot: Snapshot, generation: u64, owner: CaptureOwner, policy: u64) -> Self {
        let reading_since = (snapshot.status == CaptureStatus::Reading)
            .then(std::time::Instant::now);
        Self { snapshot, generation, owner, policy, reading_since }
    }
}

#[derive(Clone)]
pub struct ClipboardState {
    snapshot: Arc<Mutex<CaptureSlot>>,
    counters:Arc<Counters>,
    refresh: Arc<AtomicBool>,
    enabled: Arc<AtomicBool>,
    generation:Arc<AtomicU64>,
    reader:Arc<Mutex<crate::clipboard_worker::Reader>>,
}
impl Default for ClipboardState {
    fn default() -> Self {
        Self {
            snapshot: Arc::new(Mutex::new(CaptureSlot::new(Snapshot::empty(CaptureStatus::Waiting), 0, CaptureOwner::default(), 0))),
            counters:Arc::new(Counters::default()),
            refresh: Arc::new(AtomicBool::new(true)),
            enabled: Arc::new(AtomicBool::new(true)),
            generation:Arc::new(AtomicU64::new(0)),
            reader:Arc::new(Mutex::new(crate::clipboard_worker::Reader::default())),
        }
    }
}
impl ClipboardState {
    pub fn diagnostics(&self,policy:u64)->CaptureDiagnostics{
        let c=&self.counters;let load=|v:&AtomicU64|v.load(Ordering::Relaxed);
        CaptureDiagnostics{enabled:self.enabled(),status:self.current(policy).status.label().into(),reads:load(&c.reads),busy:load(&c.busy),timeouts:load(&c.timeouts),unavailable:load(&c.unavailable),discarded:load(&c.discarded),history_dropped:load(&c.history_dropped)}
    }
    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.lock().unwrap_or_else(|e| e.into_inner()).snapshot.clone()
    }

    fn is_reading(&self) -> bool {
        self.snapshot.lock().unwrap_or_else(|e| e.into_inner()).snapshot.status
            == CaptureStatus::Reading
    }

    fn refresh_locked(&self, slot: &mut CaptureSlot, enabled: bool) {
        let epoch = self.generation.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        self.refresh.store(true, Ordering::Release);
        // Immediately release the old payload and its read deadline.
        let status = if enabled { CaptureStatus::Reading } else { CaptureStatus::Paused };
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
            && slot.reading_since.is_some_and(|at| at.elapsed() > Duration::from_secs(2))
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
    pub(crate) fn checked_current(&self,expected:Option<u32>,policy:u64)->Result<Snapshot,String>{
        let current=self.current(policy);
        if expected.is_none()||current.sequence!=expected||sequence()!=expected{return Err("Clipboard changed. Refresh the panel and retry.".into());}
        Ok(current)
    }
    pub fn enabled(&self) -> bool { self.enabled.load(Ordering::Acquire) }
    pub(crate) fn generation(&self)->u64{self.generation.load(Ordering::Acquire)}
    fn allows_recording(&self,generation:u64)->bool{self.enabled()&&self.generation()==generation}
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
        let value = if self.enabled() { value } else { Snapshot::empty(CaptureStatus::Paused) };
        *slot = CaptureSlot::new(value, self.generation(), CaptureOwner::current(), 0);
    }

    fn publish_status(&self, status: CaptureStatus, generation: u64, captured_owner: CaptureOwner, policy: u64) -> bool {
        let mut slot = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        if !self.enabled() || self.generation() != generation || self.refresh.load(Ordering::Acquire) {
            return false;
        }
        *slot = CaptureSlot::new(Snapshot::empty(status), generation, captured_owner, policy);
        true
    }

    fn publish_capture(&self, value: Snapshot, generation: u64, captured_owner: CaptureOwner, policy: u64) -> bool {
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
    pub fn start(&self, history: crate::history::History,app:tauri::AppHandle) {
        use tauri::Manager;
        let state = self.clone();
        let (record_tx,record_rx)=std::sync::mpsc::sync_channel::<PendingHistory>(4);
        let writer=history.clone();let writer_app=app.clone();let writer_capture=self.clone();
        std::thread::spawn(move||while let Ok(pending)=record_rx.recv(){
            if writer.record_generation_if(&pending.bundle,pending.history_generation,||crate::ensure_running(&writer_app).is_ok()&&writer_capture.allows_recording(pending.capture_generation)&&writer_app.state::<crate::settings::Preferences>().shared().0.capture_policy()==pending.policy).is_err(){
                writer_capture.counters.history_dropped.fetch_add(1,Ordering::Relaxed);
                eprintln!("Clipboard history write failed");
            }
        });
        let events=crate::clipboard_listener::start();
        std::thread::spawn(move || {
            let mut last = None;
            let mut last_owner = CaptureOwner::default();
            let mut previous_capture=None;
            let mut last_policy=None;
            let mut retry = 0;
            let mut observed_once = false;
            let mut was_enabled = false;
            let mut record_change = false;
            let mut generation=history.generation();
            let mut capture_generation=state.generation.load(Ordering::Acquire);
            let mut retry_at:Option<std::time::Instant>=None;
            let mut recovery_attempts=0u32;
            let mut notified=false;
            while crate::ensure_running(&app).is_ok() {
                if state.enabled() {
                    if !was_enabled { observed_once = false; record_change = false; previous_capture=None; }
                    was_enabled = true;
                    let seq = sequence();
                    let clipboard_owner = CaptureOwner::current();
                    // Zero means Windows could not establish the clipboard sequence.
                    // Do not display unversioned content or record the first copy
                    // observed after access recovers as a known new copy.
                    if seq.is_none(){
                        let _ = state.publish_status(CaptureStatus::SequenceUnavailable, state.generation(), clipboard_owner, 0);
                        observed_once=false;record_change=false;previous_capture=None;
                        last=None;last_owner=clipboard_owner;retry=0;retry_at=None;
                        recovery_attempts=0;notified=true;
                        std::thread::sleep(Duration::from_millis(350));continue;
                    }
                    let prefs=app.state::<crate::settings::Preferences>().shared().0;let policy=prefs.capture_policy();
                    let policy_changed=last_policy!=Some(policy);
                    let force = state.refresh.swap(false, Ordering::AcqRel);
                    let recovery=retry_at.is_some_and(|at|std::time::Instant::now()>=at);
                    let changed=seq!=last||clipboard_owner!=last_owner;
                    let observe=force||policy_changed||changed||recovery||notified;
                    // A queued notification or delayed-render notification
                    // is a refresh hint, not proof of a new user copy.
                    let decision=if observe{recording_decision(force||policy_changed,changed,observed_once,seq,history.enabled())}else{None};
                    // Always establish a missing opt-in baseline on the first
                    // known observation, even if it is not eligible for history.
                    // Otherwise the *next* genuine copy would become the baseline.
                    let ticket=history.recording_ticket(seq,decision==Some(true)&&seq!=last);
                    if observe {
                        if decision.is_some(){
                            record_change=ticket.is_some();
                            if let Some(ticket)=ticket{generation=ticket;}
                        }
                        if force||policy_changed||changed{recovery_attempts=0;}
                        notified=false;
                        retry_at=None;
                        capture_generation=state.generation.load(Ordering::Acquire);
                        observed_once = true;
                        // Invalidate old text before any potentially delayed native rendering.
                        if !state.publish_status(CaptureStatus::Reading, capture_generation, clipboard_owner, policy) {
                            notified = true;
                            continue;
                        }
                        last = seq;last_owner=clipboard_owner;last_policy=Some(policy);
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
                        let stale=||crate::ensure_running(&app).is_err()||!state.enabled()||!baseline.owner_current()||state.refresh.load(Ordering::Acquire)||state.generation.load(Ordering::Acquire)!=capture_generation||app.state::<crate::settings::Preferences>().shared().0.capture_policy()!=policy;
                        let retain_history = record_change && history.enabled() && history.generation() == generation;
                        // The worker checks privacy after materializing supported formats
                        // in one clipboard lock. No preliminary content is published.
                        let result=state.reader.lock().unwrap_or_else(|e|e.into_inner()).read(
                            baseline, retain_history, &prefs.excluded_apps, false, &stale);
                        match result {
                            Ok((value,bundle)) => {
                                state.counters.reads.fetch_add(1,Ordering::Relaxed);
                                // Discard a capture if the clipboard changed during read.
                                let captured=value.sequence;
                                if same_known_sequence(captured,sequence())&&!stale() {
                                    let should_record = retain_history
                                        && history.enabled() && history.generation() == generation
                                        && history_eligible(&value);
                                    retry=0;recovery_attempts=0;retry_at=None;
                                    let different=previous_capture!=Some((captured,initial_owner));
                                    if !state.publish_capture(value,capture_generation,initial_owner,policy){state.counters.discarded.fetch_add(1,Ordering::Relaxed);notified=true;continue;}
                                    record_change=false;
                                    previous_capture=Some((captured,initial_owner));last=captured;last_owner=initial_owner;
                                    if should_record && different && !bundle.parts.is_empty() && !stale()
                                        && sequence()==captured && history.enabled() && history.generation()==generation {
                                        if record_tx.try_send(PendingHistory{bundle,history_generation:generation,capture_generation,policy}).is_err(){
                                            state.counters.history_dropped.fetch_add(1,Ordering::Relaxed);
                                            eprintln!("Clipboard history queue full or unavailable");
                                        }
                                    }
                                } else { state.counters.discarded.fetch_add(1,Ordering::Relaxed);notified=true; }
                            }
                            Err(crate::clipboard_worker::ReadError::Cancelled)=>{
                                state.counters.discarded.fetch_add(1,Ordering::Relaxed);
                                notified=true;continue;
                            }
                            Err(error) => {
                                use crate::clipboard_worker::ReadError;
                                let counter=match error{ReadError::Busy=>&state.counters.busy,ReadError::Timeout=>&state.counters.timeouts,ReadError::Unavailable=>&state.counters.unavailable,ReadError::Cancelled=>&state.counters.discarded};
                                counter.fetch_add(1,Ordering::Relaxed);
                                retry += 1;
                                if error==crate::clipboard_worker::ReadError::Timeout{
                                    // Do not repeatedly start a new process for an unresponsive owner of this sequence.
                                    retry=3;
                                }
                                if retry>=3{
                                    let mut value = Snapshot::empty(error.capture_status());
                                    value.sequence = seq;
                                    if !state.publish_capture(value, capture_generation, initial_owner, policy) {
                                        state.counters.discarded.fetch_add(1, Ordering::Relaxed);
                                        notified = true;
                                        continue;
                                    }
                                    // A transient lock held by another clipboard manager must not
                                    // permanently hide otherwise unchanged clipboard content.
                                    // Slow owners and broken helpers are retried at bounded backoff.
                                    if recovery_attempts<4{
                                        retry_at=Some(std::time::Instant::now()+Duration::from_secs(2u64<<recovery_attempts));
                                        recovery_attempts+=1;
                                    }
                                }
                            }
                        }
                    }
                } else {
                    if let Ok(mut reader)=state.reader.try_lock(){reader.reset();}
                    was_enabled=false;retry_at=None;recovery_attempts=0;notified=false;retry=0;
                }
                // Notifications wake capture immediately; timeout handles retry and lost events.
                let wait=Duration::from_millis(if retry>0&&retry<3{100}else{350});
                match events.recv_timeout(wait){Ok(())=>notified=true,Err(std::sync::mpsc::RecvTimeoutError::Disconnected)=>std::thread::sleep(wait),Err(std::sync::mpsc::RecvTimeoutError::Timeout)=>{}}
            }
            state.reader.lock().unwrap_or_else(|e|e.into_inner()).reset();
            state.refresh();
        });
    }
}

fn history_eligible(snapshot: &Snapshot) -> bool {
    snapshot.sequence.is_some()
        && snapshot.status.recordable()
}
fn same_known_sequence(a:Option<u32>,b:Option<u32>)->bool{a.is_some_and(|n|n!=0&&b==Some(n))}
// None preserves the current recording decision for a retry of the same copy.
// A notification alone must not opt in retroactively.
fn recording_decision(reset:bool,changed:bool,observed:bool,sequence:Option<u32>,enabled:bool)->Option<bool>{
    if reset{Some(false)}else if changed{Some(observed&&sequence.is_some()&&enabled)}else{None}
}

#[cfg(windows)]
fn owner()->isize{(unsafe{windows_sys::Win32::System::DataExchange::GetClipboardOwner()}) as isize}
#[cfg(not(windows))]
fn owner()->isize{0}
#[cfg(windows)]
pub(crate) fn sequence() -> Option<u32> {
    let n = unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() };
    (n != 0).then_some(n)
}
#[cfg(not(windows))]
pub(crate) fn sequence() -> Option<u32> { None }

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct CaptureOwner {
    hwnd: isize,
    pid: Option<u32>,
}

impl CaptureOwner {
    fn current() -> Self {
        let hwnd = owner();
        Self { hwnd, pid: crate::foreground::window_pid(hwnd) }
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
        Self { sequence, owner: CaptureOwner { hwnd: 0, pid: None } }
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
        let baseline = Self { sequence: expected_sequence?, owner: expected_owner };
        baseline.matches_initial(sequence(), CaptureOwner::current())
            .then_some(baseline)
    }

    fn owner_current(self) -> bool {
        CaptureOwner::current() == self.owner
    }
}

/// A clipboard version includes its owner because delayed rendering can
/// postpone sequence-number changes. Encode the HWND as hex to avoid loss
/// of pointer-sized values at the JavaScript IPC boundary.
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
pub struct Version{pub sequence:u32,pub owner:String}
/// Never replace a newer clipboard item with an asynchronous action result.
/// The caller's observed version is only a compare-and-write baseline; it
/// does not authorize input. A native clipboard snapshot must agree too.
pub(crate) fn reviewed_output_version(snapshot:&Snapshot,expected:Option<Version>,before:Option<&Version>,after:Option<&Version>)->Option<Version>{
    expected.filter(|v|v.sequence!=0&&before==Some(v)&&after==Some(v)
        &&(snapshot.source!=InputSource::Clipboard||snapshot.sequence==Some(v.sequence)))
}
pub(crate) fn version()->Option<Version>{
    let seq=sequence()?;
    let hwnd=owner();
    if sequence()!=Some(seq)||owner()!=hwnd{return None;}
    Some(Version{sequence:seq,owner:format!("{:x}",hwnd as usize)})
}

fn retain_format(format: &Format, rich: bool, image_only: bool, bundle: &Bundle) -> bool {
    if image_only {
        return matches!(format, Format::Png | Format::DibV5 | Format::Dib);
    }
    if matches!(format, Format::Text | Format::Files) {
        return true;
    }
    if !rich {
        return false;
    }
    // Still materialize alternate image formats, but retain only the preferred
    // history encoding. Explicit image actions may retain alternatives.
    !matches!(format, Format::Dib | Format::DibV5)
        || !bundle.parts.iter().any(|part| matches!(part.format, Format::Png | Format::DibV5))
}

// Materialize each advertised supported format once, including formats
// introduced by an earlier renderer. A finite list bounds the number of
// requests; the worker deadline also bounds a non-responsive renderer.
fn materialize_formats(
    formats: &[(Format, u32)],
    mut available: impl FnMut(u32) -> bool,
    mut materialize: impl FnMut(u32) -> Result<(), ()>,
    mut private: impl FnMut() -> Result<bool, ()>,
) -> Result<bool, ()> {
    if formats.iter().any(|(_, id)| *id == 0) { return Err(()); }
    let mut processed = vec![false; formats.len()];
    loop {
        if private()? { return Ok(false); }
        let next = formats.iter().enumerate()
            .find(|(index, (_, id))| !processed[*index] && available(*id));
        let Some((index, (_, id))) = next else { return Ok(true); };
        materialize(*id)?;
        processed[index] = true;
    }
}

// Called while the native clipboard is locked. No caller receives a partial
// bundle when privacy checks fail, even if text has already been read.
fn capture_parts(
    formats: impl IntoIterator<Item = (Format, u32)>,
    rich: bool,
    image_only: bool,
    mut read: impl FnMut(u32, usize) -> Result<Option<Vec<u8>>, ()>,
    mut private: impl FnMut() -> Result<bool, ()>,
) -> Result<Option<Bundle>, ()> {
    let mut bundle = Bundle::default();
    let mut remaining = if image_only { crate::clipboard_formats::MAX_IMAGE_INPUT } else { MAX_PAYLOAD };
    if private()? { return Ok(None); }
    for (format, id) in formats {
        let retained = retain_format(&format, rich, image_only, &bundle);
        let limit = if !retained { 0 } else if matches!(format, Format::Text | Format::Files) { remaining.min(256*1024) } else { remaining };
        let payload = read(id, limit)?;
        // Delayed rendering may introduce a privacy marker even when we
        // discard the format's bytes. Recheck before retaining anything.
        if private()? { return Ok(None); }
        if let Some(mut bytes) = payload {
            if bytes.len() > limit || limit == 0 { return Err(()); }
            if format == Format::Text {
                if bytes.len() % 2 != 0 { continue; }
                let Some(i) = bytes.chunks_exact(2).position(|c| c == [0, 0]) else { continue; };
                bytes.truncate((i + 1) * 2);
            }
            if format == Format::Files {
                let Some(normalized) = crate::clipboard_formats::normalized_drop(&bytes) else { continue; };
                bytes = normalized;
            }
            remaining = remaining.checked_sub(bytes.len()).ok_or(())?;
            bundle.parts.push(Part { format, bytes });
        }
    }
    if private()? { return Ok(None); }
    Ok(Some(bundle))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum NativeCaptureError {
    Busy,
    Unavailable,
}

#[cfg(windows)]
pub(crate) fn read_bundle(
    baseline: CaptureBaseline,
    rich: bool,
    excluded: &[String],
    image_only: bool,
) -> Result<(Snapshot, Bundle), NativeCaptureError> {
    use windows_sys::Win32::{System::{DataExchange::*,Memory::*},Foundation::HGLOBAL};
    struct Lock;impl Drop for Lock{fn drop(&mut self){unsafe{CloseClipboard();}}}
    struct Global(HGLOBAL);impl Drop for Global{fn drop(&mut self){unsafe{GlobalUnlock(self.0);}}}
    fn read(id:u32,limit:usize)->Result<Option<Vec<u8>>,()>{
        if id==0{return Err(());}
        if unsafe{IsClipboardFormatAvailable(id)}==0{return Ok(None);}
        // Request even unretained supported formats: delayed rendering can
        // change the privacy markers. A zero budget avoids copying their bytes.
        let h=unsafe{GetClipboardData(id)};if h.is_null(){return Err(());}
        if limit==0{return Ok(None);}
        let n=unsafe{GlobalSize(h)};if n==0||n>limit{return Ok(None);}
        let p=unsafe{GlobalLock(h)};if p.is_null(){return Err(());}
        let _g=Global(h);Ok(Some(unsafe{std::slice::from_raw_parts(p.cast::<u8>(),n)}.to_vec()))
    }
    let ids=["ExcludeClipboardContentFromMonitorProcessing","CanIncludeInClipboardHistory","CanUploadToCloudClipboard"].map(|s|{let w:Vec<_>=s.encode_utf16().chain(Some(0)).collect();unsafe{RegisterClipboardFormatW(w.as_ptr())}});
    // A delayed renderer can materialize additional native formats. Check
    // privacy indicators both before and after the content reads.
    let private = || {
        privacy_markers_private(
            ids,
            |id| unsafe { IsClipboardFormatAvailable(id) } != 0,
            |id| read(id, 64),
        )
    };
    let kinds=[Format::Text,Format::Files,Format::Html,Format::Rtf,Format::Png,Format::DibV5,Format::Dib];
    let formats:Vec<_>=kinds.into_iter().map(|f|{let id=crate::clipboard_formats::format_id(&f);(f,id)}).collect();
    let image_ids=[Format::Dib,Format::DibV5,Format::Png].map(|f|crate::clipboard_formats::format_id(&f));
    let name = baseline.owner.pid.map(crate::foreground::process_executable).unwrap_or_default();
    let mut bundle=Bundle::default();
    let image_available;
    let captured_sequence;
    {
        if unsafe { OpenClipboard(std::ptr::null_mut()) } == 0 {
            return Err(NativeCaptureError::Busy);
        }
        let _lock=Lock;
        // The helper may have been queued or started after another copy.
        // Check before requesting any format, including privacy markers,
        // because the requests themselves can advance the sequence.
        if !baseline.matches_initial(sequence(), CaptureOwner::current()) {
            return Err(NativeCaptureError::Busy);
        }
        if excluded_owner(baseline.owner.hwnd, &name, excluded) {
            return Ok((with_sequence(Snapshot::empty(CaptureStatus::Excluded), sequence()), bundle));
        }
        if private().map_err(|_| NativeCaptureError::Unavailable)? {
            return Ok((with_sequence(Snapshot::empty(CaptureStatus::Private), sequence()), bundle));
        }
        if !materialize_formats(&formats,
            |id| unsafe { IsClipboardFormatAvailable(id) } != 0,
            |id| read(id, 0).map(|_| ()), &private).map_err(|_| NativeCaptureError::Unavailable)? {
            return Ok((with_sequence(Snapshot::empty(CaptureStatus::Private), sequence()), Bundle::default()));
        }
        let materialized_sequence = sequence().ok_or(NativeCaptureError::Busy)?;
        bundle = match capture_parts(formats, rich, image_only, read, private).map_err(|_| NativeCaptureError::Unavailable)? {
            Some(parts) => parts,
            None => return Ok((with_sequence(Snapshot::empty(CaptureStatus::Private),sequence()),Bundle::default())),
        };
        if !baseline.owner_current() {
            return Err(NativeCaptureError::Busy);
        }
        image_available=image_ids.iter().any(|&id|id!=0&&unsafe{IsClipboardFormatAvailable(id)}!=0);
        captured_sequence=sequence();
        if captured_sequence != Some(materialized_sequence) { return Err(NativeCaptureError::Busy); }
    } // no database, decoding or UI while holding clipboard
    if image_only{let mut s=Snapshot::empty(CaptureStatus::Image);s.image_available=image_available;return Ok((with_sequence(s,captured_sequence),bundle));}
    if bundle.parts.is_empty(){let mut s=Snapshot::empty(if image_available{CaptureStatus::Image}else{CaptureStatus::UnsupportedFormat});s.image_available=image_available;return Ok((with_sequence(s,captured_sequence),bundle));}
    // A malformed text or file-drop format must not suppress other valid formats.
    bundle.parts.retain(|p|match p.format{
        Format::Files=>!crate::clipboard_formats::parse_drop(&p.bytes).is_empty(),
        Format::Text=>crate::clipboard_formats::valid_text(&p.bytes),
        _=>true,
    });
    if bundle.parts.is_empty()||bundle.validate().is_err(){
        let mut s=Snapshot::empty(CaptureStatus::InvalidFormat);s.image_available=image_available;
        return Ok((with_sequence(s,captured_sequence),Bundle::default()));
    }
    let files=bundle.files();
    let mut snapshot=if files.len()==1{Snapshot::text(files[0].to_string_lossy().into())}
        else if !files.is_empty(){Snapshot{kind:ContextKind::Empty,text:String::new(),status:CaptureStatus::Files,source:InputSource::Clipboard,files:Vec::new(),image_available:false,sequence:None}}
        else if let Some(text)=bundle.plain_text(){Snapshot::text(text)}
        else{Snapshot::empty(CaptureStatus::Rich)};
    snapshot.files=files.iter().map(|p|p.to_string_lossy().into_owned()).collect();snapshot.image_available=image_available;
    Ok((with_sequence(snapshot,captured_sequence),bundle))
}
fn with_sequence(mut snapshot:Snapshot,sequence:Option<u32>)->Snapshot{snapshot.sequence=sequence;snapshot}
#[cfg(not(windows))]
pub(crate) fn read_bundle(_:CaptureBaseline,_:bool,_:&[String],_:bool)->Result<(Snapshot,Bundle),NativeCaptureError>{Ok((Snapshot::empty(CaptureStatus::UnsupportedPlatform),Bundle::default()))}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capture_status_roundtrips_with_legacy_json_labels_and_binary_ipc() {
        for status in [CaptureStatus::Ready, CaptureStatus::Private, CaptureStatus::Reading, CaptureStatus::Timeout] {
            let snapshot = Snapshot::empty(status);
            assert_eq!(serde_json::to_value(&snapshot).unwrap()["status"], status.label());
            let bytes = bincode::serialize(&snapshot).unwrap();
            let decoded: Snapshot = bincode::deserialize(&bytes).unwrap();
            assert_eq!(decoded.status, status);
        }
    }

    #[test]
    fn typed_capture_source_preserves_json_labels_and_worker_frames() {
        for (source, label) in [(InputSource::Clipboard, "clipboard"), (InputSource::Selection, "selection")] {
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
        for reason in [CaptureStatus::Private, CaptureStatus::Excluded, CaptureStatus::InvalidFormat, CaptureStatus::Reading, CaptureStatus::Timeout, CaptureStatus::Unavailable] {
            assert!(!history_eligible(&with_sequence(Snapshot::empty(reason), Some(42))));
        }
        assert!(!history_eligible(&Snapshot::text("value".into())));
        assert!(history_eligible(&with_sequence(Snapshot::text("value".into()), Some(42))));
    }

    #[test]
    fn capture_retention_is_separate_from_format_materialization() {
        let empty = Bundle::default();
        for format in [Format::Html, Format::Rtf, Format::Png, Format::DibV5, Format::Dib] {
            assert!(!retain_format(&format, false, false, &empty));
            assert!(retain_format(&format, true, false, &empty));
        }
        assert!(retain_format(&Format::Text, false, false, &empty));
        assert!(retain_format(&Format::Files, false, false, &empty));
        let png = Bundle { parts: vec![Part { format: Format::Png, bytes: vec![1] }] };
        assert!(!retain_format(&Format::Dib, true, false, &png));
        assert!(retain_format(&Format::Dib, false, true, &png));
        assert!(!retain_format(&Format::Text, false, true, &png));
    }

    #[test]
    fn newly_advertised_supported_format_is_materialized_before_publication() {
        use std::cell::{Cell, RefCell};
        let newly_available = Cell::new(false);
        let private = Cell::new(false);
        let order = RefCell::new(Vec::new());
        let allowed = materialize_formats(&[(Format::Text, 1), (Format::Html, 2)],
            |id| id == 2 || newly_available.get(),
            |id| {
                order.borrow_mut().push(id);
                if id == 2 { newly_available.set(true); } else { private.set(true); }
                Ok(())
            }, || Ok(private.get())).unwrap();
        assert!(!allowed);
        assert_eq!(*order.borrow(), vec![2, 1]);
    }

    #[test]
    fn materialization_rejects_unavailable_native_format_id_and_failed_renderer() {
        assert!(materialize_formats(&[(Format::Text, 0)], |_| true, |_| Ok(()), || Ok(false)).is_err());
        assert!(materialize_formats(&[(Format::Html, 2)], |_| true, |_| Err(()), || Ok(false)).is_err());
    }

    #[test]
    fn late_privacy_marker_discards_already_read_text_in_both_history_modes() {
        use std::cell::Cell;
        for rich in [false, true] {
            let private = Cell::new(false);
            let calls = Cell::new(0);
            let result = capture_parts([(Format::Text, 1), (Format::Html, 2)], rich, false, |id, limit| {
                calls.set(calls.get() + 1);
                if id == 1 { return Ok(Some(vec![65, 0, 0, 0])); }
                assert_eq!(limit > 0, rich);
                private.set(true);
                Ok(None)
            }, || Ok(private.get())).unwrap();
            assert!(result.is_none());
            assert_eq!(calls.get(), 2);
        }
    }

    #[test]
    fn unreadable_later_format_or_privacy_marker_never_returns_partial_data() {
        for rich in [false, true] {
            let result = capture_parts([(Format::Text, 1), (Format::Html, 2)], rich, false, |id, _| {
                if id == 1 { Ok(Some(vec![65, 0, 0, 0])) } else { Err(()) }
            }, || Ok(false));
            assert!(result.is_err());
            let checks = std::cell::Cell::new(0);
            let result = capture_parts([(Format::Text, 1)], rich, false, |_, _| Ok(Some(vec![65, 0, 0, 0])), || {
                checks.set(checks.get() + 1);
                if checks.get() >= 2 { Err(()) } else { Ok(false) }
            });
            assert!(result.is_err());
        }
    }

    #[test]
    fn clean_capture_materializes_unretained_formats_without_retaining_them() {
        let checks = std::cell::Cell::new(0);
        let result = capture_parts([(Format::Text, 1), (Format::Html, 2)], false, false, |id, limit| {
            checks.set(checks.get() + 1);
            if id == 1 { Ok(Some(vec![65, 0, 0, 0])) }
            else { assert_eq!(limit, 0); Ok(None) }
        }, || Ok(false)).unwrap().unwrap();
        assert_eq!(result.plain_text().as_deref(), Some("A"));
        assert_eq!(result.parts.len(), 1);
        assert_eq!(checks.get(), 2);
    }

    #[test]fn unknown_sequence_never_authorizes_content(){
        assert!(!same_known_sequence(None,None));
        assert!(!same_known_sequence(Some(0),Some(0)));
        assert!(!same_known_sequence(Some(1),None));
        assert!(!same_known_sequence(Some(1),Some(2)));
        assert!(same_known_sequence(Some(1),Some(1)));
    }
    #[test]fn notification_only_does_not_create_new_history_eligibility(){
        assert_eq!(recording_decision(false,false,true,Some(12),true),None);
        assert_eq!(recording_decision(false,true,false,Some(12),true),Some(false));
        assert_eq!(recording_decision(false,true,true,None,true),Some(false));
        assert_eq!(recording_decision(false,true,true,Some(12),false),Some(false));
        assert_eq!(recording_decision(false,true,true,Some(12),true),Some(true));
        assert_eq!(recording_decision(true,true,true,Some(12),true),Some(false));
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

    #[test]fn explicit_refresh_releases_previous_payload_and_rejects_old_capture(){
        let state=ClipboardState::default();state.publish(Snapshot::text("previous private payload".into()));
        let epoch=state.generation();state.refresh();
        assert_ne!(state.generation(),epoch);assert!(state.snapshot().text.is_empty());assert!(state.is_reading());
        assert!(!state.publish_capture(Snapshot::text("late".into()),epoch,CaptureOwner::current(),0));
        state.set_enabled(false);state.refresh();
        assert!(!state.is_reading());assert_eq!(state.snapshot().status,CaptureStatus::Paused);
    }
    #[test] fn disabling_clears_and_prevents_publication() {
        let s = ClipboardState::default();
        s.publish(Snapshot::text("secret".into()));
        s.set_enabled(false);
        s.publish(Snapshot::text("stale".into()));
        assert_eq!(s.snapshot().status, CaptureStatus::Paused);
        assert!(s.snapshot().text.is_empty());
    }
    #[test] fn diagnostics_do_not_serialize_capture_content(){
        let s=ClipboardState::default();s.publish(Snapshot::text("unique-secret-marker".into()));
        let json=serde_json::to_string(&s.diagnostics(0)).unwrap();
        assert!(!json.contains("unique-secret-marker"));assert!(json.contains("history_dropped"));
    }
    #[test]fn old_generation_cannot_publish_after_resume(){
        let s=ClipboardState::default();let old=s.generation.load(Ordering::Acquire);
        s.set_enabled(false);s.set_enabled(true);s.refresh.store(false,Ordering::Release);
        let mut value=Snapshot::text("old".into());value.sequence=sequence();
        assert!(!s.publish_capture(value,old,CaptureOwner::current(),0));assert!(s.snapshot().text.is_empty());
    }
    #[test]fn capture_keeps_native_sequence(){assert_eq!(with_sequence(Snapshot::empty(CaptureStatus::Ready),Some(42)).sequence,Some(42));}
    #[test] fn distinguishes_clipboard_source() {
        assert_eq!(Snapshot::text("https://example.org".into()).kind, ContextKind::Url);
        assert_eq!(Snapshot::text("text".into()).source, InputSource::Clipboard);
    }
}

impl ClipboardState{
    pub(crate) fn image_parts(&self,excluded:&[String],policy_changed:impl Fn()->bool)->Result<Bundle,String>{
    if !self.enabled(){return Err("Clipboard capture is paused".into());}
    let generation=self.generation.load(Ordering::Acquire);let seq=sequence();
    if seq.is_none(){return Err("Clipboard sequence unavailable; retry".into());}
    let baseline = CaptureBaseline::observe(seq, CaptureOwner::current()).ok_or("Clipboard changed; retry")?;
    let stale=||!self.enabled()||self.generation.load(Ordering::Acquire)!=generation||sequence()!=seq||!baseline.owner_current()||policy_changed();
    let mut reader=self.reader.try_lock().map_err(|_|"Clipboard reader busy; retry")?;
    let (snapshot,bundle)=reader.read(baseline,false,excluded,true,&stale).map_err(|e|e.status().to_owned())?;
    if stale(){return Err("Clipboard capture changed; retry".into());}
    if snapshot.sequence!=seq||!snapshot.image_available||bundle.parts.is_empty(){return Err("Clipboard image unavailable, private, or exceeds 64 MB".into());}
    Ok(bundle)
    }
}

// If a non-null owner cannot be identified, do not bypass the configured
// application exclusions. A null owner (e.g. closed source) has no identity
// to check; native privacy markers are still applied above.
fn excluded_owner(owner:isize,name:&str,excluded:&[String])->bool{
    !excluded.is_empty()&&((owner!=0&&name.is_empty())||excluded.iter().any(|v|v.eq_ignore_ascii_case(name)))
}
// A delayed privacy marker can itself advertise another marker. Check the
// exclusion flag on every iteration and inspect newly advertised flags
// before declaring the clipboard eligible. At most two marker reads occur.
fn privacy_markers_private(
    ids: [u32; 3],
    mut available: impl FnMut(u32) -> bool,
    mut read: impl FnMut(u32) -> Result<Option<Vec<u8>>, ()>,
) -> Result<bool, ()> {
    if ids.contains(&0) {
        return Ok(true);
    }
    let mut processed = [false; 2];
    loop {
        if available(ids[0]) {
            return Ok(true);
        }
        let next = (0..processed.len())
            .find(|&index| !processed[index] && available(ids[index + 1]));
        let Some(index) = next else {
            return Ok(false);
        };
        let data = read(ids[index + 1])?.unwrap_or_default();
        if !privacy_marker_allows(&data) {
            return Ok(true);
        }
        processed[index] = true;
    }
}

fn privacy_marker_allows(data:&[u8])->bool{
    data.get(..4).is_some_and(|v|v==[1,0,0,0])
}
#[cfg(test)]
mod privacy_tests{
    use super::*;
    #[test]fn unreadable_owner_does_not_bypass_exclusions(){
        let exclusions=vec!["keepass.exe".into()];
        assert!(excluded_owner(1,"",&exclusions));
        assert!(excluded_owner(1,"KeePass.EXE",&exclusions));
        assert!(!excluded_owner(1,"notepad.exe",&exclusions));
        assert!(!excluded_owner(0,"",&exclusions));
        assert!(!excluded_owner(1,"",&[]));
    }
    #[test]
    fn delayed_privacy_marker_can_advertise_an_earlier_marker() {
        use std::cell::Cell;
        let earlier = Cell::new(false);
        let result = privacy_markers_private(
            [1, 2, 3],
            |id| id == 3 || (id == 2 && earlier.get()),
            |id| {
                if id == 3 {
                    earlier.set(true);
                    Ok(Some(vec![1, 0, 0, 0]))
                } else {
                    Ok(Some(vec![0, 0, 0, 0]))
                }
            },
        );
        assert_eq!(result, Ok(true));
    }

    #[test]
    fn delayed_marker_can_advertise_exclusion_or_fail() {
        use std::cell::Cell;
        let exclude = Cell::new(false);
        assert_eq!(privacy_markers_private(
            [1, 2, 3],
            |id| id == 3 || (id == 1 && exclude.get()),
            |_| {
                exclude.set(true);
                Ok(Some(vec![1, 0, 0, 0]))
            },
        ), Ok(true));
        assert_eq!(privacy_markers_private([1, 2, 3], |id| id == 3, |_| Err(())), Err(()));
        assert_eq!(privacy_markers_private([1, 2, 3], |id| id != 1, |_| Ok(Some(vec![1, 0, 0, 0]))), Ok(false));
    }

    #[test]fn fail_closed_marker(){
        assert!(privacy_marker_allows(&[1,0,0,0]));
        for data in [&[][..],&[0,0,0,0],&[2,0,0,0],&[1,0,0]]{assert!(!privacy_marker_allows(data));}
    }
}

#[cfg(test)]
mod output_version_tests{
    use super::*;
    #[test]
    fn native_capture_baseline_rejects_new_copy_and_reused_hwnd_before_rendering() {
        let owner = CaptureOwner { hwnd: 123, pid: Some(42) };
        let baseline = CaptureBaseline { sequence: 10, owner };
        assert!(baseline.matches_initial(Some(10), owner));
        assert!(!baseline.matches_initial(Some(11), owner));
        assert!(!baseline.matches_initial(None, owner));
        assert!(!baseline.matches_initial(Some(10), CaptureOwner { hwnd: 123, pid: Some(43) }));
        assert!(!baseline.matches_initial(Some(10), CaptureOwner { hwnd: 124, pid: Some(42) }));
        let zero = CaptureBaseline { sequence: 0, owner };
        assert!(!zero.valid());
        let bytes = bincode::serialize(&baseline).unwrap();
        assert_eq!(bincode::deserialize::<CaptureBaseline>(&bytes).unwrap(), baseline);
    }

    #[test]fn clipboard_output_baseline_requires_exact_owner_sequence_and_native_input(){
        let first=Version{sequence:42,owner:"ab".into()};let changed=Version{sequence:42,owner:"cd".into()};
        let mut snapshot=Snapshot::empty(CaptureStatus::Ready);snapshot.sequence=Some(42);
        assert_eq!(reviewed_output_version(&snapshot,Some(first.clone()),Some(&first),Some(&first)),Some(first.clone()));
        assert!(reviewed_output_version(&snapshot,Some(first.clone()),Some(&first),Some(&changed)).is_none());
        assert!(reviewed_output_version(&snapshot,Some(first.clone()),Some(&changed),Some(&changed)).is_none());
        assert!(reviewed_output_version(&snapshot,Some(first.clone()),None,Some(&first)).is_none());
        snapshot.sequence=Some(41);assert!(reviewed_output_version(&snapshot,Some(first.clone()),Some(&first),Some(&first)).is_none());
        snapshot.source=InputSource::Selection;snapshot.sequence=None;
        assert_eq!(reviewed_output_version(&snapshot,Some(first.clone()),Some(&first),Some(&first)),Some(first.clone()));
        let zero=Version{sequence:0,owner:"ab".into()};assert!(reviewed_output_version(&snapshot,Some(zero.clone()),Some(&zero),Some(&zero)).is_none());
        assert!(reviewed_output_version(&snapshot,None,Some(&first),Some(&first)).is_none());
    }
}

#[cfg(test)]
mod queued_capture_tests{
    use super::*;
    #[test]fn queued_history_cannot_be_revived_by_refresh_or_pause_resume(){
        let dir=tempfile::tempdir().unwrap();
        let history=crate::history::History::default();
        history.init(dir.path().into()).unwrap();history.set_enabled(true).unwrap();
        let capture=ClipboardState::default();let history_generation=history.generation();
        let first=capture.generation();
        capture.refresh();
        history.record_generation_if(&Bundle::text("obsolete"),history_generation,||capture.allows_recording(first)).unwrap();
        assert!(history.entries().unwrap().is_empty());
        let next=capture.generation();capture.set_enabled(false);capture.set_enabled(true);
        history.record_generation_if(&Bundle::text("paused"),history_generation,||capture.allows_recording(next)).unwrap();
        assert!(history.entries().unwrap().is_empty());
        let fresh=capture.generation();
        history.record_generation_if(&Bundle::text("fresh"),history_generation,||capture.allows_recording(fresh)).unwrap();
        assert_eq!(history.entries().unwrap().len(),1);
    }
}
