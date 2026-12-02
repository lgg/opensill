# Pre-CI source audit — 2026-11-30

Scope: Windows 10 22H2 x64 MVP, issue #1. Baseline `f92e294d96961bf99ccfdc715cd45a8f75bd0446`. No workflow creation, CI execution, real runner, dependency installation or native build during this pass.

## Findings and changes

| Priority | Finding | Source correction |
|---|---|---|
| High | Stale context buttons and polling replies could survive a context change | Revalidate panel context before dispatch; discard outdated replies; clear failed context; add regression checks |
| High | Exclusions could change while a clipboard/UIA request was pending | Tag captures and queued history writes with the exclusion-policy fingerprint; reject obsolete data |
| High | Delayed clipboard rendering could increment the sequence during a healthy read | Sample sequence while holding clipboard lock; validate publication against owner and current sequence; respond to native notifications |
| High | Pause could race a pending history transaction | Serialize generation invalidation with commit; move blocking pause work off main thread |
| High | Local-path checks did not consistently exclude network drives, devices or alternate streams | Shared Windows path policy verifies drive type, syntax and canonical target; reuse across file, terminal, browser and executable actions |
| High | Large image dimensions could cause allocation before validation | Apply decoder bounds, pixel budgets, per-file batch errors; respect orientation and flatten alpha for JPEG/PDF |
| High | URL templates could vary authority; HTTP/RPC requests could be excessive | Fixed URL authority, control-character checks, bounded requests, loopback proxy bypass, process cleanup and explicit confirmations |
| High | Corrupt preferences could be replaced with defaults | Disable persistence if initial read/validation fails; keep the original file; require correction and restart |
| Medium | Failed provider switch left old endpoint with new provider | Restore provider on load failure, clear key, prevent actions until matching settings load; refuse empty result copy |
| Medium | Provider errors or truncated responses could be accepted as complete | Explicit error/finish-reason validation |
| Medium | Multiple external actions competed for one result channel | Acquire shared result lease before HTTP/RPC execution |
| Medium | Explorer image selection lacked exact target validation | Verify target token, executable, PID and foreground after query |
| Medium | Repeated focus shortcut, lost pointer release and redraws could impair interaction | Preserve valid same-panel target, recover focusability, bound pointer hold, restore scroll and stable action identities |
| Medium | AppBar geometry and notifications were incomplete | Validate returned bounds; notify shell of activation/position changes; skip reconciliation during shutdown |
| Medium | History UI could misreport capture and reopen dismissed details | Show actual capture status independently of recording opt-in; serialize initialization; ignore late detail responses |

## Evidence

- Source inspection covered the core, native adapters, worker IPC, UI command registration, settings, file and clipboard operations, custom actions, and relevant Windows API documentation.
- JavaScript contract executed locally with a mock DOM/IPC: 10 pages, 111 literal command references, 308 literal DOM references, 95 Rust handlers. Reported mock checks: panel 32, actions 5, history 9, settings 8 (54 total).
- Added/extended regression cases for stale panel dispatch, path syntax, invalid settings preservation, policy-gated history writes, AI errors and incomplete responses, and image processing. Rust tests were not run.
- No successful Windows executable or Rust compile is established. Cargo/rustc unavailable in the local environment; direct repository checkout/dependency access unavailable.

## Remaining gate before claiming MVP acceptance

1. On the authorized Windows runner, use existing toolchain and WebView2; run core tests, desktop check/test and debug build with the local verification script. Resolve compiler and dependency errors, generate and verify Cargo.lock. Do not install tools automatically.
2. Run real multi-monitor, mixed-DPI, AppBar, reconnect, negative-origin, focus and shutdown scenarios.
3. Exercise delayed-render owners and busy clipboard managers, privacy flags, changed exclusions, cancellation, history opt-in/retention, clipboard image and file formats.
4. Verify local and mapped drive paths, junctions and removable media; image limits/orientation/alpha and failure reports; terminal confirmations and exact targets.
5. Exercise provider switching, real/mock AI endpoints, external plugin timeout/cleanup, media/microphone and utility windows; measure resource usage.

Source review cannot establish runtime compatibility, eliminate all races or prove all possible defects absent. The path policy is not a filesystem sandbox or atomic authorization against symlink/reparse-point changes; canonicalization can itself touch a redirected target. UI context validation is a pre-dispatch guard rather than an atomic OS transaction. Trusted external programs are not sandboxed. Failed initial settings load deliberately prevents writes until the user fixes the file and restarts. Windows native history and UIA availability remain OS/provider-dependent. See [IMPLEMENTATION-STATUS.md](IMPLEMENTATION-STATUS.md) for other roadmap limitations.

## Extended defect register (same source-only pass)

| Area | Finding | Correction |
|---|---|---|
| Custom actions | Stale rule editor or rendered button could use a changed action | Scoped optimistic token, versioned action keys and exact argument confirmation |
| Desktop | Late volume/timer responses could overwrite a later user action | Serialized mutations and generation checks; hidden-window polling disabled |
| Widgets | Optional metrics/countdown were absent from profile ordering | Extend persisted order with backwards-compatible migration |
| Calendar | Date selection alone did not provide month navigation | Interactive month grid, Today, direct entry, keyboard navigation and leap-year tests |
| Clipboard history | Open/migrate/prune on every query; opt-out waited for DB reads | Lazy connection reuse, indexed expiry, independent commit gate, serialized policy save |
| Explorer | Larger selections silently truncated; empty error state could copy an empty string | Explicit omitted count and processing limits, single selection snapshot, safe empty-state controls |
| File paths | Device aliases and ambiguous output filenames were accepted | Shared conservative Windows filename policy and non-clobbering destination validation |
| Display recovery | Disabled profiles or failed creation could leave no access when the tray fails | Settings recovery, disabled context suppression, explicit overlay fallback status |
| OCR | One failed image discarded every successful result | Partial results, empty count, per-file failures, total output/time budget |

Latest implementation head: `c70554d`. All 10 UI pages parsed and matched to 95 Rust handlers (109 literal command references, 328 DOM references). 83 mock checks passed. Rust/native tests remain unexecuted; no CI or runner used. See [IMPLEMENTATION-STATUS.md](IMPLEMENTATION-STATUS.md) for precise limitations and acceptance steps.

## Follow-up pre-CI audit — 2026-11-30

Baseline `5f67a24`; reviewed/fixed source head `f7a1f57`. No workflow or runner was invoked.

| Area | Defect corrected |
|---|---|
| Panel polling | Invalidate outstanding polls after microphone/timer changes; reconcile speaker mutations; consecutive capture/selection toggles use current state. |
| URL actions | Reject ambiguous empty authority and verify the actual rendered origin, including WHATWG slash normalization. |
| AI | Normalize endpoint suffix/trailing slash; reject control characters; accept only typed Anthropic text blocks. Recover initial provider failures without dropping selection; guard requests against unloaded/mismatched provider, clear stale key/result. |
| Preferences | Treat inaccessible settings path as an error instead of assuming missing file. Serialize startup shortcut registration with settings writes, compare parsed shortcut identity and ignore events for an obsolete registration. Report persisted settings accurately if display update scheduling fails. |
| Selection | Clear stale live selection after observed focus change/loss; keep deliberately frozen keyboard context separate. |
| Clipboard history | Serialize capture policy changes and pause/resume with transaction commit; recheck capture enabled at write. Separate UI refresh from user controls; discard old reads, allow opt-out while refreshing. |
| Media | Avoid holding published snapshot mutex across a native IPC request. |
| AppBar | Pass activation state in APPBARDATA.lParam for ABM_ACTIVATE. |
| Plugins | Clear unrelated pending manifest import when another manifest is inspected; bound action matching input. |
| Image tools | Require the reviewed batch revision for OCR/conversion; invalidate on replace/clear, provide reload path. |

### Evidence

All ten pages passed the JavaScript contract and mock scenarios in the available JS runtime: 95 registered Rust handlers, 108 literal command references, 344 DOM references. 105 reported mock checks passed (panel 33, panel races 6, actions 10, desktop 12, settings 8, paths 8, history 13, images 8, AI 7). The previous checkpoint reported 83. New Rust regression cases exist but have not been executed. Reviewed relevant Windows/Tauri API signatures against documentation; this is not compilation or native execution.

### Remaining verification

No Cargo/rustc, dependency resolution, Cargo.lock, native Windows execution, or WebView2 integration run was available. Direct checkout from the execution environment failed. Dependency vulnerability scanning and native runtime correctness are unverified. Next phase, only on owner authorization: local Windows script, resolve dependencies and lockfile, compile and run Rust tests, then verify actual native clipboard/display/audio/AI/plugin scenarios and resource use. This audit does not certify absence of defects or close acceptance criteria.

## Native adapter and failure-path audit — 2026-11-30

Baseline `fff6e28`; fixed source head `18f238d`. No CI or runner used.

| Area | Finding and correction |
|---|---|
| Windows compile blocker | Tray still called removed History::cancel_pending. Migrated to capture_transition; the tray now inverts capture state under the same gate as panel IPC. Searched all 33 desktop Rust modules for remaining old method references and changed file batch call sites. |
| Multi-monitor | Foreground window center could be outside all monitors or select the wrong one for spanning windows. Use MonitorFromWindow(MONITOR_DEFAULTTONEAREST), then validated monitor geometry. |
| AppBar | Query/position return values were ignored; zero now releases the reservation and reports fallback. |
| Desktop launch | Explicit CREATE_NEW_CONSOLE for interactive PowerShell from GUI-subsystem release. |
| PDF | Process and release one decoded image at a time; maintain total pixel/page count and PDF size limits. No partial output if a page fails. |
| File output | Validate filename, extension and local destination before temporary creation and each non-clobbering persist. |
| OCR | Recheck local path and file size inside native worker; cap decoded pixels in addition to WinRT per-side limit. |
| Hotkeys | Retry registration when startup failed or an equivalent setting is not registered. |
| Utility windows | Preserve user-chosen position/size/maximized state on existing non-reloading windows on the same monitor, provided geometry remains usable. |
| History | Allow recording opt-out during explicit DB queries and after DB read failure; reject obsolete responses. Report persisted retention policy separately from cleanup failure and surface filesystem access errors. |
| Result / QR | Prevent copying an empty, loading or failed result; report QR display success only after image load and surface decode errors. |

Evidence: dependency-free mock scenarios and static UI contract executed in available JS runtime: 10 pages, 95 registered Rust handlers, 108 literal command references, 366 literal DOM references; 122 reported mock checks passed (panel 33, panel races 6, actions 10, desktop 12, settings 8, paths 8, history 19, images 8, AI 7, QR 5, result 6). Rust regression cases for streamed PDF, output names and utility geometry added, not run. Win32 monitor selection/AppBar and Tauri shortcut semantics checked against Microsoft Learn/docs.rs. No remaining occurrences of the removed cancel_pending call were found in desktop modules. This is not a full Rust type check. Native compile, dependency resolution, Cargo.lock, vulnerability scanning, real Windows/WebView2 behavior and resource measurements are still pending. No acceptance criterion closed.

## Capture policy, panel isolation and IPC contract audit — 2026-11-30

Baseline `1cf73ee`; reviewed/fixed source head `4747827`. No CI or runner used.

| Area | Finding and correction |
|---|---|
| Capture privacy | Failed settings initialization previously left capture enabled with default exclusions rather than the user's unavailable policy. Start both clipboard and selection capture paused in this case; expose settings availability in diagnostics/editor and block saves until repair/restart. Explicit user resume remains possible. |
| Clipboard owner | A non-null owner with an unavailable executable identity bypassed application exclusions. Fail closed when exclusions exist. Null owner remains supported because there is no native identity to test; Windows privacy markers still apply. |
| History data | Reject Unicode clipboard payloads with embedded NUL terminators/hidden suffixes. |
| Native action targeting | Scope retained keyboard target to invoking panel rather than any focused panel; update terminal, call, Explorer and custom action call sites. |
| Panel state | Keep stateful controls disabled until first valid IPC snapshot, remove stale media/metrics after failure, recover controls when polling resumes. |
| Settings | Report unavailable persistence and prevent edits/saves in general settings window. Reject whitespace/control characters in exclusions and control characters in shortcut/path settings. Enforce the exclusion syntax in both native worker request validators. |
| Countdown | Assign a generation to each start/stop; discard obsolete queued expiry notifications before native display. Already displayed native alerts remain dismissible. |
| Verification | Add supplementary source contract matching annotated Rust definitions to handler registration and camelCase IPC argument keys, including required arguments and duplicate keys. Dynamic calls remain covered by mock scenarios; the source checker is deliberately limited to ordinary signatures and literal objects, not a compiler. |

Evidence: 129 reported UI mock checks passed (panel 33, races 10, actions 10, desktop 12, settings 11, paths 8, AI 7, images 8, history 19, QR 5, result 6), plus 5 checker self-tests. 10 UI pages, 95 registered Rust commands, 95 annotated definitions in the seven command-containing source modules, 108 literal command references, 107 statically checked argument lists (one conditional argument expression), 373 DOM references. No new definite compilation blocker identified by this pass; native compilation is still unverified. Added Rust regression tests for clipboard validation, exclusions, timer generation. Checked changed internal target API call sites. Actual Rust tests, dependency resolution, lockfile, vulnerability audit and Windows/WebView2 behavior remain pending. No acceptance criterion closed.

## Retention recovery and asynchronous native state audit — 2026-11-30

Baseline `2593a78`, fixed source head `27f2340`. No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| History startup | The previous fail-closed capture change did not prevent opening/migrating/pruning the existing history database with guessed defaults after settings load failure. Initialize the retention policy and store before creating panels; skip opening and maintenance when settings are unavailable. |
| History recording / retention | Reject opt-in and policy saves when storage has not initialized. Keep opt-out independent of database lock. Add availability to diagnostics and IPC. |
| History UI | Disable local mutations when initialization failed, preserve independent Windows history access, remove stale previews after failed reads. |
| UI Automation | Bound selection in UTF-16 units (not Unicode scalar count), reject embedded NUL, recheck focused element and selected range after reading. Confirmed GetText truncation and compare signatures against Microsoft Learn and uiautomation 0.25 documentation. |
| Display / AppBar | Release reservation and hide an existing panel if work area is invalid or geometry/visibility application fails. Do not republish a reservation invalidated by a reentrant shell restart or destruction. |
| Image save | Serialize direct clipboard image saving with the shared image operation lease to prevent parallel native dialogs/processing. |
| Panel races | Reject panel polls during microphone or call timer mutation; invalidate outstanding snapshots at completion as well as initiation. |

Verification: 136 reported mock UI checks passed (panel 33, races 14, actions 10, desktop 12, settings 11, paths 8, AI 7, images 8, history 22, QR 5, result 6), plus 5 static checker self-tests. 10 UI pages, 96 registered commands and matching annotated definitions, 109 literal IPC names, 108 literal argument lists, 376 literal DOM references. One conditional IPC argument expression remains exercised by mocks. Added Rust regression tests for uninitialized history storage and bounded UTF-16 selection; not run. No new definite compilation blocker identified from inspected code; native compile, Cargo.lock, resolved dependency audit, and live Windows behavior remain unverified. No acceptance criterion closed.

## Native input serialization and retention retry audit — 2026-11-30

Baseline `527bd45`; source head `f1617b8`. No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| Native input | Concurrent shortcut/media/history injection could overlap with partial-batch recovery. Serialize all injected keyboard batches and reject concurrent requests. |
| Target-specific input | Foreground identity could change after confirmation and the initial restore check. Check the exact HWND and PID inside the input gate immediately before SendInput. This reduces but cannot eliminate the OS focus race; SendInput is not window-addressed. |
| Image UI | Failed explicit image reload retained a stale batch and OCR result. Invalidate the token and clear stale files/results; disable OCR, conversion and empty-result copy until appropriate data is available. |
| History retention | Failed policy cleanup previously left count/byte limits unenforced on subsequent reads. Track the successfully applied policy, retry failed cleanup before returning records, and apply the pruning steps in a transaction. |

Verification: 140 reported mock UI checks passed (panel 33, races 14, actions 10, desktop 12, settings 11, paths 8, AI 7, images 12, history 22, QR 5, result 6), plus 5 checker self-tests. 10 UI pages, 96 registered Rust commands / matching annotated definitions, 109 literal IPC names, 108 literal argument lists, 380 DOM references. Checked all 33 desktop Rust modules for remaining references to the removed send_chord helper; none. Checked selected native signatures and namespaces against uiautomation 0.25 documentation, windows 0.62.2 and windows-sys 0.61.2 documentation. Added Rust regression tests for exact target identity and failed retention transaction recovery; not executed. No new definite compile blocker found in inspected source. No native compiler or resolved dependency graph available, so no successful build or dependency vulnerability audit claimed. No acceptance criterion closed.

## Native worker framing, target identity and audio error audit — 2026-11-30

Baseline `c4d291c`; corrected source head `3230b9b`. No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| Worker IPC | A truncated header/body was indistinguishable from normal EOF at the frame boundary, so an incomplete request could be treated as clean shutdown. Distinguish invalid partial frames from normal stream closure, reject lengths beyond the wire format, and reject replies received after the request deadline. |
| Window identity | Several asynchronous actions checked an HWND/PID token and then looked up the PID again before using it. Return the validated pair from a shared helper; preserve it through custom actions, call shortcuts, terminal directory lookup and Explorer selection. Check active target before the blocking operation and recheck where applicable. HWND/PID checks mitigate, but cannot eliminate, native focus or handle-reuse races. |
| Audio / media | A native operation error could leave the published audio/media snapshot at its old value even after a potentially applied change. Invalidate the affected snapshot on an error. Panel immediately clears uncertain microphone/speaker state; a system mute fallback is explicitly labeled as a toggle rather than claiming the current mute state. |
| Local paths | Recheck document and terminal working directory after native confirmation rather than relying solely on checks performed before the dialog. This reduces stale-path use, not a filesystem sandbox or race-proof guarantee. |

Evidence: 145 reported UI mock checks passed (panel 33, races 19, actions 10, desktop 12, settings 11, paths 8, AI 7, images 12, history 22, QR 5, result 6), plus 5 static checker self-tests. 10 UI pages, 96 registered commands with matching annotated definitions, 109 literal IPC names, 108 literal argument lists, 380 DOM references. Checked all changed checked_target call sites in the command modules. Added Rust regression tests for truncated frames and target-token identity, not executed. Selected existing UIA methods (compare, compare_elements, get_text) and Windows/Tauri namespaces checked against library docs. No new definite compilation blocker identified by inspection, not proof of compilation. Cargo/rustc unavailable in this environment, Cargo.lock absent, resolved dependency audit and native Windows acceptance remain pending. No acceptance criterion closed.

## AppBar registration, plugin pipe and path recovery audit — 2026-11-30

Baseline `d83f505`; corrected source head `ae00da3`. No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| AppBar registration | A reentrant shell restart or destruction during ABM_NEW could invalidate/remove the entry and the calling code would recreate it unconditionally. Mark pending registration before the shell call, check whether it remains valid after return and roll back invalidated reservations. Native behavior remains untested. |
| Plugin RPC | Oversized output or an output read error could leave the child running until the full timeout. Monitor completed reader while supervising the process, terminate the job on read failure and report the output limit distinctly. Handle pipe thread creation failures without panic and terminate the child. |
| URL shortening | The response validator accepted arbitrary HTTP URLs on the is.gd hostname, including unusual ports, queries and paths. Require HTTPS, default port, one short identifier, no query/fragment/credentials. Checked the service's API reference and FAQ (https://www.is.gd/apishorteningreference.php, https://www.is.gd/faq.php). |
| Paths utility | Failed initial load could not be retried in place. Add explicit reload, clear stale items/folder before requesting new state, and guard folder operations against absent input. |

Verification: 149 reported mock UI checks passed (panel 33, races 19, actions 10, desktop 12, settings 11, paths 12, AI 7, images 12, history 22, QR 5, result 6), plus 5 static checker self-tests. 10 UI pages, 96 matching registered and annotated Rust commands, 109 literal IPC names, 108 statically checked literal argument lists, 384 DOM references. Added Rust regression tests for URL responses and bounded plugin output, not executed. Inspected manifest dependencies and selected image 0.25.10 and Tauri monitor API documentation; DynamicImage encoding provides automatic supported color conversion. Some Windows API documentation requests failed; no complete binding verification claimed. No Rust compiler available; Cargo.lock, resolved vulnerability audit and real Windows acceptance remain pending. No new definite compile blocker found in inspected source; no acceptance criterion closed.

## Clipboard opt-in, explicit deletion and bounded decoding audit — 2026-11-30

Baseline `069974b`; corrected source head `af81531`. No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| Clipboard recording | Queued notifications alone or a change of owner without a new sequence could grant new recording eligibility. Require an observed new sequence, retain eligibility and its generation across retries, and avoid consuming it before successful publication. Record the current sequence at opt-in and exclude that baseline. This reduces retroactive capture; native notification ordering and delayed rendering still need Windows acceptance. |
| History deletion | Automatic retention failure on an open connection could prevent an explicit deletion unrelated to the failing record. Separate the deletion path from retention-enforced reads, while still invalidating queued writes on clear. An unavailable or corrupt database can still refuse deletion; do not report success in that case. |
| Clipboard image previews | Preview and explicit decode paths used different dimension and allocation checks. Share a bounded decoder with separate input/decoded-byte budgets, reject zero dimensions, enforce a 40-million-pixel ceiling before decoding in both paths. |

Verification: 149 reported UI mock checks passed (panel 33, races 19, actions 10, desktop 12, settings 11, paths 12, AI 7, images 12, history 22, QR 5, result 6), plus 5 static checker self-tests. 10 UI pages, 96 matching registered and annotated Rust commands, 109 literal IPC names, 108 statically checked argument lists, 384 DOM references. Independent local Python/SQLite reproduction verified pruning rollback, explicit deletion of an unrelated row and clearing after removing the failing trigger; not a Rust integration test. Added Rust regression tests for notification eligibility, opt-in sequence baseline, deletion after retention failure and decoder bounds; not executed. Confirmed cargo/rustc unavailable in local environment. Native compile, resolved dependency audit and Windows acceptance remain pending. No new definite compile blocker found in inspected source; no acceptance criterion closed.

## History recovery and unknown-sequence privacy audit — 2026-11-30

Baseline `60230bb`; corrected source head `98c92c1`. No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| History UI | A failed inspection retained the previously inspected private content. Clear detail before requesting a new item. |
| History UI | A new full search retained the previous result list while pending. Clear rows, detail and revision before querying. |
| History recovery | A failed manual read at an unchanged database revision could prevent automatic retry. Invalidate the revision on a failed data read so polling retries. |
| History opt-in | A zero/unavailable Windows clipboard sequence at enable time could not establish a baseline. Conservatively skip the first known sequence; protect baseline initialization against concurrent toggles and publish the new generation before enabling. This may intentionally omit the first copy after an unavailable sequence. |
| Clipboard images | Explicit image reading did not detect owner changes with an unchanged sequence. Check owner, sequence, policy and capture generation during and after the read; reject an unavailable sequence. Native clipboard timing remains untested. |

Verification: 153 reported mock UI checks passed (panel 33, races 19, actions 10, desktop 12, settings 11, paths 12, AI 7, images 12, history 26, QR 5, result 6), plus 5 checker self-tests. 10 UI pages, 96 matching registered and annotated Rust commands, 109 literal IPC names, 108 statically checked argument lists, 384 DOM references. Four additional history mock assertions executed successfully; extended existing Rust baseline test for unknown sequence, not executed. Confirmed cargo/rustc unavailable in local environment. Native compilation, resolved dependency audit and Windows acceptance remain pending. No new definite compile blocker found in inspected source; no acceptance criterion closed.

## AI configuration, desktop recovery and action destinations audit — 2026-11-30

Baseline `d51cfb9`; corrected source head `227d65b`. No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| AI configuration | Switching providers silently discarded unsaved endpoint/model edits. Confirm before discarding them; keep the prior provider and edits on cancellation, update the saved baseline after successful persistence. |
| AI results | Editing request inputs or preset retained an answer from a previous request. Invalidate results on input changes. Reject provider output containing NUL, which could not be copied through the native writer. |
| AI and HTTP endpoints | URL parsing accepted ambiguous special-scheme URLs without explicit authority or with backslashes. Reject these before parsing; normal configured HTTPS and loopback HTTP remain supported. |
| Desktop widgets | Failed metrics/countdown reads left old data displayed as current. Show unavailable until a successful poll. Clear speaker dragging state on lost pointer capture, pointer release outside slider and window/control blur. |
| Custom actions | Recheck a local executable after confirmation and require a .json filename for manifest exports. The executable recheck reduces but does not eliminate filesystem races. |

Verification: 162 reported mock UI checks passed (panel 33, races 19, actions 10, desktop 18, settings 11, paths 12, AI 10, images 12, history 26, QR 5, result 6), plus 5 checker self-tests. 10 UI pages, 96 matching registered and annotated Rust commands, 109 literal IPC names, 108 statically checked argument lists, 391 literal DOM references. Nine additional mock assertions executed successfully. Added/extended Rust tests for ambiguous endpoint forms and NUL output, not executed. Confirmed cargo/rustc unavailable locally. Native compilation, resolved dependency audit and Windows acceptance remain pending. No new definite compile blocker found by inspection; no acceptance criterion closed.

## Native clipboard revalidation and media identity audit — 2026-11-30

Baseline `1cc16e3`; corrected source head `fb5cdc0`. No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| Clipboard history | A failed rich read could fall back to earlier lightweight data even if the second privacy check itself had failed. Require a successful revalidation of the same sequence before retaining lightweight data. Intentionally omit a history entry when revalidation fails rather than risk persisting it. Lightweight panel capture remains independent; ordinary unsupported optional formats handled inside a successful read do not prevent text history. Count omitted candidates in diagnostics. |
| Native media identity | Missing, invalid or oversized source app identity could expose playback actions without a binding to the displayed application. Validate full identity without truncation in the native adapter and request validator; suppress per-session controls when it is unavailable. Generic media-key behavior with no displayed session remains unchanged. |
| Media metadata | Unbounded titles/artists could exceed native IPC budgets or flood the panel. Strip control characters and limit each display label to 512 Unicode scalar values. |

Verification: 165 reported UI mock checks passed (panel 33, races 22, actions 10, desktop 18, settings 11, paths 12, AI 10, images 12, history 26, QR 5, result 6), plus 5 checker self-tests. 10 UI pages, 96 matching registered and annotated Rust commands, 109 literal IPC names, 108 statically checked argument lists, 392 literal DOM references. Three new mock assertions executed successfully; two Rust regression tests added but not executed. Confirmed cargo/rustc unavailable locally. Native compilation, resolved dependency audit and Windows acceptance remain pending. No new definite compile blocker found by inspection; no acceptance criterion closed.

## Image output budget and window lifecycle audit — 2026-11-30

Baseline `6aad38e`; corrected source head `3f41021`. No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| Image encoding | Output buffer growth was not bounded. Reject zero/oversized pixel dimensions and use a writer that rejects writes/seeks beyond a 256 MiB encoded-output limit. The limit is for encoded length, not total process RSS or encoder scratch memory. |
| PDF | Size was checked only after appending a page, excluding the final cross-reference table; JPEG bytes were also duplicated in an intermediate stream. Check object size before writing and enforce the 128 MiB limit on every write, including the trailer. Write JPEG bytes directly from their buffer. |
| File picker lifecycle | A native picker completing after the utility window was destroyed could restore cleared file state. Bind the picker result to the original batch revision and reject late results. |
| Display recovery | A hidden settings window could prevent recovery when no tray or usable panel was available. Retry opening it if it is not visible. Clear frozen keyboard context when a panel is hidden by focus, has invalid work area, or is destroyed. |

Verification: 165 reported UI mock checks passed (panel 33, races 22, actions 10, desktop 18, settings 11, paths 12, AI 10, images 12, history 26, QR 5, result 6), plus 5 checker self-tests. 10 UI pages, 96 matching registered and annotated Rust commands, 109 literal IPC names, 108 statically checked argument lists, 392 literal DOM references. Four Rust regression tests added (bounded writer, empty image, PDF cross-reference offsets, late picker) but not executed. Confirmed locally that node is present and cargo/rustc are absent. Reviewed Tauri configuration and Windows verification script; native compilation, resolved dependency audit and Windows acceptance remain pending. No new definite compile blocker found by inspection; no acceptance criterion closed.

## Lossless text transforms and retention recovery audit — 2026-11-30

Baseline `3bfa264`; corrected source head `c925d80`. No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| JSON transforms | Re-serialization of a parsed Value could alter numeric lexemes, key order and duplicate keys. Validate JSON with arbitrary-precision number support and modify only whitespace outside quoted strings. Formatting and minification preserve the original tokens. |
| Transformation output | Expanded JSON or URL encoding could exceed the native writer's limit; decoded text could include NUL and fail during copy. Use the same 512 KiB copy limit in core and native writer; bound JSON output during formatting and reject oversized/NUL results before returning them. |
| URL classification/opening | General URL validation still accepted ambiguous special-scheme URLs missing explicit authority or using backslashes. Reject these before parsing, consistent with the earlier AI/HTTP action restrictions. |
| Retention UI | Storage availability alone enabled retention controls before the actual policy was known; an initial failed policy read was not retried at unchanged revision. Keep destructive settings disabled until loaded; retry independently of data revision, without overwriting ordinary unsaved edits. |
| Retention save recovery | A save that persisted settings but failed cleanup could leave displayed limits uncertain. Reload the persisted policy on error, keep the original error visible, and invalidate history revision. |

Verification: 171 reported UI mock checks passed (panel 33, races 22, actions 10, desktop 18, settings 11, paths 12, AI 10, images 12, history 32, QR 5, result 6), plus 5 checker self-tests. 10 UI pages, 96 matching registered and annotated Rust commands, 109 literal IPC names, 108 statically checked argument lists, 393 literal DOM references. Six new mock assertions executed successfully; three Rust regression tests added but not executed. Locally node v22.16.0 available; cargo/rustc unavailable. The serde_json feature change is not compiled or dependency-resolved yet. Native compilation and Windows acceptance remain pending. No new definite compile blocker found by inspection; no acceptance criterion closed.

## Plugin deadlines, text responses and AI editor audit — 2026-11-30

Baseline `f874851`; corrected source head `890cf67`. No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| Plugin RPC | A failed stdin writer was not noticed until process exit or timeout. Observe completed writer errors during supervision and terminate the job immediately. Check the deadline before accepting child completion and after pipe cleanup. |
| Plugin text | Reject embedded NUL in a JSON-RPC text result before returning it to the clipboard-oriented UI. |
| HTTP actions | Reject invalid UTF-8 rather than silently replacing bytes; reject embedded NUL. The action result window supports text, not binary responses. |
| URL decode | Reject incomplete and non-hex percent escapes rather than silently preserving malformed input. |
| AI editor | Clear typed keys on endpoint changes; include unsaved keys in provider-switch confirmation. Disable result copying until a nonblank result exists and whenever inputs invalidate it. |

Verification: 174 reported mock checks (panel 33, races 22, actions 10, desktop 18, settings 11, paths 12, AI 13, images 12, history 32, QR 5, result 6), 5 checker self-tests. 10 UI pages, 96 matching definitions and registered Rust commands, 109 literal IPC names, 108 statically checked argument lists, 399 literal DOM references. Three new mock assertions executed successfully; three new Rust tests and additional URL regression cases written but not executed. Node v22.16.0 available; cargo/rustc unavailable in local environment. Native dependency resolution, compilation and Windows acceptance remain pending. No new definite compile blocker found by inspection. No acceptance criterion closed.


## Explorer deadlines, utility state, clipboard Unicode and launcher transactions — 2026-11-30

Baseline `52b4bbb`; corrected source head `c8482e4` (intermediate commits `8ad3383`, `fdb0cdb`, `206404e`). No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| Explorer | Handle output-reader thread creation failure, observe oversized output or read errors before child completion, stop the job on failure, and reject results received after the five-second query deadline. |
| Images and OCR | Revalidate image batch after the output directory picker; a window closed during the picker must not initiate an obsolete write. Reject NUL-containing OCR results per image without discarding successful images. |
| Diagnostics | Serialize refresh/copy and clear stale report on read failure; keep recovery available. |
| Launcher | Provide explicit reload after a failed read, remove obsolete rows and disable saving until loaded. Reject missing IDs and out-of-range moves under the settings writer lock, without persisting a partial mutation; refresh the list on mutation failure and preserve the error. |
| Custom actions | Reject literal or percent-encoded dot segments in URL action paths, including after placeholder substitution; arbitrary text can be passed as a query parameter. Keep fixed origin validation. Prevent saving while an action draft or manifest approval is unresolved, require confirmation before replacing a draft, and provide a clear-draft control. |
| Paths and display lifecycle | Revalidate the actual directory before opening, revealing or launching a terminal. Clear retained keyboard target and focusability when panel positioning or recovery hiding fails. |
| Clipboard | Strict UTF-16 validation rejects unpaired surrogates instead of silently substituting text. Discard invalid text or file-drop parts independently, retaining valid other formats and the explicit image-availability indicator. |

Verification at source head: all ten UI pages, 109 literal IPC names, 414 literal DOM references, 96 registered handlers; the backend source contract checked 96 matching definitions and 108 literal argument lists (one nonliteral list). 188 reported UI mock checks passed (panel 33, races 22, actions 16, desktop 23, settings 14, paths 12, AI 13, images 12, history 32, QR 5, result 6), plus 5 checker self-tests. 14 additional mock checks versus the prior 174 checkpoint. Rust regression tests written for OCR, URL segments, parent-directory handling, malformed UTF-16, rejected settings transaction and stale launcher moves; not executed. No Cargo/rustc available in the local environment, no native build or resolved dependency audit. Repository tree contains no Actions workflow and no Cargo.lock at this source head. Source inspection is not Windows acceptance; issue #1 remains open and no acceptance checkbox has been changed. Complete cross-platform trait extraction remains outstanding; Linux/macOS runtime adapters, registry signing and release packaging are later roadmap items.


## Selection consistency, history failure recovery, native startup and OCR deadlines — 2026-11-30

Baseline `f9ec57c`, corrected source head `3215eb7` (intermediate `cf22520`, `7fcda16`). No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| UI Automation selection | An equal range does not imply identical text. Recheck the new range's enclosing element and content, then verify the focused element again. A changed or invalid selection is discarded. This is still a sampled context, not an atomic snapshot of an external application. |
| Clipboard history UI | Revision/availability/status IPC failures could leave old private history rows and detail visible. Invalidate rows on failure, retry at the same revision, block new opt-in while state is unknown, but retain an already-known opt-out. Capture-status lookup is independent of the history storage lookup. |
| Native media | An arbitrary GetCurrentSession error previously allowed fallback to global media keys. Only permit fallback for the projected null session (windows-core 0.62.2 Type::from_abi returns Error::empty for a null interface) when no displayed session was bound to the action. Other broker errors surface to the UI. Native behavior still requires Windows acceptance. |
| Startup | A transient error enumerating displays during setup could abort the application. Keep tray/settings recovery and periodic reconciliation alive. |
| Metrics | An uninitialized sample could show 0% CPU and 0/0 RAM. Establish a CPU sampling baseline and publish only finite, consistent metrics with nonzero total memory; diagnostics report absence as null. |
| OCR and IPC | The previous 90-second check only prevented starting the next image and could allow another full 30-second request after 89 seconds. Pass the remaining batch budget, include worker startup time in the request budget, reject late results, and cancel native OCR when the image utility is closed. Native process startup, filesystem calls and bounded cleanup may still add time; do not claim a hard realtime guarantee. |

Verification: all ten UI pages, 109 literal IPC names, 418 literal DOM references, 96 matching command definitions and 108 literal IPC argument lists (one nonliteral list). 194 reported mock UI checks passed (panel 33, races 22, actions 16, desktop 23, settings 14, paths 12, AI 13, images 12, history 38, QR 5, result 6), plus five checker self-tests. Six new mock checks passed. Four additional Rust regression tests written (selection text, metrics sampling, OCR remaining budget, expired/cancelled OCR); not executed. The final OCR/IPC changes do not modify UI command signatures. No Cargo/rustc installed in local environment. Native compilation, dependency resolution and real Windows acceptance remain pending. No acceptance criterion closed.

API references for review: [windows-core 0.62.2 Type::from_abi](https://docs.rs/crate/windows-core/0.62.2/source/src/type.rs), [Windows media session manager](https://microsoft.github.io/windows-docs-rs/doc/windows/Media/Control/struct.GlobalSystemMediaTransportControlsSessionManager.html).


## Native action dispatch, file utility revision and executable paths — 2026-12-01

Baseline `42c63fa`; corrected source head `049dfab`. No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| Custom action IPC | The webview previously validated the panel fingerprint in a separate call, then supplied the text, paths, app and target token to the action command. The action command now accepts the action key and reviewed context fingerprint only, derives input from a fresh native context, checks visibility and action membership, and revalidates before queued blocking execution. The fingerprint is not an authorization secret; external selection and focus are sampled, not atomic. |
| Image utility publication | Explorer, clipboard-image and context-image requests could finish after the utility had closed and replace the cleared input. All three now use the revision captured before blocking work, reject stale publication and clear the batch on utility-show failure. |
| Selected paths | The path utility had no revision or protection against a late filesystem read, closure or replacement of its input. Versioned publication and post-read validation reject old snapshots; the UI validates its reviewed token before acting, clears stale paths on failure and permits reload. This protects the reviewed list, not an atomic filesystem transaction. |
| Executable launch | A local executable target alone does not prove that the original parent is local (reparse points can lead elsewhere and back). Custom programs, RPC processes, pinned apps and configured browsers validate the executable, canonical target extension and actual working directory before launch. The filesystem policy remains best-effort, not a sandbox or TOCTOU-proof guarantee. |

Verification on source head `049dfab`: all ten UI pages, 199 reported mock UI checks (panel 34, races 22, actions 16, history 38, paths 16, files 12, desktop 23, settings 14, AI 13, QR 5, result 6) and five checker self-tests passed. 110 literal IPC references, 418 DOM references, 97 registered Rust command definitions and 109 literal argument lists (one nonliteral list) matched. Four Rust regression tests added, including one Unix-only symlink test; not executed because this local Linux environment has Node but no Cargo/rustc. The Windows API signatures for endpoint mute, null session projection and UI Automation ranges were also inspected against library documentation. Native compilation, dependency resolution, real Windows acceptance and reproducible Cargo.lock remain pending. No acceptance criterion closed.

References: [windows 0.62.2 IAudioEndpointVolume](https://microsoft.github.io/windows-docs-rs/doc/windows/Win32/Media/Audio/Endpoints/struct.IAudioEndpointVolume.html), [windows-core Type](https://docs.rs/crate/windows-core/0.62.2/source/src/type.rs), [uiautomation UITextRange](https://docs.rs/uiautomation/0.25.1/uiautomation/patterns/struct.UITextRange.html).


## Clipboard versioning, delayed privacy markers, AppBar notifications and settings — 2026-12-01

Baseline `8b8bcb7`; corrected source head `8e092f7` (intermediate `a59b36d`, `70a710b`). No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| Clipboard sequence unavailable | Equality of two missing sequence numbers was previously sufficient to publish or display a capture. Require a known, nonzero matching sequence; clear the current snapshot and recording eligibility while access is unavailable, establish a new baseline on recovery, and avoid repeatedly starting workers without a known version. |
| Clipboard observation race | The owner/sequence could change between the observation that created a recording ticket and the start of the worker call. Recheck both against the observation before reading and repeat observation when changed. Delayed rendering may still legitimately advance the sequence during a read. |
| Delayed clipboard privacy | Recheck privacy indicators after native format retrieval, before releasing the clipboard lock; reject unavailable sequence/changed owner. If a rich read discovers a private or invalid matching snapshot after the lightweight preview was published, revoke the preview as well as history eligibility. This remains a sampled, best-effort native capture, not an atomic authorization protocol. |
| AppBar | A position/topology notification delivered reentrantly during shell positioning could be overwritten by the clean entry at publication. Preserve the dirty flag and reject invalidated registrations; the subsequent reconciliation can refresh geometry. |
| Settings/capture | Every general settings save used to invalidate clipboard and selection generations, including appearance-only changes. Only transition the recording epoch and refresh capture when the exclusion list actually changes; stale settings editor tokens are still rejected under the writer lock. |
| Settings reload | An unsuccessful explicit reload could leave the old editable state and token active. Invalidate the editor state before reloading; keep save disabled after a failed or incomplete reload, allow retry, and leave diagnostics accessible. |

Verification on source head `8e092f7`: 202 reported mock UI checks (panel 34, races 22, actions 16, history 38, paths 16, files 12, desktop 23, settings 17, AI 13, QR 5, result 6) and five checker self-tests passed. 110 literal IPC references, 419 DOM references, 97 registered Rust command definitions and 109 literal argument lists (one nonliteral list) matched. Four Rust regression tests added: unknown sequence, late privacy revocation, reentrant AppBar notification and non-policy settings transition. Rust tests were written, not executed; local environment has no Cargo/rustc and no Windows. Native behavior, compilation, dependency resolution, Cargo.lock and acceptance remain unverified. No acceptance criterion closed.

References: [GetClipboardSequenceNumber](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getclipboardsequencenumber), [Clipboard Operations](https://learn.microsoft.com/en-us/windows/win32/dataxchg/clipboard-operations), [ABN_POSCHANGED](https://learn.microsoft.com/en-us/windows/win32/shell/abn-poschanged), [ABM_SETPOS](https://learn.microsoft.com/en-us/windows/win32/shell/abm-setpos).


## Oversized history records and window lifecycle recovery — 2026-12-01

Baseline `9d9055a`; corrected source head `fb29227` (intermediate `efe558d`, `1ba3f4c`). No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| History storage budget | A bundle at the 8 MiB raw payload limit exceeds the minimum 8 MiB storage budget after serialization. The cumulative SQL prune could remove the oversized newest row and all older unrelated records. Reject over-budget serialized records before inserting; during policy changes remove individually oversized rows before applying the item-count and cumulative-byte limits. |
| Utility lifecycle | Failed placement/reload could leave partially initialized or obsolete utility windows around. Hide and destroy failed newly created/reloaded windows; preserve existing non-reloaded editors to avoid losing drafts. |
| Private utility state | An unsuccessful AI, QR or custom-action result window open could retain unpublished content in shared state. Clear the corresponding payload on failure. |
| Display and tray recovery | Last-window closure without a tray could terminate the app before the display reconciler recovered. Prevent implicit last-window exit; explicit quit is unchanged. Retry recovery settings when enumeration fails or returns empty, and throttle recovery creation attempts to five seconds. |

Verification: independently reproduced the history prune defect in local SQLite using the previous count and cumulative-byte deletion statements; with an older valid row and an oversized newest row, both were deleted. With the new individual-size deletion first, the valid older row survived. All 202 reported mock UI checks and five checker self-tests passed on `fb29227`. All ten UI pages, 110 literal IPC references, 419 DOM references, 97 registered Rust handlers and 109 literal IPC argument lists (one nonliteral list) matched. Three Rust regression tests added (two storage-budget cases and failed-window cleanup policy). Rust tests not executed: Cargo/rustc and Windows unavailable locally. Real native window creation/destruction, focus, tray recovery and compilation remain unverified. No acceptance criterion closed.


## Initial retention recovery, media identity and polling isolation — 2026-12-01

Baseline `a1ef687`; corrected source head `25c76a2` (intermediate `c826f54`). No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| History initial retention failure | Opening an existing database included retention pruning before the connection could be retained. Thus explicit deletion could be blocked by a failed automatic cleanup even if the requested row could be deleted. Separate connection/schema initialization from retention; retain the connection and unapplied policy after a pruning failure. Explicit deletion can bypass pruning on first access, while all ordinary reads still require successful retention. Legacy migration remains required. |
| Media session identity | A generic media button rendered without an identified session could silently dispatch to a newly discovered session. Require exact expected application identity for targeted native actions; allow the generic media-key fallback only if the broker reports no current session. Native session identity remains application-level, not a proof of an atomic session transition. |
| Desktop status | Failed background metrics/countdown polls could overwrite an unrelated successful or failed user action's status and leave that stale error after recovery. Keep polling errors in the dedicated widget text. |
| Clipboard diagnostics | History writer failures (including an oversized record or database failure) previously only logged an error, without incrementing the dropped-history counter. Count failed writes as well as failed captures and queue overflow. |

Independent local SQLite check reproduced the conditional deletion-trigger failure and confirmed direct deletion of another row (15 to 14), continued automatic-prune failure until the trigger was removed, and final successful pruning to 10. This checks SQL behavior and is not execution of the Rust integration test. All 204 reported mock UI checks (panel 34, races 22, actions 16, history 38, paths 16, files 12, desktop 25, settings 17, AI 13, QR 5, result 6) and five checker self-tests passed on `25c76a2`. 110 literal IPC references, 417 DOM references, 97 registered Rust handlers and 109 literal argument lists (one nonliteral list) matched. Two new Rust regression tests added (initial retention recovery and media session matching), not executed: local environment has no Cargo/rustc or Windows. Checked Tauri WebviewWindowBuilder documentation for synchronous Windows creation deadlock risk; inspected utility call sites are asynchronous or blocking-worker paths. Selected windows-sys imports checked against library documentation. No native build or acceptance criterion verified; Cargo.lock remains pending.

References: [Tauri WebviewWindowBuilder](https://docs.rs/tauri/latest/tauri/webview/struct.WebviewWindowBuilder.html), [windows-sys FileSystem](https://docs.rs/windows-sys/latest/windows_sys/Win32/Storage/FileSystem/index.html), [windows-sys WindowsProgramming](https://docs.rs/windows-sys/latest/windows_sys/Win32/System/WindowsProgramming/index.html), [windows-sys WindowsAndMessaging](https://docs.rs/windows-sys/latest/windows_sys/Win32/UI/WindowsAndMessaging/index.html).


## Legacy history erasure, document target validation and extension reload — 2026-12-01

Baseline `b03c25b`; corrected source head `4761fd9` (intermediate `2d52c55`). No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| History full erasure | Explicit full clear still depended on successful legacy migration, which could fail on invalid UTF-8 in the old table. Separate schema connection from migration and erase both history schemas in one transaction without decoding legacy records. Clearing an absent database does not create one; invalidate outstanding recording generations. |
| Document launch | The original extension alone did not constrain a document alias's canonical target. Require allowed extensions on both, revalidate the canonical target after native confirmation, and omit the document action for rejected aliases in the selected-path view. This is best-effort filesystem validation, not a TOCTOU-proof lock. |
| Context classification | Stripping outer quotes for Explorer paths also stripped them before JSON container classification, so quoted strings such as `"[]"` became JSON arrays. Restrict unquoting to the path test and preserve the original JSON input. |
| Extension editor | Failed explicit reload left the old token and editable action/plugin list active. Invalidate the editor state before reloading; keep it disabled until the current configuration is fetched successfully. |

Independent local SQLite reproduction confirmed that reading invalid UTF-8 legacy text fails, whereas the new transaction deletes current rows and drops the legacy table successfully. This was a SQL behavior check, not execution of Rust tests. All 207 reported mock UI checks (panel 34, races 22, actions 19, history 38, paths 16, files 12, desktop 25, settings 17, AI 13, QR 5, result 6) and five checker self-tests passed on `4761fd9`. 110 literal IPC references, 417 DOM references, 97 registered Rust handlers and 109 literal argument lists (one nonliteral list) matched. Five Rust regression tests added, including one Unix-only symlink case; not executed. Local environment confirmed Node available, Cargo/rustc and Windows unavailable. Reviewed Tauri monitor and webview APIs and Windows drive constants against library documentation. Native compilation, Cargo.lock, real Windows behavior and acceptance remain unverified. No acceptance criterion closed.

References: [Tauri Monitor](https://docs.rs/tauri/latest/tauri/window/struct.Monitor.html), [Tauri WebviewWindow](https://docs.rs/tauri/latest/tauri/webview/struct.WebviewWindow.html), [WindowsProgramming constants](https://docs.rs/windows-sys/latest/windows_sys/Win32/System/WindowsProgramming/index.html).


## Frozen focus, obsolete panel lifecycle and image cancellation — 2026-12-01

Baseline `9475e65`; corrected source head `7244644` (intermediate `6225a4d`, `936e44e`). No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| Frozen selection | A switch from a keyboard-focused panel to another OpenSill window could leave both external foreground samples empty while the old HWND/PID remained valid. Recheck actual panel focus and exact retained slot before publishing the frozen context. |
| Obsolete panels | A disconnected/disabled panel could remain alive if native destruction failed. Clear keyboard context, disable focus and hide before destruction; only panels currently marked successfully visible in the display inventory and actually visible may expose contextual data or authorize target-sensitive actions. Filter keyboard-focus candidates accordingly and recheck shutdown before asynchronous creation. |
| Image conversion | Closing the image window during decode, encode or temporary-file flush previously did not invalidate later output writes. Check the batch revision before each image/page and immediately before publishing a temporary file. Completed files remain intact, and uncommitted temporary files are dropped. Native encoding already in progress is not forcibly interrupted; the final check and rename are not an atomic transaction with window closure. |
| Panel UI | Blur invalidated the fingerprint but retained the previous selection preview/actions until the next successful poll, which could be deferred by busy state or an outstanding IPC. Clear them synchronously and invalidate the pending response. Re-render from the next successful context poll. |

Verification on source head `7244644`: all 211 reported mock UI checks (panel 34, races 26, actions 19, history 38, paths 16, files 12, desktop 25, settings 17, AI 13, QR 5, result 6) and five checker self-tests passed. 110 literal IPC references, 418 DOM references, 97 registered Rust handlers and 109 literal argument lists (one nonliteral list) matched. Four added mock checks cover selection display, immediate blur clearing, rejection of a late pre-blur response and recovery. Three Rust regression tests written (frozen slot, visible inventory, cancelled temporary-file publication), not executed. Local toolchain probe found Node but no Cargo/rustc; host is Linux. Native focus/visibility ordering, image output cancellation, dependency resolution, compilation and Cargo.lock remain unverified. Context and filesystem checks are sampled, not atomic guarantees. No acceptance criterion closed.


## Native allocation padding, action dispatch and recording baseline recovery — 2026-12-01

Baseline `d50f9b4`; corrected source head `4a20774` (intermediate `ca98ca2`). No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| Clipboard writer | GlobalAlloc may allocate a larger movable block than requested. The previous writer initialized only the payload, leaving any allocation padding unspecified before transfer to Windows. Allocate with GMEM_ZEROINIT and explicitly zero the trailing bytes according to GlobalSize; preserve existing RAII ownership and failure handling. A Windows-only test checks the actual production allocator with several payload lengths. This addresses an exposure risk; actual leakage was not reproduced. |
| Panel action dispatch | A native context-validation reply could arrive after blur cleared the rendered context, allowing the already captured action closure to execute. Check the displayed stamp and document visibility before and after the validation request; reject obsolete closures. This does not make the separate native action IPC atomic with context validation. |
| Media state | Rejected session controls or a missing current session could leave stale capability/title data cached until the periodic poll. Refresh the snapshot after a refusal and clear it when the worker reports no session, without holding the shared snapshot lock across native IPC. |
| History opt-in baseline | If the clipboard sequence was unavailable at opt-in, an ineligible first known observation did not establish the baseline, so the subsequent genuine copy was unnecessarily skipped. Pass all known observations to the recording-ticket decision; only independently eligible new copies may receive a ticket. Missing baseline acquisition remains conservative under contention. |
| AI key storage | A failed credential-store operation discarded the typed password before it could be retried. Keep the masked input on failure; clear after successful storage. The existing provider-switch/endpoint-change clearing rules remain unchanged. |

Verification on source head `4a20774`: all 217 reported mock UI checks (panel 34, races 29, actions 19, history 38, paths 16, files 12, desktop 25, settings 17, AI 16, QR 5, result 6) and five checker self-tests passed. 110 literal IPC references, 418 DOM references, 97 registered Rust handlers and 109 literal argument lists (one nonliteral list) matched. Six new mock checks cover delayed context validation after blur, fresh action recovery, failed credential storage/retry and endpoint binding. Two new Rust regression tests written (native allocation padding, history baseline); not executed. Searched all 33 desktop Rust modules for remaining recording_ticket calls; the single production call and test calls use the new signature. Confirmed GlobalAlloc/GlobalSize behavior in Microsoft documentation and null-interface projection in windows-core 0.62.2 source. Local environment has Node but no Cargo/rustc and is Linux. Native compilation, dependency resolution, real Windows acceptance and Cargo.lock remain unverified. No acceptance criterion closed.

References: [GlobalAlloc](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-globalalloc), [GlobalSize](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-globalsize), [windows-core 0.62.2 Type source](https://docs.rs/crate/windows-core/0.62.2/source/src/type.rs).


## Monitor inventory and history retention failure recovery — 2026-12-01

Baseline `24b3c4e`; corrected source head `64b150e` (intermediate `1e2fdd7`). No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| Display inventory | A failed or empty monitor enumeration previously left old inventory entries marked usable/focused. Revoke contextual authorization and clear retained keyboard context while preserving known display identities for settings and retaining native windows for recovery. A successful reconciliation restores current inventory. Native visibility changes remain best-effort. |
| History retention UI | While applying retention limits, the previous rows and inspected private detail remained visible even if cleanup failed. Invalidate rows, detail and revision immediately before submitting the retention mutation. Repopulate only from a successful read. |
| Failed expiration maintenance | A failed periodic cleanup previously left the revision unchanged, allowing revision-based readers to continue displaying their old snapshot. Publish revision invalidation on a failed maintenance pass; ordinary successful no-change maintenance remains revision-stable. Backend reads still enforce expiration. |

Independent local SQLite check reproduced a deletion-trigger failure on an expired record and confirmed successful deletion after removing the trigger. This does not execute the Rust integration test. All 221 reported mock UI checks (panel 34, races 29, actions 19, history 42, paths 16, files 12, desktop 25, settings 17, AI 16, QR 5, result 6) and five checker self-tests passed on `64b150e`. 110 literal IPC references, 418 DOM references, 97 registered Rust handlers and 109 literal argument lists (one nonliteral list) matched. Four new mock checks cover inspection, immediate retention invalidation, failed cleanup and recovery. Two Rust regression tests written (invalid monitor inventory, failed expiration maintenance); not executed. Local Linux environment has Node but no Cargo/rustc; probing the Rust distribution server failed at DNS resolution. Native compilation, dependency resolution, Cargo.lock and Windows acceptance remain pending. No acceptance criterion closed.


## Manifest round-trip and built-in action eligibility — 2026-12-01

Baseline `04240d0`; corrected source head `70f16ea`. Reviewed native clipboard allocation, history retention and recording, monitor context, worker IPC, image conversion, settings persistence and the extension/action paths. No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| Manifest round-trip | A schema-valid plugin could be exported above the importer's 128 KiB limit. Share the file size limit, prefer pretty JSON, fall back to compact JSON when necessary, and reject oversized exports before opening the save dialog. |
| Built-in text actions | The planner could advertise transformations beyond the 256 KiB UTF-8 input budget (including non-ASCII text captured from UTF-16), and Copy beyond its own limit. Use the same input constants as the implementation. |
| URL shortening | The raw URL length did not account for UTF-8 percent encoding during URL normalization. Check the normalized length, as the shortener does. |
| Network paths | Forward-slash UNC paths could advertise local-only file actions despite the native local-path policy rejecting them. Suppress these actions for both UNC slash variants. |

Independent Node check of the JSON fixture produced 168310 bytes for the oversized compact manifest and 131070 compact versus 134858 pretty bytes near the 131072-byte limit; the sample Unicode URL normalizes to 2420 bytes. These are independent boundary checks, not Rust test execution. All 221 existing mock UI checks and five checker self-tests passed on `70f16ea`; 97 registered Rust handlers, 110 literal IPC references, 418 DOM references and 109 literal argument lists (one nonliteral list) matched. Four Rust regression tests added, not executed. Local Linux toolchain probe confirmed Node but no Cargo/rustc. Native compilation, dependency resolution, Cargo.lock and Windows acceptance remain unverified. No acceptance criterion closed.


## Migration deduplication and canonical validation consistency — 2026-12-01

Baseline `fb7c34e`; corrected source head `b37e6f1`. Rechecked clipboard formats, capture and writing, selection, native worker IPC, history migration and retention, image processing, local paths, media, monitor recovery, AI, settings, built-in actions and utility UI source. No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| History migration | When legacy and v2 tables coexist, migrating an older matching digest could replace an existing newer record and change its ID. Skip migration insertion when a record with the same digest has an equal or newer timestamp; normal capture deduplication remains unchanged. |
| URL normalization | A raw URL below 32 KiB could normalize beyond 32 KiB due to percent encoding, violating the validator's own size boundary on revalidation. Enforce the same limit on canonical output. |
| File action eligibility | A bare dotfile such as .png was treated as having an image extension by the pure planner, while the native Path::extension check rejects it. Require a nonempty stem before the final dot and reuse the core document/image extension allowlists in the native file adapter. |

Independent local SQLite reproduction: old duplicate replacement changed (id, timestamp) from (1, 1000) to (2, 940); corrected migration guard preserved (1, 1000). Node 22 confirmed Unicode URL normalization to 36020 bytes from 12020 raw UTF-8 bytes, while the smaller fixture normalized to 30020 bytes. Also independently confirmed the previous audit's JSON manifest size figures (168310 oversized, 131070 compact, 134858 pretty, 2420-byte shortener URL). These checks do not execute the Rust implementation. All 221 mock UI checks and five checker self-tests passed on `b37e6f1`. 97 registered Rust handlers, 110 literal IPC references, 418 DOM references and 109 literal argument lists (one nonliteral list) matched. Three Rust regression tests added, not executed. Node is available locally; Cargo/rustc and Windows are unavailable. Native compilation, dependency resolution, Cargo.lock and Windows acceptance remain pending. No acceptance criterion closed.


## Legacy migration memory and validation consistency — 2026-12-01

Baseline `b17c38b`; corrected source head `f5daccf`. Reviewed native worker transport, clipboard read/write and formats, selection, audio, AppBar, foreground, timers, utility placement, history migration, settings and UI test mechanism. No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| Legacy history migration | The migration collected up to 500 legacy texts of up to 256 KiB into a Rust vector (up to 125 MiB of text alone). Collect only selected integer IDs and fetch/encode one payload at a time in the same transaction, preserving chronological insertion order and rollback semantics. This bounds the Rust-side text accumulation, not SQLite's total memory use. |
| Quick launch validation | Settings accepted forward-slash UNC and Unix-rooted executable paths, which the Windows launch adapter rejects. Require a drive-absolute Windows path, a valid extension, and no quote/control characters. Native filesystem/drive validation remains necessary. |
| AI model validation | Stored active and inactive provider profiles could contain model control characters rejected at request time. Share model name validation; an empty model remains a permitted incomplete configuration, not a valid request. |
| Test reporting | Smoke functions returned manually maintained counts; panelSmoke actually executed 49 assertions rather than its declared 34. Count successful assertions as they execute in each of the 11 smoke functions. Strengthen AI credential retry assertion to require exactly two calls before checking their arguments. |

Independent local Python SQLite reproduction verified rollback after a late invalid UTF-8 row (0 migrated rows, 13 legacy rows retained), then correct newest-first order of ten migrated valid records after removing that row. This is a SQL behavior reproduction, not execution of Rust tests. All 236 actual mock assertions passed on `f5daccf` (panel 49, races 29, actions 19, history 42, paths 16, files 12, desktop 25, settings 17, AI 16, QR 5, result 6), plus five checker self-checks. The increase from the previously reported 221 is an accounting correction, not 15 newly added tests. Static contracts: 97 registered Rust handlers, 110 literal command references, 418 DOM references, 109 literal argument lists (one nonliteral list). Three new Rust tests and additional cases in the existing quick-launch validation test were written, not executed. Local toolchain probe confirmed Node available, Cargo/rustc unavailable. Native compilation, dependency resolution, Cargo.lock and Windows acceptance remain pending. No acceptance criterion closed.


## History preview expiry without a revision change — 2026-12-01

Baseline `82eb4fb`; corrected source/test head `8a81cc8` (intermediate `25ed253`). Reviewed settings persistence, media state, local path policy, native verification script/dependency declarations, bounded image processing, plugin transport, history migration/retention, file tools, clipboard writer, panel context, action validation and diagnostics. No CI or Windows runner used.

Finding: local history reads enforce expiration, but the revision-only UI poll could keep showing expired rows and inspected private details until another mutation or hourly maintenance. Store the last successfully loaded retention duration separately from editable controls; expire displayed rows/details on the visible-window poll before awaiting IPC, invalidate the cached revision, revalidate storage, and reject late expired list/detail replies. Preserve the backend's strict less-than cutoff at the exact expiration second. Do not query the database repeatedly for ordinary unexpired unchanged rows. This is UI display invalidation, not a guarantee of immediate physical erasure from SQLite or timer delivery while the webview is suspended.

Eight new mock assertions cover the exact cutoff, expiration with unchanged revision, immediate preview/detail removal, rereading the store, stale list response rejection, fresh data recovery and pending detail expiration. Negative-control test: running the final history smoke against baseline `82eb4fb` failed with "expired private data remained visible before read"; the corrected source passed all 50 history assertions. All 244 actual mock assertions passed on `8a81cc8` (panel 49, races 29, actions 19, history 50, paths 16, files 12, desktop 25, settings 17, AI 16, QR 5, result 6), plus five checker self-checks. Static contracts: 97 registered Rust handlers, 110 literal command references, 418 DOM references, 109 literal argument lists (one nonliteral list). No Rust source changed in this pass. Local toolchain probe confirmed Node available, Cargo/rustc and Windows unavailable. Native compilation, dependency resolution, Cargo.lock and Windows acceptance remain pending; static inspection does not establish their success. No acceptance criterion closed.


## Settings round-trip and deletion acknowledgement recovery — 2026-12-01

Baseline `05967a0`; corrected source/test head `c704a9e`. Reviewed settings and AI persistence, panel state and actions, native worker IPC, shortcut input, monitor lifecycle, utility windows, desktop pins, file tools and history UI. No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| Settings persistence | A valid compact settings file within the 256 KiB read budget could fail every subsequent save when pretty JSON exceeded the budget. Share the read/write limit and fall back to compact serialization before rejecting oversized settings. Keep existing atomic replacement and publication order. |
| History deletion | Removing a row or clearing history retained old previews/detail while waiting for IPC and after a lost acknowledgement. Invalidate the affected row or entire list before dispatch and retry a successful database read even at the same revision. Reject copy/delete actions for unavailable or expired rows. This does not claim that a failed deletion physically erased anything; valid remaining records can reappear after a successful read. |

Verification on `c704a9e`: all 250 actual mock assertions passed (panel 49, races 29, actions 19, history 56, paths 16, files 12, desktop 25, settings 17, AI 16, QR 5, result 6), plus five checker self-checks. The new history regression failed against baseline `05967a0` with "pending deletion exposed stale detail" and passed on corrected code. Six new mock assertions cover pending deletion/clear, acknowledgement loss, and same-revision recovery. Static contracts: 97 registered Rust handlers, 110 literal command references, 418 DOM references, 109 literal argument lists (one nonliteral list). One Rust regression test written for compact settings load/save and oversized-save rejection without persistence or revision changes; not executed. Local Linux toolchain probe found Node but no Cargo/rustc. Native compilation, dependency resolution, Cargo.lock and Windows acceptance remain pending. No acceptance criterion closed.


## Monitor-aware launch and command approval — 2026-12-01

Baseline `e178128`; source/test head `7e5cea3`. No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| Monitor-aware process launch | Direct process actions previously relied on OS default placement. Resolve the invoking monitor at execution, use its physical work area and pass STARTF_USEPOSITION to CreateProcessW. PowerShell uses a new console; arguments are preserved via explicit UTF-16 quoting, with no shell or inherited handles. GUI fallback checks the live process handle and PID, unique ordinary visible window and stable geometry, aborts on subsequent input or topology change, and attempts a non-activating move without resizing. At most four workers and two seconds of polling per worker. No guarantee for existing instances, delegated launches, default shell associations or console hosts; candidate identification is heuristic and Win32 checks and moves are not atomic. |
| Approval | Shared planner/native validation refuses hidden/reordering characters and standalone CR in reviewable command text. Preserve permitted Unicode and CRLF; do not silently rewrite commands. Native confirmation and custom executable arguments are checked too. |
| Developer actions | Add optional explain/review presets for plain source text and JSON, using the existing AI utility without automatic network requests. |

Verification: 253 actual mock assertions passed (panel 52, races 29, actions 19, history 56, paths 16, files 12, desktop 25, settings 17, AI 16, QR 5, result 6), plus five checker self-checks. Static contracts: 97 registered Rust handlers, 110 literal command references, 418 DOM references, 109 literal argument lists (one nonliteral list). Seven new Rust regression tests written but not executed. Native toolchain absent in this environment; Windows build, dependency resolution, Cargo.lock, mixed-DPI placement, real app integrations and performance remain pending. No acceptance criterion closed.


## Optional shortening, selected paths and guarded clipboard output — 2026-12-01

Baseline `1320899`; source/test head `db12e1d`. No CI or Windows runner used.

| Area | Finding and correction |
|---|---|
| Link services | A fixed is.gd action could not be disabled independently from other link tools. Added persistent disabled/is.gd/v.gd provider selection, preserved the legacy default, bound the shown provider to the native request and rechecked the preference after consent. Only allow the selected HTTPS origin in responses; no redirects, bounded network time and response size. API references: https://is.gd/apishorteningreference.php and https://v.gd/apishorteningreference.php. |
| Selected paths | File-extension triggers recognized selected path text but `{file}` expansion failed without a native file list. Share effective path normalization between matching and dispatch; explicit file lists take precedence; hide impossible single-path actions. Fixed PowerShell rules use the terminal review policy. |
| Settings | Added native executable/folder pickers, busy guards against save/reload during selection, and local validation of changed paths before persistence. Unchanged paths can be disconnected without blocking unrelated settings edits. |
| Clipboard output | Slow transformations and network shortening could overwrite an item copied after the action started. Validation returns a native clipboard version (sequence and owner); the writer compares it again while holding the clipboard open, immediately before EmptyClipboard. A refused or uncertain write opens the result utility for explicit copy; custom Copy templates use the same guard. Windows can defer sequence increments during delayed rendering (https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getclipboardsequencenumber); owner comparison helps but is not a proof against every same-owner delayed update. Shared result utility contention can reject publication; native behavior still requires stress testing. |
| Launch placement | A coordinate alone could refer to a replacement monitor after reconfiguration. Snapshot native handle/device/bounds/work area before process creation and cancel fallback if any of them change. The final Win32 move is still best-effort, not atomic. |

Verification: 272 actual mock assertions passed (panel 62, races 29, actions 19, history 56, paths 16, files 12, desktop 25, settings 26, AI 16, QR 5, result 6), plus five checker self-checks. Static contracts: 99 annotated and registered Rust handlers, 111 literal command references, 428 DOM references, 110 literal argument lists (one nonliteral list). Negative controls: final panel smoke against `9156ec3` failed with `shortening result lost its clipboard baseline`; final settings smoke against pre-picker JS at `b4f703f` (with updated HTML) failed with `picker did not serialize editor changes`. Both pass on final source. Twelve Rust test functions written, including replacement/expansion of one previous shortener response test; they were not run. Local probe found Node but no Cargo/rustc, and direct GitHub clone DNS failed; source edits were committed through the connected GitHub API. Native compilation, Cargo.lock, dependency resolution and real Windows acceptance remain pending. No acceptance criterion closed.


## Utility workflows and result identity — 2026-12-01

Baseline `09bb3972b665464ea0540b8dce3c6d4a2fc91073`, source/test head `4b0e2f32463024272c3ff52948fc38e1dfdf535f`. No workflow creation, Actions execution, native runner or dependency installation.

| Area | Finding and source correction |
|---|---|
| Shared results | A textarea may normalize line endings and an earlier webview reply can refer to an obsolete result. Native revision tokens and a shared lease gate exact-text copy; if a result changes, reload it for review without automatically copying the replacement. |
| Shell associations | Default browser, directory and approved document launch paths previously lacked a native destination hint. Use ShellExecuteExW with SEE_MASK_HMONITOR when available, revalidate local targets, and keep association semantics. Two bounded STA worker slots and a 15-second reply timeout avoid indefinitely blocking the caller; a hung shell handler can still complete after a timeout, so report uncertainty rather than automatically retry. Handlers may ignore placement; do not move existing browser/document windows. Quick-launch terminal respects configured working directory or home. |
| Custom actions | Add path/image presence and selection/clipboard source predicates, include these facts in matching/cache and native dispatch, expose builder controls and document schema-1 compatibility. Image presence is only a predicate, not access to raw image bytes. |
| Desktop and AI | Expose reviewed typed commands and a direct AI settings entry even with capture disabled. Existing AI drafts are preserved when focusing the editor, and replacing an existing draft requires native confirmation. Reject stale asynchronous AI replies and disable stale provider settings after reload failure. Preserve exact response text instead of copying textarea-normalized text. |
| Image processing | Previously conversion always requested resize. Keep dimensions by default, allow explicit resize, and only expose JPEG/PDF quality where it is meaningful. Add revision-checked up/down/remove batch edits for deterministic PDF ordering and reveal successful outputs. Removal does not delete original files. Report saved outputs even when a batch is partially cancelled. |
| OCR | Bind results to both batch revision and OCR generation, copy the exact stored native result under the utility lease, and invalidate old results after new input, reordering/removal, new OCR or closure. Recover or clear selection on failed picker acknowledgement. |

Verification: 309 actual mock assertions passed (panel 62, races 29, actions 25, history 56, paths 16, files 23, desktop 31, settings 27, AI 22, QR 5, result 13), plus five checker self-checks. Static contracts: 103 annotated/registered Rust handlers, 116 literal command references, 466 DOM references, 115 literal argument lists (one nonliteral list). Negative controls using final tests and baseline JS failed for shared result identity, desktop command busy guard, opt-in resize, exact AI CRLF copy, direct AI settings entry, and missing new trigger control wiring. Final source passed the same suites. Thirteen new Rust test functions written (result 2, shell 2, trigger/cache 4, image/OCR 3, batch editing 2), not executed. Node is available locally, Cargo/rustc are absent, and direct GitHub clone still fails DNS. Source changes committed through connected GitHub API. No native build, real WebView2/Windows behavior, Cargo.lock regeneration, dependency resolution, mixed-DPI or clipboard manager stress testing claimed. Acceptance criteria unchanged and not closed.


## Startup privacy, OCR languages and native review — 2026-12-01

Baseline `47e958a946d725c67e5efbc92786c5590831a282`, source/test head `ba827c68a73670ab75f480ecc9ccb72ef76c9949`.

| Area | Finding and source correction |
|---|---|
| Explorer reveal | Replace Explorer /select command-line parsing with SHParseDisplayName and SHOpenFolderAndSelectItems (cidl=0). This selects the exact existing local item without interpreting commas/spaces as arguments. Run in the bounded STA association worker and release PIDLs. The API does not expose a target-monitor argument; Explorer determines placement. See https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-shopenfolderandselectitems. |
| Capture | Session-only pause previously resumed after restarting. Add independent startup capture settings, preserve legacy defaults, initialize before capture workers start, and expose selection pause through the tray. Startup settings take effect next launch, not silently during the current session. History remains session opt-in. |
| OCR | Enumerate installed recognizers and let users choose a language per batch; validate tags before native dispatch and check support inside the worker. Preserve chosen language on temporary enumeration failure, show a notice and reset to Windows preference when a chosen language disappears. Language changes invalidate old visible OCR output. No downloading or remote OCR. |
| Displays | Include physical origins/work rectangles and focus in monitor profile labels and anonymous diagnostics. On failed/empty topology enumeration, invalidate context, hide but retain panel windows, clear auto-hide expansion and release AppBar reservations. Mark reservation fallback on missing HWND. Preserve logical utility size before moving across DPI boundaries and reject invalid work areas. |
| Files/commands | Return the canonical local path that actually passed validation; validate resolved document targets and executable/working-directory paths. Include resolved paths in native confirmations, recheck after approval and immediately before plugin/process dispatch. This detects changed aliases, not replacement of contents at the same path or every filesystem race. |
| AI and native consent | Limit native approval text to 3000 UTF-16 units and 32 lines; reject rather than truncate. Apply canonical endpoint length limit after normalization (including provider suffix). Serialize AI credential and provider edits with the existing utility lease and restrict them to the AI editor. |

Verification: 319 mock UI assertions passed (panel 62, races 29, actions 25, history 56, paths 16, files 29, desktop 31, settings 31, AI 22, QR 5, result 13), five checker self-checks, 104 annotated/registered Rust handlers, 117 literal command references, 475 DOM references, 116 literal argument lists (one nonliteral list). Negative controls using final tests and baseline settings/files JS failed for missing physical monitor topology and missing OCR language enumeration. Twelve new Rust test functions written (reveal 1, startup 3, OCR 3, DPI 1, path identity 2, native preview 1, AI endpoint 1), not executed. Local environment still has Node but no Cargo/rustc and GitHub DNS fails for direct clone; commits performed through connected GitHub API. Windows-rs binding names were inspected, but this is not a native compilation. No CI, runner, dependency installation or acceptance checkbox closure. Native shell placement, mixed DPI, actual OCR packs, clipboard coexistence and native build remain to be tested.


## Endpoint identity, clipboard representations, auto-hide and cancellation — 2026-12-01

Baseline `3b607ea0750a18a9d5c8b22c56fdadae8ff431d3`, source/test head `87f5518a030835da6f21e02251af883e7f6da72a`.

| Area | Finding and source correction |
|---|---|
| Audio | A default-device change between display and click could mutate the wrong microphone or speaker. Carry a SHA-256 endpoint identity through the worker and UI, reject mismatched identities and recheck the default endpoint before mutation. The generic system media-key fallback is not endpoint-bound. |
| Clipboard history | Restoring all formats was the only copy choice. Expose exact original, plain-text and file-path-text representations; derive them from the native bundle, not previews or rendered markup. Hide native history previews explicitly and reject obsolete controls. |
| Auto-hide | A collapsed strip could retain contextual IPC access and stale UI controls. Distinguish reachability from interactivity, omit context and widget data while collapsed, invalidate old closures, and expand before keyboard focus with a bounded reveal grace period. Reject disabled-profile access before native reconciliation. |
| Cancellation | Bind cancel requests to an individual image/OCR operation rather than a global flag; keep cancellation independent of the utility lease. Check cancellation between pages, files and OCR requests, discard in-flight OCR results after cancellation, retain finished OCR/results and committed individual files. Never publish an incomplete PDF. Cancellation is cooperative; a running codec or open native folder picker cannot be forcibly interrupted. |
| Output directory | Resolve the approved local output directory before creating staging files and recheck both the selected alias and resolved target before publication. This reduces retargeted-alias and cleanup hazards, but is not an atomic filesystem authorization guarantee and cannot rule out every same-path replacement or race. |

Verification at source/test head: 338 mock UI assertions passed (panel 62, races 35, desktop 32, paths 16, AI 22, actions 25, history 62, settings 31, files 35, result 13, QR 5), five checker self-checks, 105 annotated/registered Rust handlers, 120 literal command references, 491 DOM references, 119 literal argument lists (one nonliteral list). Negative controls ran final tests against baseline JS for panel races, desktop, history and files; all four failed for the expected missing endpoint identity, history representations or active-operation cancellation. Nine new Rust test functions written (audio 1, clipboard representations 3, keyboard reveal 1, cancellation 2, directory resolution 2), not executed. Node is available; Cargo/rustc unavailable and direct GitHub clone fails DNS. Native Windows bindings inspected but not compiled. No CI, runner, dependency installation or acceptance checkbox closure.


## Shared controls, external request lifecycle and action consent — 2026-12-01

Baseline `a4cbfcf2fd1f5a9232e5a4dfe37b7de3f4587e1b`, source/test head `c31f99eb066f2ddb58375f07530eb3de481e8716`.

| Area | Finding and source correction |
|---|---|
| Audio | A stale Mute/Unmute toggle from a second panel could reverse the desired state. Set explicit mute state, validate exactly one speaker mutation per request and apply bounded ±5 percentage-point steps to the live reviewed endpoint. Identified-device controls do not fall back to another device on error. |
| Media | Send explicit Play/Pause when available. For toggle-only players, recheck state and capability before invoking the toggle; native playback can still change externally between checks. Identity is application-level, not a unique track/session ID. Generic fallback keys remain global. |
| Call timer | A stale Stop could stop a newer timer; replace toggling with requested state and a generation token. Reject hidden/disabled panel commands and invalidate detached widget handlers. Refresh calendar Today marker after date changes without selecting a different date. |
| AI lifecycle | Bind each native request/result to the current editor page generation. Closing/reloading the editor or cancelling rejects obsolete publication and checks cancellation before send. Once a request has been sent, cancellation cannot recall provider data or guarantee provider-side cancellation; the blocking request remains bounded by its timeout. Native result copying preserves exact text. |
| Credentials | Query only a boolean key-availability status from local Credential Manager for the exact provider/endpoint. Discard stale status after endpoint changes, and update it after acknowledged store/delete operations. No key is returned to the UI. |
| Custom actions | Align cheap input-budget checks with URL/AI/HTTP/RPC/template dispatch, preserving fixed commands. HTTP confirmation shows method and full canonical configured endpoint, including fixed query parameters, plus disclosure of text/path counts and GET logging risk. Stage manifest exports in the resolved local folder, verify destination aliases again before non-overwriting publication. Filesystem checks do not prove an immutable file identity or eliminate all races. |

Verification: 357 mock UI assertions passed (panel 66, races 40, desktop 32, paths 16, AI 32, actions 25, history 62, settings 31, files 35, result 13, QR 5), five checker self-checks, 108 annotated/registered Rust handlers, 121 literal command references, 512 DOM references, 120 literal argument lists (one nonliteral list). Four negative controls against baseline panel/desktop/AI JS failed for expected old playback, mute, audio contract or missing credential indicator. Eight new Rust regression test functions and one replaced timer test written, not executed. The native Windows binding names for explicit playback were checked against windows-rs source, not a native build. No Cargo/rustc available in the local environment, direct GitHub DNS unavailable; changes made via connected GitHub API. No CI, runner, dependency installation or acceptance checkbox closure.


## Native history, selection transitions, topology epochs and utility lifecycle — 2026-12-01

Baseline `e8d4f1cb27d420ed0875806cd351d38286ebf61c`, source/test head `9f3ee562da0001529387d7a04aefdc7f75487406`.

| Area | Finding and source correction |
|---|---|
| Windows history | A UI-only hide could leave a stale native restore request valid. Store only the IDs in the current native preview, bind restores to that generation, and revoke on hide, reload or window destruction. Reject invalid/duplicate IDs and recheck OS history availability before restoration. An already dispatched native restore cannot be recalled. |
| Selection capture | Serialize explicit state changes and tray toggles with snapshot invalidation/publication. Reject outdated worker status after a generation change; reset status on pause/resume/policy invalidation. |
| Display notifications | Use coalesced wakeups with separate layout and topology flags; a full layout channel cannot swallow topology invalidation. Prevent reentrant reconciliation while native calls dispatch nested messages. Invalidate inventory and key cached identities by topology epoch; reject late inventory publication and stop obsolete window destruction when a topology change is observed. |
| AppBar | Re-query the live Windows work area after releasing a reservation or falling back to an overlay, accepting only geometry belonging to the same physical display. This reduces one-pass stale positioning but does not guarantee synchronous shell updates. |
| Image lifecycle | Rotate batch identity on reload so a restarted webview counter cannot reuse an earlier cancellation ID. Keep selected paths but invalidate prior OCR. Move last temporary-folder removal off synchronous edit IPC/window destruction and outside the batch lock. Reject detached output reveal buttons. |
| Widget scope | Native dispatch rechecks panel reachability, current settings and shutdown state for microphone, volume, media keys, call timer/hangup and pinned apps. Desktop speaker/quick-launch remains available from its own visible utility. Do not send unused media, call or pinned-app data to panels whose corresponding widgets are disabled. Recheck call settings after confirmation without requiring the auto-hide panel to remain expanded throughout the dialog. |

Verification: 362 mock UI assertions passed (panel 66, races 40, desktop 32, paths 16, AI 32, actions 25, history 66, settings 31, files 36, result 13, QR 5), five checker self-checks, 109 annotated/registered Rust handlers, 122 literal command references, 513 DOM references, 121 literal argument lists (one nonliteral list). Negative controls ran final history/files tests against baseline JS and detected the old native preview contract and obsolete output controls. Nine new Rust regression tests written (native history 2, selection 2, display notifications 1, image reload 1, topology/work area 2, media scope 1), not executed. Local environment has Node but no Cargo/rustc; native compilation and Windows hardware behavior remain unverified. No CI, runner, dependency installation or acceptance checkbox closure.


## Countdown generation, review revocation and selected-file native view — 2026-12-01

Baseline `191fd30fc690507ce8bcbbd5fb57359e1bf2d460`, source/test head `f158a57ef5165b69ec53f7da4f0f9c43578500e9`.

| Area | Finding and source correction |
|---|---|
| Countdown | Stale Start/Stop requests could overwrite a later deadline. Return the native generation with status and require it for mutations. Unknown state disables controls; a conflict triggers re-read. Reject detached pinned-app buttons after list reload. |
| Action approval | Modal focus changes are expected, but removal/editing of the reviewed action, disabling its profile, changed capture exclusions, paused/refreshed source or shutdown must invalidate dispatch. Recheck these before URL, HTTP, RPC, program, shortcut and custom PowerShell/AI seed operations. HTTP/RPC results are discarded if the review is revoked while running. Already dispatched operations cannot be recalled. |
| Terminal | Check shutdown before and after consent, current source profile and configured working directory, plus the previously reviewed canonical directory. The explicit desktop command remains supported. |
| AI identity | Reject reused, zero, overflowing or noncanonical request counters within an editor generation. A fresh page rotates the generation and counter. Recheck custom seed permission after draft-replacement approval, and check shutdown around AI network dispatch/publication. |
| Selected files | Replace the separate UI validation and path-string dispatch with a generation-bound native displayed view. Copy, reveal, folder, terminal, document and image actions resolve only rows from that view; reload/closure revokes the generation. Recheck before publication/dispatch, including after native document approval. Omit paths that cannot be represented losslessly in the UI. Native path checks remain subject to filesystem races and already launched operations cannot be recalled. |

Verification: 368 mock UI assertions passed (panel 66, races 40, desktop 37, paths 17, AI 32, actions 25, history 66, settings 31, files 36, result 13, QR 5), five checker self-checks, 109 annotated/registered Rust handlers, 111 literal command references, 512 DOM references, 110 literal argument lists (one nonliteral list). Countdown dynamic dispatch is exercised by mock tests rather than literal-call extraction. Negative controls against baseline desktop and paths JS detected missing countdown token and obsolete path dispatch contract. Five new Rust tests written (countdown 1, rule revocation 2, AI identity 1, path view 1), with existing countdown tests adapted; not executed. Cargo/rustc unavailable in the local environment, Node available. No CI, runner, dependency installation or acceptance checkbox closure.


## Native review and utility hardening — 2026-12-01

Baseline `c5856fe`; source/test head `97ed358`.

- Pinned applications: launch checks a native token covering the exact ID, name and executable. Add, reorder and delete compare the entire reviewed list inside the settings writer. Stale rows cannot dispatch.
- Audio: cancelled pointer gestures and blur cannot retarget volume changes to a replacement endpoint; keyboard control remains available.
- AI: credential and provider operations validate the native editor generation and lifecycle. Missing editor seed disables credential/provider actions.
- Custom actions and plugins: Windows executable paths must be unambiguous drive-absolute .exe paths at authoring, import/export, activation and dispatch. Invalid legacy entries remain loadable for repair but cannot be activated or matched. The builder displays action-specific fields and rejects obsolete rows.
- Clipboard/QR: private history and QR IPC is restricted to the corresponding native utility label; history restoration checks lifecycle and window visibility. Opening these utilities checks the current panel's enabled widget.
- Shortening: exact native built-in context and provider are checked, rather than accepting arbitrary webview text. Consent, source capture generation, policy and current Links group are checked before outbound dispatch and before publishing the response. Publication occurs inside the same native operation and retains the compare-and-write clipboard baseline; otherwise the result opens for manual copy. Already-sent requests cannot be recalled.

Verification: 382 mock UI assertions passed (panel 67, races 41, desktop 41, paths 17, AI 36, actions 29, history 66, settings 31, files 36, result 13, QR 5), plus five checker self-checks. The final source contract matched all 109 annotated/registered Rust handlers and 44 literal panel IPC calls; targeted negative controls caught the stale pin, cancelled gesture, editor identity and detached custom-action regressions against preceding JS. Six new Rust regression tests written, not executed. Native compilation/dependency resolution and Windows 10 hardware acceptance are still unverified: the environment has no Cargo/rustc and the local Git transport cannot resolve GitHub. All repository changes were saved via the GitHub connector; no GitHub Actions, workflow creation or runner usage. MVP acceptance remains open.


## Native built-in dispatch, IPC minimization and image operation identity — 2026-12-01

Baseline `1dabd44`; source/test head `50f6c0e`.

- All 19 built-in actions now dispatch through a common native context-reviewed handler. The webview supplies the displayed action ID/value, context stamp and clipboard baseline, not arbitrary selected text, file paths or URLs. The native planner is rechecked; modal reviews retain their exact input and are invalidated by applicable settings or capture changes.
- Panel polling serializes context metadata and an optional sanitized preview of at most 100 characters plus an ellipsis, not full selection/clipboard text or file lists. Removed superseded IPC readers and direct action handlers. Explicit utilities still receive the data required for their own functions.
- Settings, plugin/action authoring and import/export, quick-launch, AI configuration, capture switches, history, desktop widgets and recovery/exit operations enforce native caller scopes. Enabled-widget and visibility checks apply to dispatch; recovery controls and initial utility loading remain available as appropriate.
- Image conversion and OCR use canonical single-use operation counters scoped to the batch revision. Cancel requests cannot target a replacement operation. Reveal resolves an output index against its current native result token; a new operation, edit, reload or closure revokes obsolete output references. Already completed files remain on disk.
- Context stamps include the panel identity and selection, clipboard and display topology generations. Capture transitions during snapshot assembly suppress actionable context; monitor topology notifications invalidate pending modal reviews even when the previous panel label is reused.

Verification: all 386 mock UI assertions passed (panel 69, races 42, actions 29, history 66, settings 31, desktop 41, paths 17, files 37, AI 36, result 13, QR 5), plus five checker self-checks. Static contracts across all ten UI pages matched 82 annotated/registered Rust handlers, 91 literal invoke references, 510 literal DOM references, 90 literal argument lists and one nonliteral list; dynamic dispatch is covered by mocks. Targeted negative controls detected superseded native dispatch, raw preview leakage and obsolete image reveal behavior against preceding JS. Four new Rust test functions and expanded capture-stamp and cancellation regressions were written but not executed. The final epoch changes are Rust-only. No Cargo/rustc or usable local Git transport in this environment; Windows build, native tests, WebView2, hardware integration and performance remain unverified. No GitHub Actions, workflow creation, or runner usage; MVP acceptance remains open.


## Clipboard coexistence, utility lifecycle and native action review — 2026-12-01

Baseline `462b5ed`; intermediate source head `638b2b1`; source/test head `c2acc5b`.

- Contextual copy and transformed text publication use the same native compare-and-write baseline (clipboard sequence and owner). Custom rules and built-ins cannot silently replace a newer copy; when the baseline is absent or obsolete, the exact output is offered in a manual-copy result window. This does not intercept external clipboard managers.
- Local history restores revalidate the record ID after preparing the native format bundle. Deduplication, deletion, expiration and clear invalidate removed IDs. Opt-out remains independent of database reads and can finish after the history window closes. Hidden history, panel, selected-path and result views clear displayed private data, reject delayed responses and reload fresh native state when visible. The native selection/result remains available for explicit reopening until replaced or cleared.
- Call-only profiles retain speaker controls independently of playback controls. A call action rechecks the target and display generation before native confirmation and rejects obsolete monitor generations after consent.
- Polling detects physical display/identity/DPI changes even if the native notification is missed. Routine work-area, focus and autohide updates do not independently invalidate the topology epoch. Unavailable inventory revokes old reviews.
- Custom reviews bind source mode, selection preference, browser and terminal settings to the invoking panel; cosmetic edits do not affect the custom review environment. Utility mutations require a visible, non-minimized native caller both at dispatch and at deferred checkpoints. File pickers, selected-path actions, explicit result copies, Windows-history restore and AI credential/config mutations recheck their scope before side effects.
- RPC plugin execution rechecks the native review before launch, after attachment, during process supervision and before result publication. Revocation requests bounded process/job cleanup; it cannot undo effects of already executed plugin code, and Job Objects are not a security sandbox.
- AI provider transmission requires a live, visible editor before the native consent and immediately before the HTTP request. After a confirmed request is sent, minimizing does not discard its valid response. Cancellation, editor replacement/closure or shutdown still revoke publication. Initial credential-status reads are boolean-only and can run before the utility is shown.

Verification: the intermediate source head passed 405 dependency-free JavaScript mock assertions. The final source head passed all 413 (panel 72, races 51, actions 29, history 73, settings 31, desktop 41, paths 21, files 37, AI 36, result 17, QR 5), plus five checker self-checks. All ten UI pages were checked: 82 annotated/registered commands, 91 literal invoke references, 515 literal DOM references, 90 literal argument lists and one nonliteral list. The dynamic calls are covered by mocks. Negative controls rejected the previous file/result visibility behavior. Six new Rust test functions from the preceding source pass and three from this pass cover history restore invalidation, review environment, clipboard output baseline, display topology, call-only permissions, plugin cancellation and the AI pre-transmission gate. These Rust tests have not been executed. Native checks are immediate preconditions, not transactional guarantees against OS-level races or a side effect already started. Cargo/Rust and the Windows/WebView2 runtime are unavailable in the current environment; compile, native tests, performance and real clipboard-manager/display/device acceptance remain open. No GitHub Actions, workflow creation or runner usage.


## Native publication, executable approval and demand-driven polling — 2026-12-01

Baseline `d2f7a8f`; source/test head `5b43157`.

- GitHub context actions now serialize only fixed destination identifiers (issues, pulls, releases). Repository paths and query/fragment data remain in the native snapshot, and the checked native dispatcher reconstructs the destination. Wrong authorities and ambiguous paths are rejected.
- Explicit custom Program and RPC confirmations bind the reviewed executable's bytes with SHA-256 in addition to the local path and working directory. Replacing a file with different bytes at the same path/length invalidates approval. Hashing is bounded to 512 MiB for explicit reviewed executables; ordinary pinned-app launches do not hash on every click. This is not a signature, malware scan or race-free guarantee against hostile replacement.
- Native clipboard writes propagate the caller/operation review to the worker before queueing, including a recheck after worker startup. Once a multi-format mutation is queued it is allowed to finish within the existing timeout; killing midway merely because the source window becomes hidden could lose clipboard formats. The native clipboard compare-and-write version still protects automatic results against intervening clipboard changes. Windows-history restore supports best-effort cancellation during its broker operation; its cancellation status warns that the clipboard may have changed.
- Result, OCR, AI, selected-path and history copies revalidate their respective native caller or result identity before dispatch. QR visibility changes clear the encoded image, invalidate pending IPC and decoder callbacks, and reload the current native preview on reveal.
- Audio/media and metrics workers now sample according to connected, enabled profile demand and the open Desktop utility. When no consumer needs a native media or audio service, the idle worker is reclaimed and its snapshot cleared. Autohidden panels remain consumers to avoid cold-start latency on every reveal. Metrics establish a new CPU baseline on resume rather than publishing an idle-period average. Resource savings have not been benchmarked on Windows.

Verification: all 420 dependency-free JavaScript mock assertions passed (panel 72, races 51, actions 29, history 73, settings 31, desktop 41, paths 21, files 37, AI 36, result 17, QR 12), plus five checker self-checks. All ten UI pages were checked: 82 annotated/registered commands, 91 literal invoke references, 514 literal DOM references, 90 literal argument lists and one nonliteral list. The QR negative control detected the old visibility behavior. Audited the remaining Rust modules for references to superseded clipboard-writer and plugin entry points. Nine new Rust test functions were added for GitHub destination privacy and validation, executable byte identity and bounded reads, preflight revocation, widget demand, and mutating-worker dispatch boundaries. These Rust tests have not run. The current local environment has Node.js but no Cargo/rustc, and direct GitHub clone transport cannot resolve DNS; Windows compilation, native tests, real WebView2 behavior and hardware/performance acceptance remain open. No GitHub Actions, workflow creation or runner usage.


## Capture demand, clipboard payload normalization and deferred widget dispatch — 2026-12-01

Baseline `2593330`; source/test head `0c21cd3`.

- UI Automation selection capture runs only when a connected, enabled profile requests contextual selection. It releases its worker and invalidates the previous selection when demand disappears; explicitly paused selection remains paused. Frozen keyboard-panel text is discarded on capture pause, refresh and exclusion changes without discarding the target identity needed for call controls.
- Clipboard refresh immediately clears the previous snapshot, and freshness is checked before cloning its payload. The periodic capture loop no longer clones a full snapshot merely to inspect its status. Pausing reclaims idle reader resources; capture/selection loops observe shutdown, and history publication checks shutdown as well.
- History restore revalidates the record before the native write is queued. Unicode DROPFILES payloads are normalized on capture and on restoration of older bundles: the validated file list and native point/fNC metadata are preserved, while irrelevant allocation padding is omitted. Existing history records are not rewritten in place.
- Worker request deadlines include the preflight callback latency both before creation and before queueing. Audio endpoint changes and playback controls use pre-dispatch checks again after worker startup. Dispatched native mutations are not forcibly cancelled merely because the source window becomes hidden; completion/timeout semantics remain explicit.
- Panel microphone, timer, speaker, capture switches and contextual action completion handlers no longer restore obsolete controls or status after visibility/interaction changes. The next valid poll recovers current native state.

Verification: all 428 dependency-free JavaScript mock assertions passed (panel 72, races 59, actions 29, history 73, settings 31, desktop 41, paths 21, files 37, AI 36, result 17, QR 12), plus five checker self-checks. All ten UI pages were checked: 82 annotated/registered commands, 91 literal invoke references, 514 literal DOM references, 90 literal argument lists and one nonliteral list. The negative control against the preceding panel implementation failed at the delayed microphone response as expected. Seven new Rust test functions cover selection demand/frozen privacy, refresh invalidation, DROPFILES normalization, deadline accounting and revoked audio/playback dispatch; they have not been executed. Rechecked the local environment: Node is available, Cargo/rustc are absent, and direct GitHub Git transport fails DNS resolution. Native build, Rust tests, real WebView2, hardware integration and resource measurements are still pending. No workflow files or CI runs were created, and no runner was used.


## Deferred shell dispatch, panel publication and minimized image tools — 2026-12-01

Baseline `864a63e`; source/test head `f399bcd`.

- Windows association actions now carry the native caller review through the shell worker. Recheck URL/path identity and the caller before COM work, after resolving an Explorer PIDL and immediately before ShellExecuteExW / SHOpenFolderAndSelectItems. A caller timeout revokes operations that have not yet been dispatched; an association already started cannot be recalled. File reveal also binds the resolved parent directory. Selected-path and saved-output utilities retain their exact native selection/output token through this boundary.
- Native process creation rechecks executable and working-directory identity plus caller authorization immediately before CreateProcessW. Pinned application launches revalidate the exact current pin; terminal launches revalidate the configured and reviewed directory. Explicit custom Program launch rehashes the approved executable once at the final dispatch boundary, rather than on every lightweight lifecycle check. These checks are best effort and do not provide a filesystem sandbox or transactional OS-side guarantee.
- Panel publication now fails closed if settings revision, capture epochs, display generation, target or usability changes during assembly. A revoked response drops context and widget snapshots, not only action buttons. The context equality fingerprint uses a process-local randomized hasher; it is not an authorization token or a cryptographic security boundary. File clipboard previews display a file count, even when a single path is also present as text.
- The image tools retain completed OCR and conversion results in the live editor model during minimize, clear the rendered paths, previews and private status, and block hidden controls. Reveal reconstructs the view with the exact native operation/result token without rotating the batch or redoing work. Already-started file jobs may complete while minimized. This is display privacy, not guaranteed erasure from process memory.

Verification: all 437 dependency-free JavaScript mock assertions passed (panel 72, races 59, actions 29, history 73, settings 31, desktop 41, paths 21, files 46, AI 36, result 17, QR 12), plus five checker self-checks. All ten UI pages checked: 82 annotated/registered commands, 91 literal invoke references, 500 literal DOM references, 90 literal argument lists and one nonliteral list. The old image UI failed the new visibility regression because it lacked the handler. Six new Rust test functions cover shell revocation/alias changes, process-launch identity/revocation and panel publication; existing file-preview and builtin-plan tests were extended. Scanned the remaining native modules for references to changed launch/shell helper signatures. Rust compiler/Cargo remain unavailable in this environment, so native compilation, Rust tests, Windows/WebView2 acceptance and performance measurement are not established. No workflow files or CI runs created; no runner used.


## Utility identity, transactional preferences and AI response lifecycle — 2026-12-01

Baseline `7088907`; source/test head `efb9161`.

- The AI editor preserves draft text, instructions and completed approved responses in its live page model when hidden, clears their rendered fields and disables controls, and restores them on reveal without resubmitting. A typed but unsaved API key is deliberately cleared on hide; the UI explains this behavior. An already authorized HTTP request may finish while minimized. This is display privacy, not guaranteed erasure from process memory.
- Native settings transactions now recheck the caller after acquiring the serialized writer, before temporary-file creation and after flushing, immediately before atomic replacement. Revoked saves do not publish their temporary content. Once replacement starts, complete RAM publication to keep persisted and in-memory settings consistent. General settings, custom extensions, AI configuration, pin changes, history retention and panel source changes use this gate; history retention cleanup continues if the preference is already committed.
- The general settings IPC now serializes a dedicated panel preference projection. Unrelated AI configurations, rule templates, manifests, pinned applications and history policy are neither returned nor accepted by that editor. Its concurrency fingerprint covers the same projection; the native merge preserves other domains. The UI also whitelists the expected fields.
- Native utility and panel checks verify a live registered window and its native HWND on Windows. Private utility reads, reloads, credential status and cancellation endpoints are bound to that window identity without requiring visibility for initial reads. History detail rechecks that its record has not been removed before delivery. Quick launch rejects changes to display topology during preparation. This is best-effort lifetime validation, not a guarantee against reuse of a native HWND.
- AI, custom HTTP and shortening actions share bounded response reads that recheck cancellation/revocation between chunks and before publication. Already transmitted requests cannot be recalled, and an individual blocking read is still governed by the configured request timeout. AI rejects embedded NUL input, explicit incomplete/refused responses and unsupported tool/function calls instead of publishing them as completed text transformations; text-only compatible responses without finish metadata remain accepted.
- Credential writes/deletes recheck editor identity immediately before native credential mutation and return generic mutation errors.

Verification: all 447 dependency-free JavaScript mock assertions passed (panel 72, races 59, actions 29, history 73, settings 32, desktop 41, paths 21, files 46, AI 45, result 17, QR 12), plus five checker self-checks. All ten UI pages were checked: 82 annotated/registered commands, 91 literal invoke references, 478 literal DOM references, 90 literal argument lists and one nonliteral list. The old AI UI failed the new visibility regression because it lacked the handler; the old settings UI failed the unrelated-fields regression. Ten new Rust test functions cover pre-publication transaction revocation, preference projection, native-window identity, bounded/revocable response reading and AI text-only protocol validation. These Rust tests have not run. The available environment still lacks Cargo/rustc; Windows compilation, native tests, real WebView2 behavior and hardware/performance acceptance remain open. No workflow files or CI runs created; no runner used.


## Utility visibility, recording opt-in and bounded image decoding — 2026-12-01

Baseline `b9ea748`; changes through `ecf9602` plus bounded-decoder format regression coverage in this checkpoint.

- Desktop visibility transitions revoke outstanding speaker and countdown snapshots, clear the pinned-app view and disable controls until the current endpoint, timer generation and pin list are read again. Late mutation results cannot revive controls in a hidden window. Existing user drafts are preserved; completed native mutations are not rolled back.
- Custom-action editor blocks hidden submissions and invalidates detached rule/plugin rows on reveal. Settings widget ordering binds each row to its rendered profile generation; a detached button cannot reorder another monitor's widgets. Diagnostic requests are generation-bound and a response from before hide/reveal cannot be copied or republished.
- History opt-in revalidates the native utility after acquiring the recording commit gate, not only before waiting. A revoked opt-in leaves the recording generation unchanged. An explicit opt-out is allowed to complete after the window closes. Clipboard-enabled and countdown read IPCs now also verify current window identity. The reminder worker exits when shutdown is observed.
- Image decoding reads only the length observed on the opened regular file, including seeks relative to that observed length, so appends cannot bypass the input budget. JPEG/PDF alpha flattening no longer allocates an extra full RGBA image. This is a size boundary, not a byte-for-byte immutable snapshot if an external editor rewrites the file in place.

Verification: all 455 dependency-free JavaScript mock assertions passed (panel 72, races 59, actions 31, history 73, settings 35, desktop 44, paths 21, files 46, AI 45, result 17, QR 12), plus five checker self-checks. Ten pages, 82 registered and annotated commands, 91 literal invoke references, 496 literal DOM references, 90 literal IPC argument lists and one nonliteral list were checked. Negative controls against the baseline rejected the old settings profile row and the missing desktop/action editor visibility handlers. Six Rust test functions were added for opt-in revocation/lock ordering, bounded reads/seeks, short reads, format decoding and alpha conversion; they remain unexecuted. Local Cargo/rustc are unavailable and Git transport cannot resolve GitHub; no native build or hardware acceptance is established. No GitHub Actions workflow files, CI runs or runner usage.


## Native dispatch, authoring, compression feedback and display-editor usability — 2026-12-01

Baseline `9a74269`; source/test head `2666a49`.

- Keyboard dispatch for call controls, custom shortcuts, Windows history and generic media keys rechecks authorization inside the serialized SendInput boundary; targeted chords re-read the exact foreground HWND/PID after checking policy. Revocation prevents injection before dispatch, not a rollback of delivered keys.
- Media metadata and Windows clipboard history previews are bounded and sanitize hidden review characters; native history keeps the exact authorized IDs. OCR also checks the actual opened WinRT stream's encoded size before decoder creation. The display reconciliation loop stops when shutdown is observed.
- Custom Action Builder now includes filtering by name/trigger/action and a native local executable picker for Program/RPC. The picker validates the existing local .exe and the same authoring rules as typed paths. A stale picker result is discarded after a visibility transition. Validation and selection do not execute or enable the rule.
- Image conversion reports the encoded input size observed on the opened file, exact bytes of the successfully saved output, percentage increase/decrease and resulting dimensions. PDF reports combined input bytes versus output bytes; partial batches report only successfully committed outputs. Local image reads use the canonical local target. This does not constitute a filesystem sandbox or immutable file snapshot.
- Settings now refreshes the monitor inventory independently of the preferences draft, retaining the selected monitor even when disconnected. Mode descriptions distinguish the existing four modes. Hybrid context publication rechecks focused-display eligibility after assembling the response.
- Shared utility styling follows the operating-system color scheme, adds consistent inputs, focus indicators, styled native details, wrapped list controls and a narrow-window layout. QR keeps its white code background. Actual visual behavior on Windows/WebView2 is still unverified.
- Added a static asset contract covering all ten pages (one local script and one local stylesheet per page, no inline event handlers/styles in static HTML); eight checker self-tests reject remote, inline, missing and duplicate assets. This is a regression check for the current HTML conventions, not a general HTML sanitizer or substitute for CSP.

Verification: 470/470 dependency-free JavaScript mock assertions (panel 72, races 59, actions 38, history 73, settings 41, desktop 44, paths 21, files 48, AI 45, result 17, QR 12), five IPC checker self-checks and eight static asset checker self-checks passed. Ten pages, 83 annotated/registered commands, 93 literal command references, 518 literal DOM references, 92 literal IPC argument lists, one nonliteral list, and 20 local asset references were verified. Negative controls rejected the old action/settings editor handlers and missing compression feedback. Six new Rust test functions plus extended metadata coverage remain unexecuted. Rechecked local environment: Node available, Cargo/rustc unavailable, direct GitHub transport fails DNS. Native compilation, dependency resolution, actual WebView2 layout, Windows hardware and performance acceptance remain unverified. No GitHub Actions workflow files or CI runs created; no runner used.


## Action previews, QR exports, checked files and editor lifecycle — 2026-12-01

Baseline `67ad3e3`; source/test head `26c02e6`. This checkpoint records the previous unfinished documentation update together with the subsequent source work.

- Custom action drafts have an isolated synthetic sample preview. It uses the same trigger matching, URL rendering, HTTP destination planning and argument expansion as dispatch. It never reads live data, executes the action, performs network requests or saves preferences. Changed sample inputs or hidden/reopened editors invalidate outstanding preview responses. Expanded program arguments share an aggregate size budget.
- QR preview offers explicit image copy (PNG and CF_DIB) and a native folder picker for a new non-overwriting PNG. A generation token binds these operations to the displayed QR; the encoder uses an integer module scale and a four-module quiet zone. Completed side effects cannot be undone by closing the utility.
- Image batches can be extended in their existing order without losing temporary clipboard input. Duplicate path entries do not change the revision, and a batch that would exceed 20 items is rejected atomically. Actual additions invalidate old OCR/output tokens.
- Explorer/copied path utility supports checking individual rows, checking all images, clearing checks, copying checked paths and processing a checked image subset. A batch uses ordered indices into the native reviewed view; duplicate, missing and out-of-range indices and non-image entries are rejected. The original all-path and single-file controls remain.
- Local history has text/rich-text/file/image filters combined with preview or full-content search and a visible count. Filters close old detail and revoke detached row actions.
- Pinned applications support editing labels and executable paths in place. Updates preserve list position, reject collisions with another pinned executable ID, and use the native list token. Changed reviewed pins invalidate edit drafts rather than silently rebasing them.
- Settings path pickers reject stale results after visibility transitions; repeated requests to open AI settings are serialized.

Verification: 501/501 dependency-free JavaScript mock assertions (panel 72, races 59, actions 43, history 77, settings 42, desktop 49, paths 28, files 53, AI 45, result 17, QR 16). Five IPC and eight local asset checker self-checks passed. All ten pages, 89 annotated/registered Rust commands, 99 literal command references, 557 literal DOM references, 98 literal argument lists plus one nonliteral list, and 20 local asset references checked. Seven Rust tests from the previous checkpoint and four from this checkpoint remain unexecuted. Local Cargo/rustc unavailable; Git transport fails DNS. Native compilation, dependency resolution, real WebView2 visuals, Windows behavior and hardware acceptance remain unverified. No GitHub Actions workflow files or CI runs created; no runner used.


## Image review, output actions, input cancellation and demand-driven polling — 2026-12-01

Baseline `0e30042`; source/test head `d15e157`.

- Panel mutation handling serializes microphone, call timer and other explicit actions rather than allowing competing operations to invalidate each other's acknowledgements. Pointer cancellation, blur, visibility changes and the stuck-gesture watchdog revoke slider gestures; keyboard input establishes a new gesture.
- OCR resolves existing local regular files to ordinary canonical-target drive paths before dispatch and revalidates in the isolated worker. This reduces alias/junction retargeting exposure and avoids passing a verbatim-path prefix to WinRT; it is not an immutable byte snapshot or a race-proof filesystem sandbox.
- Image tools offer on-demand local PNG thumbnails (up to 360 × 220, bounded encoded payload, original decoded dimensions and observed source bytes), using the existing bounded decoder. The native selection token and row index identify the input. Hiding/reopening, closing the preview or replacing the batch discards outstanding preview responses and removes the old image URI from the DOM.
- Generated images and PDFs can be revealed, copied as paths or opened after native confirmation of the reviewed local document. Output operations use only the committed native output token/index. Detached or unbound controls do not dispatch; lost native output identity disables the row actions.
- Background audio, media, metrics and selection demand now uses reachable panel inventory rather than all enumerated displays, retaining collapsed edge strips as consumers. A hidden/minimized Desktop utility does not by itself keep native sampling active. Inventory scanning borrows the existing display list instead of cloning it on each worker poll. Actual resource savings are not yet measured.

Verification: 511/511 dependency-free JavaScript mock assertions (panel 72, races 62, actions 43, history 77, settings 42, desktop 49, paths 28, files 60, AI 45, result 17, QR 16). Five IPC checker and eight local asset checker self-checks passed. All ten pages, 91 annotated/registered Rust commands, 101 literal command references, 564 literal DOM references, 100 literal IPC argument lists plus one nonliteral list, and 20 local asset references checked. Four new Rust test functions cover canonical local file resolution, alias retargeting, bounded thumbnail output and demand gating; the Unix-only symlink fixture is not a Windows junction test. Rust tests remain unexecuted. Rechecked the available environment: Node is present, Cargo/rustc and PowerShell are unavailable, direct GitHub transport fails DNS. Native compilation, dependency resolution, actual WebView2 visuals, Windows behavior and hardware/performance acceptance remain unverified. No GitHub Actions workflow files or CI runs created; no runner used.


## Batch progress, history read optimization and manifest review — 2026-12-01

Baseline `1bb94f0`; source/test head `24f6ef0`.

- Full history search reads compact metadata first and fetches one bounded payload on a full-content miss. A current-window/visibility check before, during and after scanning prevents publishing partial results from an interrupted search. Actual performance and SQLite/Win32 behavior remain to be measured.
- Hidden history clears query text, detail formats and pending copy acknowledgement. New and existing database list previews use the same bounded normalization as native Windows history; the original payload, explicit detail and exact copy operations remain unchanged.
- Image conversion, PDF generation and OCR expose native progress bound to the exact active operation ID, including folder selection, completed/attempted input count, PDF final save and cancellation request. The UI polls only during a visible active operation; obsolete or failed progress reads cannot replace the final result.
- Cancelling before starting a new conversion preserves the current previous native output record; a changed/closed batch does not authorize restoring old controls. Actual processing still revokes the previous result, and already written files are never removed automatically.
- Keyboard dispatch checks physical held keys again after authorization, immediately before SendInput. This reduces the race window but cannot make user keyboard state immutable.
- Manifest import opens the verified canonical local file, checks metadata on the opened handle and bounds the read before decoding/authoring validation. Hidden/reopened editors discard pending and late manifest approval previews; importing remains explicitly reviewed and disabled until separately enabled and saved.

Verification: 520/520 dependency-free JavaScript mock assertions (panel 72, races 62, actions 46, history 78, settings 42, desktop 49, paths 28, files 65, AI 45, result 17, QR 16). Five IPC checker and eight local asset checker self-checks passed. All ten pages, 92 annotated/registered Rust commands, 102 literal command references, 572 literal DOM references, 101 literal IPC argument lists plus one nonliteral list, and 20 local asset references checked. Seven new Rust test functions remain unexecuted. Local Cargo/rustc and PowerShell unavailable; direct Git transport fails DNS. Native compilation, dependency resolution, actual WebView2 visuals, Windows behavior and hardware/performance acceptance remain unverified. No GitHub Actions workflow files or CI runs created; no runner used.


## Countdown controls, action ordering and desktop gesture reliability — 2026-12-01

Baseline `6a9c72d`; source/test head `c1c8f25`.

- Desktop speaker control recovers after an abandoned pointer gesture, rejects a cancelled/expired gesture's late change, and bounds volume values before dispatch. Global pointer cancellation is handled in addition to slider-local cancellation. Keyboard controls can start a fresh action.
- Calendar controls are generation-bound to the rendered month, and hidden/detached day controls cannot change the active date. The selected date remains local to the editor.
- Pinned app creation rejects an existing executable with equivalent ASCII case and slash spelling, rather than silently overwriting its label. An equivalent-path edit preserves the existing pin ID, including legacy IDs. Filesystem aliases and Unicode case equivalence are not deduplicated. New pin labels and paths reject hidden review characters; labels are locked during native persistence.
- Successful saves of semantically identical preferences still write the settings file but do not invalidate the shared settings snapshot or increase its revision. Real changes still publish a new revision.
- Custom rules and plugin manifests can be reordered; custom rules can be duplicated as a distinct disabled entry. The filter disables ambiguous reorder operations. Explicit Save changes is still required, and the native catalog preserves the saved order.
- Countdown supports native pause/resume with a frozen duration and revision-bound mutations. Paused timers cannot expire; restarting clears the paused state. The Desktop utility and all countdown widgets show the same native state.

Verification: 537/537 dependency-free JavaScript mock assertions (panel 74, races 62, actions 50, history 78, settings 42, desktop 60, paths 28, files 65, AI 45, result 17, QR 16). Five IPC checker and eight local asset checker self-checks passed. All ten pages, 93 annotated/registered Rust commands, 102 literal command references, 576 literal DOM references, 101 literal IPC argument lists plus one nonliteral list, and 20 local asset references checked. Five new Rust test functions remain unexecuted. Rechecked available environment: Node is available; Cargo/rustc and PowerShell are unavailable, and direct GitHub Git transport fails DNS. Native compilation, dependency resolution, actual WebView2 visuals, Windows behavior and hardware/performance acceptance remain unverified. No GitHub Actions workflow files or CI runs created; no runner used.


## Utility integration, input validation and regression harness — 2026-12-01

Baseline `d0a2b32`; source/test head `c910c5f`.

- Corrected an inconsistent native privacy test fixture: a snapshot containing files must expose only a generic count, while a separate text-only snapshot exercises bounded Unicode preview. Neither reveals the underlying private text or paths.
- AI configuration rejects invisible/bidirectional control characters in endpoint and model names before request planning. The AI editor fails closed on malformed provider or seed replies rather than enabling actions with incomplete identity.
- Image options are validated before the editor clears existing output. Invalid dimensions, quality or OCR language cannot discard a reviewed result or reach native dispatch. Native validation remains authoritative; the frontend mirrors the existing 16,000-pixel side and 40-megapixel limits. Invalid/malformed utility replies fail closed.
- The image picker IPC distinguishes cancellation, rejected input and successful selection. A rejected over-limit batch or unsupported replacement preserves existing native output and OCR records, while unknown IPC failures continue to invalidate stale controls. The new response contract has a serialization regression test.
- Desktop can open clipboard history, image tools and custom actions directly, using the existing native entrypoints and monitor anchor, without requiring capture or a particular context. Its utility-opening controls serialize competing requests and suppress stale errors after visibility changes.
- The mock DOM now preserves multiple registered listeners instead of replacing earlier handlers. A regression explicitly verifies form preview invalidation alongside draft tracking. Three harness self-checks exercise listener order, async completion and disabled control handling.

Verification: 548/548 dependency-free JavaScript mock assertions (panel 74, races 62, actions 52, history 78, settings 42, desktop 63, paths 28, files 70, AI 46, result 17, QR 16). Five IPC checker, eight local asset checker and three mock DOM self-checks passed. All ten pages, 93 annotated/registered Rust commands, 105 literal command references, 577 literal DOM references, 104 literal IPC argument lists plus one nonliteral list, and 20 local asset references checked. One new Rust test and four extended native/core regression test functions remain unexecuted. Rechecked available environment: Node is installed; Cargo/rustc and PowerShell unavailable, direct GitHub transport fails DNS. Native compilation, dependency resolution, actual WebView2 visuals, Windows behavior and hardware/performance acceptance remain unverified. No GitHub Actions workflow files or CI runs created; no runner used.


## Utility lifecycles, history transactions, plugin export and QR — 2026-12-01

Baseline `a814989`; source/test head `e12b0b1`.

- Explorer/copied paths can select every reviewed file/folder for copying; native subset indices are retained. The selection view serializes controls, rejects malformed responses and ignores obsolete operation errors.
- Desktop command and pin drafts are cleared when the utility is hidden; countdown input is checked before mutation. Desktop and result windows ignore obsolete replies after visibility transitions.
- History deletion rechecks authorization inside SQLite transactions; a revoked operation rolls back. Successful clear invalidates queued capture generations under the database lock. Retention and local/native history preview responses are validated before use.
- Custom actions can export a reviewed subset of 1–40 rules as a reusable disabled plugin manifest, preserving order and individual enabled states. No action runs and no settings are saved during export. Detached checkbox events and obsolete editor replies are rejected.
- Panel audio rejects invalid volume inputs, invalid speaker snapshots and mutation replies referring to another endpoint. Existing native endpoint validation is unchanged.
- The built-in QR planner now exposes local text/JSON QR generation using the existing native preview, clipboard and PNG export; shared eligibility bounds all QR renderers to nonblank, NUL-free text of at most 1024 UTF-8 bytes.

Verification: 568/568 dependency-free JavaScript mock assertions (panel 74, races 66, actions 59, history 80, settings 42, desktop 65, paths 33, files 70, AI 46, result 17, QR 16). Five backend checker, eight local asset checker and three mock DOM self-checks passed. All ten pages, 93 registered and annotated Rust commands in handler modules, 106 literal command references, 598 literal DOM references, 105 literal IPC argument lists plus one nonliteral list, and 20 local asset references checked. Four new Rust test functions remain unexecuted. Cargo/rustc and PowerShell unavailable; direct Git transport previously failed DNS. Native compilation, dependency resolution, actual WebView2 visuals, Windows behavior and hardware/performance/coexistence acceptance remain unverified. No workflow files or CI runs created; no runner requested. Original acceptance requirements remain open.


## Monitor profile reuse, action outcomes and output/plugin workflows — 2026-12-02

Baseline `e6bc67b`; source/test head `dabc1c9`.

- Copy the current monitor profile to another known monitor or to the default profile after explicit replacement confirmation; restore default widget ordering without changing other preferences. Invalid thickness or conflicting auto-hide/AppBar settings cannot silently be retained when switching profiles. Malformed monitor/settings snapshots fail closed; stale asynchronous load/save responses cannot publish obsolete status. Settings persistence and the existing per-domain optimistic token remain authoritative.
- Custom-action execution returns the actual outcome: cancellation, confirmed dispatch, native clipboard copy/manual fallback, or a separately opened AI/HTTP/RPC result. The panel reports the returned outcome only for its live interaction.
- Image/PDF outputs display aggregate input/output sizes and percentage change for successfully saved files. Copy all saved paths uses the committed native output token and processing order, with window and record revalidation; the UI cannot supply arbitrary paths.
- Installed plugin actions can be copied into independent disabled custom rules. The original plugin is unchanged; neither activation nor persistence is automatic. Import, duplication and new-rule creation enforce existing catalog limits before changes; malformed manifest responses and unavailable settings persistence disable editing or approval.

Verification: 590/590 dependency-free JavaScript mock assertions (panel 80, races 66, actions 64, history 80, settings 50, desktop 65, paths 33, files 73, AI 46, result 17, QR 16). Three mock DOM, eight asset and five backend checker self-checks passed. All ten UI pages, 94 registered/annotated commands in the handler modules, 107 literal invoke references, 605 literal DOM references, 106 literal IPC argument lists plus one nonliteral list, and 20 local asset references checked. One new Rust test function for ordered native output paths is written but unexecuted. Cargo/rustc and PowerShell unavailable; direct Git transport fails DNS. Native compilation/dependency resolution, WebView2, real Windows hardware/performance/coexistence acceptance remain unverified. No workflow files or CI runs created; no runner requested. Original acceptance requirements remain open.


## Desktop, history, OCR export and panel feedback — 2026-12-02

Baseline `6042177`; source/test head `b754c7d`.

- Desktop serializes quick-launch dispatches within the editor and ignores late acknowledgements after hide/reveal. Validate native system metrics, countdown and endpoint results, picker responses and pin drafts. Enforce the existing 30-pin limit before mutation; replacing an unsaved pin draft requires confirmation.
- Local history initially renders 50 matching entries, with explicit incremental expansion and filtering across the full bounded native result. Failed copy invalidates the displayed item until refreshed; original-format copy and deletion report their actual outcomes. Closing the Windows history disclosure revokes its native preview token. Native private history list/search/detail commands recheck visible utility identity before and after the read. Recording opt-out remains independent of read availability.
- OCR can save the exact current native result as a new UTF-8 TXT file in an explicitly chosen local directory, preserving original line endings and Unicode. The reviewed result token and window identity are checked again after the folder picker and before atomic no-overwrite publication. No upload or clipboard write occurs on export. Reject image output replies belonging to another operation.
- Panel action acknowledgements have a separate status from live context polling, so a clipboard change after a copy does not immediately overwrite the action outcome. Reject inconsistent context stamps and malformed metrics/countdown data, and distinguish missing utility acknowledgements from successful copy/open/save. Existing native checks remain authoritative.

Verification: 611/611 dependency-free JavaScript mock assertions (panel 81, races 68, actions 64, history 88, settings 50, desktop 69, paths 34, files 75, AI 46, result 18, QR 18). Three mock DOM, eight asset and five backend checker self-checks passed. All ten UI pages, 95 registered/annotated commands in the handler modules, 107 literal invoke references, 613 literal DOM references, 106 literal IPC argument lists plus one nonliteral list, and 20 local asset references checked. Two new Rust regression functions cover pin capacity and exact UTF-8 OCR export; they have not been executed. Local Cargo/rustc and PowerShell are unavailable. Native compilation/dependency resolution, real WebView2 layout, Windows multi-monitor/hardware, performance and external clipboard coexistence remain unverified. No workflow files or CI runs created; no runner requested. Original acceptance checklist remains open.


## Native action outcomes, settings boundaries and disabled draft testing — 2026-12-02

Baseline `daa6c5d`; source/test head `3ffaf9e`.

- Corrected the native/UI outcome contract introduced by the previous panel feedback work. Opening an Explorer selection, clipboard paths, image tools or QR now returns a nonempty acknowledgement. AI editor replacement returns a boolean outcome, so both built-in and custom AI actions distinguish declining replacement from opening the editor. The panel test covers explicit success, cancellation and invalid empty acknowledgements; a source checker also rejects the old empty-success branches. A deliberately reintroduced empty QR acknowledgement failed that check.
- AI input preflight rejects a missing model or blank/NUL instruction/text before dispatch. Invalid copy/cancellation acknowledgement cannot appear as confirmed success. A cancellation with an unknown outcome keeps the pending request cancellable. Provider profile loading uses explicit literal IPC forms.
- Settings editor enforces the existing 64-profile limit when creating an override, including from widget reordering. Validate mode, shortening service, language codes/extra language count, exclusion basenames, shortcut and path drafts before native save; native validation remains authoritative (including UTF-8 byte lengths). Diagnostics rejects a missing report; hidden controls and invalid picker acknowledgements are handled conservatively.
- Custom action preview tests a temporary enabled copy of a disabled draft, using only the explicitly entered synthetic sample, while leaving its persisted activation unchanged. Structural validation rejects malformed trigger/argument/manifest data before offering import approval. Native authoring validation and explicit activation remain required.

Verification: 628/628 dependency-free JavaScript mock assertions (panel 87, races 68, actions 67, history 88, settings 55, desktop 69, paths 34, files 75, AI 49, result 18, QR 18). Three mock DOM, eight asset and five backend checker self-checks passed; additional negative control for the empty native acknowledgement passed. All ten UI pages, 95 registered/annotated commands in the handler modules, 108 literal invoke references, 616 literal DOM references, 108 literal IPC argument lists and 20 local asset references checked. This pass did not add Rust test functions. Rechecked local tools: Node and Git available, Cargo/rustc and PowerShell unavailable. Native compilation/dependency resolution, previously written native tests, real WebView2 layout, Windows multi-monitor/hardware, performance and external clipboard coexistence remain unverified. No workflow files or CI runs created; no runner requested. Original acceptance checklist remains open.


## OCR operation identity, bounded history details and AI recovery — 2026-12-02

Baseline `6690c96`; source/test head `89e533a`.

- OCR now returns its operation ID independently of the native copy/export token. The editor checks the exact active operation, reviewed selection, completion counts and nonempty text consistency before exposing results; cancelled batches may retain completed recognition. Malformed cancellation or output-action acknowledgement is not treated as success. Malformed OCR language inventory preserves existing choices rather than silently switching them.
- Native custom-action revocation checks resolve only the relevant enabled rule by its ID prefix and verify its versioned digest instead of cloning/serializing/hashing the full catalog on every preflight or response read. The rule identity and activation semantics are unchanged. Added a Rust regression covering custom/plugin ID overlap, unrelated edits and exact revocation.
- History detail text is limited to 64 KiB of UTF-8 at a character boundary and the displayed path list to another 64 KiB, retaining complete paths in order. A shortened preview is explicitly indicated. Original native formats and complete copyable representations remain unchanged. Image thumbnails are converted to bounded RGBA8 PNG before crossing IPC. Added a Rust regression for Unicode boundaries and exact native copy.
- A failed initial AI editor identity can be recovered via an explicit retry. The typed draft is preserved, a new native token is obtained and credentials are checked under that identity. No external request occurs until explicitly submitted and approved.

Verification: 636/636 dependency-free JavaScript mock assertions (panel 87, races 68, actions 67, history 90, settings 55, desktop 69, paths 34, files 78, AI 52, result 18, QR 18). Three mock DOM, eight asset and five backend checker self-checks passed. All ten UI pages, 95 registered/annotated commands, 108 literal invoke/argument lists, 621 literal DOM references and 20 local asset references checked. Two new Rust regression functions are present but unexecuted. Cargo/rustc and PowerShell remain unavailable in this environment. Native compilation, dependency resolution, actual WebView2 layout, mixed-DPI/hardware and external clipboard coexistence require the authorized Windows verification. No CI/workflow files created or executed; no runner requested. Original acceptance checklist remains open.


## AI draft limits, monitor override recovery and native confirmation receipts — 2026-12-02

Baseline `025c511`; source/test head `f60788c`.

- AI tools display the UTF-8 byte budget for instruction and input, reject oversized input locally, and refuse to send while an unsaved replacement key is typed. Users can store the key or clear only the typed value without deleting stored credentials. Response validation rejects embedded NUL or excessive text. Hidden editor drafts and the established credential scoping remain unchanged.
- Native AI response parser rejects malformed finish metadata, malformed tool-call/refusal fields and unsupported or malformed Anthropic content blocks rather than publishing partial text as a successful transformation. Thinking/redacted-thinking blocks remain ignored. Added one Rust regression test covering these cases.
- Settings editor explicitly distinguishes default profiles, independent overrides, inherited settings and disconnected monitors. Resetting an override requires confirmation, and a deleted disconnected override disappears from the selector after leaving it. The current disconnected draft remains editable until the user switches away; no automatic deletion of stored overrides occurs.
- An already dispatched context/call action keeps a nonprivate completion or cancellation receipt after a native confirmation changes focus, without restoring stale selection or action controls. A saved path becomes generic “File saved” after blur; errors become a generic retry message. Hiding/revealing the panel still revokes delayed receipts and pre-dispatch validation still prevents stale dispatch.

Verification: 646/646 dependency-free JavaScript mock assertions (panel 87, races 70, actions 67, history 90, settings 59, desktop 69, paths 34, files 78, AI 56, result 18, QR 18). Three mock DOM, eight asset and five backend checker self-checks passed. All ten UI pages, 95 registered/annotated commands, 108 literal invoke/argument lists, 630 literal DOM references and 20 local asset references checked. One new Rust test function remains unexecuted. Rechecked local environment: Node is available; Cargo/rustc and PowerShell are absent, and direct GitHub Git access fails DNS resolution. Native compilation, dependency resolution, actual WebView2 layout, mixed-DPI/hardware and external clipboard coexistence require the authorized Windows verification. No CI/workflow files created or executed; no runner requested. Original acceptance checklist remains open.


## History draft recovery, image replacement consent and conversion result identity — 2026-12-02

Baseline `cfc46de`; source/test head `db3b3eb`.

- History retention drafts survive transient IPC/read failures when the authoritative limits are unchanged. Confirmed saves and changed persisted policies remain authoritative. Invalid history revision/storage acknowledgements fail closed. The optional Windows history preview cannot load or restore items when its details section is collapsed, including before a queued toggle event; responses are bounded to the native preview limits.
- Contextual image actions and selected-path image actions require explicit confirmation before replacing a nonempty image utility selection. Declining preserves the current batch and reports cancellation. The source and native revision are rechecked after approval; saved files remain on disk. Four async file/Explorer handoff operations move their owned lease into the blocking worker so an abandoned IPC future cannot release it prematurely. Added one Rust regression for current-batch identity and replacement eligibility.
- Image processing returns a separate operation ID on both completion and pre-processing cancellation, including when no export token exists. The web UI validates exact operation identity, saved paths, sizes, completion counts and preservation semantics. Unbound partial cancellation outputs are informational only; existing committed outputs survive cancellation before processing begins. Successful output reveal reports its outcome.

Verification: 651/651 dependency-free JavaScript mock assertions (panel 88, races 70, actions 67, history 93, settings 59, desktop 69, paths 34, files 79, AI 56, result 18, QR 18). Three mock DOM, eight asset and five backend checker self-checks passed. All ten UI pages, 95 registered/annotated commands, 108 literal IPC invoke/argument lists, 633 literal DOM references and 20 local asset references checked. One added Rust test remains unexecuted. Native compilation, dependency resolution, actual WebView2 layout, mixed-DPI/hardware and external clipboard coexistence remain unverified. No CI/workflow files created or executed; no runner requested. Original acceptance checklist remains open.


## Image encoder compatibility, media snapshots and result publication — 2026-12-02

Baseline `70d831e`; source/test head `04ca8ce`.

- Normalize high-bit-depth and grayscale input for 8-bit RGB(A) WebP/BMP encoders. PNG retains supported integer precision; floating-point input is converted to 16-bit. The editor explains precision conversion and the scope of lossless encoding. Added a Rust regression covering high-bit-depth/grayscale round trips and float-to-PNG conversion.
- Reject malformed media-session snapshots rather than offering ambiguous play/pause or unbound fallback actions. Valid speaker controls remain independently available, and a later valid media snapshot restores playback controls. A genuine absent session retains the existing generic system-key fallback.
- Validate text at the shared native result publication boundary and before conditional clipboard replacement. Embedded NUL and results above the 512 KiB UTF-8 limit cannot replace a previously reviewed result. The result editor rejects malformed/oversized IPC responses and recovers on reload. Added a Rust regression for publication rejection and exact byte limits.

Verification: 657/657 dependency-free JavaScript mock assertions (panel 88, races 73, actions 67, history 93, settings 59, desktop 69, paths 34, files 79, AI 56, result 21, QR 18). Three mock DOM, eight asset and five backend checker self-checks passed. All ten UI pages, 95 registered/annotated commands, 108 literal IPC invoke/argument lists, 633 literal DOM references and 20 local asset references checked. Two new Rust regression tests remain unexecuted. Local tool check confirms Node is available, Cargo/rustc and PowerShell are absent. Native compilation, dependency resolution, actual WebView2 layout, mixed-DPI/hardware and external clipboard coexistence remain unverified. No CI/workflow files created or executed; no runner requested. Original acceptance checklist remains open.


## URL eligibility, clipboard epochs, image output recovery and accessible calendar — 2026-12-02

Baseline `891cb28`; source/test head `c1a4901` (six source/test commits).

- Core URL and translation actions now share exact eligibility checks: reject blank/NUL or oversized translation input and invalid language tags; reject empty URL userinfo, distinguish GitHub-wide routes from repository paths, and normalize clone URL suffixes for repository shortcuts. The selected browser remains configurable; shortening is still optional.
- QR preview offers an explicit reload after a failed native read or image decoding failure. Copy/save controls remain disabled until a current decoded preview is available and while another operation is active.
- Pending clipboard-history writes carry both capture and history generations as well as policy identity. Explicit refresh runs through the same commit gate as capture-policy transitions, so an obsolete queued write cannot become eligible after refresh or pause/resume.
- Image processing preserves the previous committed native output until a replacement is published, with exclusive native operation leases. On a failed/lost response the editor rechecks the previous native token before restoring actionable controls. If identity cannot be verified it shows prior paths as informational only; it does not pretend a new conversion succeeded. Cancellation without completed outputs or per-file failures preserves the prior result for the same batch. A completed replacement with no saved outputs revokes the prior result.
- Panel snapshots reject unknown sources/kinds, invalid clipboard sequences, missing native interactivity, overlong previews and call controls without a target. Malformed snapshots clear private previews and actionable controls; valid polling recovers them.
- Calendar uses one tab stop per displayed month. Arrow keys, Home/End, PageUp/PageDown and Shift+PageUp/PageDown navigate days, weeks, months and years, including leap-month clamping and date boundaries.

Verification: 687/687 dependency-free JavaScript mock assertions (panel 88, races 86, actions 67, history 93, settings 59, desktop 79, paths 34, files 82, AI 56, result 21, QR 22). Three mock DOM, eight asset and five backend checker self-checks passed. All ten UI pages, 96 registered/annotated commands, 109 literal invoke/argument lists, 635 literal DOM references and 20 local asset references checked. Six new Rust regression test functions are present but unexecuted. Source review is not native execution or WebView2 layout validation. Cargo/rustc and PowerShell unavailable; Windows build, dependency resolution and lockfile, mixed-DPI/hardware and external clipboard coexistence remain unverified. No workflow files or CI runs created; no runner requested. Original acceptance checklist remains open.


### Native availability, geometry and action planning hardening (2026-12-02)

- Media distinguishes a successful query with no session from a failed native query; failed queries revoke stale metadata and playback actions, without disabling independent speaker controls.
- Call and countdown state machines now live in the independent core and receive an explicit monotonic clock. The Windows adapter uses GetTickCount64 rather than wall time; stale timer tokens, rounding, pause/resume and exactly-once expiry are covered by deterministic source tests.
- Work areas must be nonempty and contained in the physical monitor before panel, utility or process-origin placement. Removing a shell reservation obtains fresh work-area geometry. Invalid panel geometry revokes the retained context and hides the panel; unavailable geometry/DPI remains visible in settings. Settings loading is independent of monitor enumeration failure. Keyboard selection prioritizes the cursor monitor, then the focused monitor.
- Custom-action matching and synthetic preview apply input-dependent plan validation (rendered URL review, encoded GET size, exact program arguments, nonempty copy, reviewable RPC arguments, identifiable shortcut target). Native custom URL dispatch uses the same reviewed plan. Ambiguous empty URL userinfo is rejected in HTTP/AI endpoints; hidden action names cannot become actionable.

Verification: 694/694 dependency-free JavaScript mock assertions (panel 88, races 90, actions 67, history 93, settings 62, desktop 79, paths 34, files 82, AI 56, result 21, QR 22). Three mock DOM, eight asset and five backend checker self-checks passed. All ten UI pages, 96 registered/annotated commands, 109 literal invoke/argument lists, 635 literal DOM references and 20 local asset references checked. Rust regression tests are present but unexecuted. Windows compilation, native behavior, dependencies/lockfile, mixed-DPI hardware and clipboard coexistence remain unverified. No CI workflows created or run; no runner requested. Original acceptance checklist remains open.


### Recovery, history snapshot and SDK protocol checkpoint (2026-12-02)

- Utility placement re-resolves the requested monitor and chooses a valid current work area/DPI (invoking monitor, cursor, primary, then any available valid monitor). Settings alone may use ordinary OS placement if no usable monitor geometry can be established; other utilities report the failure rather than position against invalid coordinates. Process launch hints share the validated destination selection.
- History list/search and detail responses are checked against the native revision again before publication. A changed revision discards the old rows/details and allows a subsequent poll to retry. Oversized previews and invalid timestamp bounds are rejected in the UI.
- Shared pure core RPC request/response functions validate method, context encoding and both serialized byte budgets. Custom action eligibility uses the actual encoded RPC request; matching, synthetic preview and native dispatch use the same HTTP consent/destination plan and native dialog bounds.
- Added a disabled two-method example manifest and a UTF-8 Python reference process with bounded input/output and JSON-RPC error handling. Python protocol smoke tests exercise Unicode under a non-UTF-8 console encoding, literal paths, invalid requests/params, oversize input, escaped payloads and manifest compatibility. No plugin executable has been packaged or installed.

Verification: 699/699 dependency-free JavaScript mock assertions (panel 88, races 90, actions 67, history 98, settings 62, desktop 79, paths 34, files 82, AI 56, result 21, QR 22); 16 checker self-checks passed. All ten UI pages, 96 registered/annotated commands, 112 literal IPC argument lists, 636 DOM references and 20 local asset references checked. Eight Python unittest methods passed using local Python, with the tested script, manifest and test file Git blob hashes verified against the committed versions. Five new Rust regression test functions plus the updated native HTTP test are unexecuted; Cargo/rustc unavailable. Windows compilation, native plugin process and WebView2 behavior, dependency lockfile, mixed-DPI hardware and clipboard coexistence remain unverified. No workflow files or CI runs created; no runner requested. Original acceptance checklist remains open.

## Final MVP source-scope gate — 2026-12-02

Reviewed source baseline: [`c1efa8f`](https://github.com/lgg/opensill/commit/c1efa8f9319ed34e4da2dac650ad20ccfffe20b5). The issue #1 required feature families and support features are mapped to concrete source entry points and UI surfaces in [WINDOWS-ACCEPTANCE.md](WINDOWS-ACCEPTANCE.md). No missing mandatory feature family or additional source blocker was identified in this targeted review. The feature implementation phase is closed for the first native build candidate, not an assertion that the source compiles or that the product passes acceptance. Changes from here should be driven by native build failures and reproducible acceptance defects, not open-ended speculative hardening.

Re-executed 699 JavaScript mock assertions (88 panel, 90 panel races, 67 action editor, 98 history, 62 settings, 79 desktop, 34 paths, 82 files, 56 AI, 21 result, 22 QR), 16 checker self-checks, 96 registered/annotated commands, 112 literal IPC argument lists, 636 DOM references and 20 local asset references across ten pages. Eight Python SDK subprocess test methods passed locally against the three files with matching Git blob hashes. Cargo, rustc and PowerShell are unavailable in the current environment; native compilation and Rust tests have not run. No CI workflow or run created; no runner requested. Issue #1 original acceptance boxes remain unchecked.
