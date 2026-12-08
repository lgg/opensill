# Implementation status and Windows acceptance

This document records source implementation and validation separately. The requirements remain in [MVP.md](MVP.md) and [issue #1](https://github.com/lgg/opensill/issues/1). Do not close acceptance items on source inspection alone.

## Published portable preview — 2026-12-08

[v0.2.2](https://github.com/lgg/opensill/releases/tag/v0.2.2) was successfully published from exact source [`2a43fbd`](https://github.com/lgg/opensill/commit/2a43fbdfb67d5d2a53ab3919e7ea55ae94ba9a35) by [run 48037435364](https://github.com/lgg/opensill/actions/runs/48037435364). The job log confirms pinned checkout, CI monitor/release-contract self-tests, version and tool preflight, UI contract, locked workspace tests, portable build, PE/privacy scan and publication. The release contains one Windows x64 portable EXE (41,623,552 bytes); GitHub's uploaded asset SHA-256 matches the build log: `8fe10613a766abf28688e4d79a3c80c685e77967caa3a3f7f536704c9e84a904`. The release includes the redesigned preferences and per-profile pins. Subsequent dock refinements in [PR #5](https://github.com/lgg/opensill/pull/5) are not in this binary. Manual acceptance remains open in #1.

## Integrated dock follow-up — 2026-12-08

PR #5 merged into master at [`48f797b`](https://github.com/lgg/opensill/commit/48f797b6a10fd471d6df33702772c5a5bc5ce99c). The exact code candidate [`22548bf`](https://github.com/lgg/opensill/commit/22548bf309a125c213e400c15fb55360ef0a62ee) passed [Windows verification 48039656307](https://github.com/lgg/opensill/actions/runs/48039656307): monitor/release-contract self-tests, pinned checkout, locked UI contract, workspace tests and desktop build. Only README/contribution/status/roadmap documentation differs between the verified candidate and merge. No repeat CI is necessary for this evidence record. Local evidence: 788 UI assertions, 24 checker self-tests, 48 icon names, nine layout-only Chromium fixtures, and four mutation checks that rejected removal of the hidden-action guard, identity layout, pin ordering and playback focus identity. These follow-up fixes are integrated but not in the published v0.2.2 EXE. Real-device acceptance remains open in #1.

## Historical integrated implementation — earlier checkpoint, 2026-12-08

Final locked Windows verification [47525644973](https://github.com/lgg/opensill/actions/runs/47525644973) completed successfully on 2026-12-05 at exact source [`4e3b072`](https://github.com/lgg/opensill/commit/4e3b072f012e13a7b5957aef84d38bcaef8033c1). The actual job log confirms pinned checkout, tracked Cargo.lock, installed-tool preflight and PASS for all six stages: UI contract, Core tests, Desktop check, Desktop test check, Desktop tests and Desktop build. The prior-run test count printed by the workflow is not a count for this run. Formatting evidence is [47525024169](https://github.com/lgg/opensill/actions/runs/47525024169), with all 58 tracked Rust file blobs verified after formatting. No further build is needed for evidence-only documentation edits. This is automated verification of the quality candidate, not interactive acceptance or a new release.

The code-quality checklist in [#3](https://github.com/lgg/opensill/issues/3) is implemented and the native automated gate passed. Clipboard publication now requires the bounded privacy gate before preview/action/history publication; the older capture descriptions below are historical. [PR #4](https://github.com/lgg/opensill/pull/4) was merged into master at [`873e850`](https://github.com/lgg/opensill/commit/873e85051741dcc15329e6c0d2db087934aaf687); issue #3 is closed. No new release was published. Actual startup, hardware, provider and interoperability acceptance remain in [#1](https://github.com/lgg/opensill/issues/1) and the [Windows runbook](WINDOWS-ACCEPTANCE.md). Earlier dated checkpoints below describe their own historical source and verification state.

The final control audit corrected the action-editor mock DOM's no-op form reset in [`7e450b5`](https://github.com/lgg/opensill/commit/7e450b57f6b99b0675fe2b96bb8190a31687973f). Tests no longer manually clear form fields after the application reset; the fixture's defaults are restored by the mock, with direct assertions and self-checks. The full local mock suite passed 712 assertions and 21 checker self-checks. Deliberately removing the production reset caused the regression check to fail. The test-only change and documentation were the only differences after native verification; the Rust sources, application UI, dependencies and workflows were unchanged. No repeated native CI or release was needed. This evidence does not establish real-device acceptance.

## Current implementation

| Area | Source paths / behavior | Remaining acceptance |
|---|---|---|
| Displays | displays, display_listener, appbar, panel_context, settings; per-display preferences, native topology notifications plus polling, hardware identity cache, overlay/AppBar, keyboard target retention | Windows mixed DPI, portrait, negative coordinates, duplicate monitor models, unplug/dock/resume, work-area change, focus preservation, navigation, memory profiling |
| Text and URLs | core builtins; selected text via UIA, clipboard source, browser translation, configurable languages, URL open, QR, optional shortening, GitHub links | Real applications and browsers, private/unsupported UIA providers, browser selection and provider behavior |
| Files/images | files, clipboard_formats, winrt, core images; Explorer and copied paths, image tools, native clipboard image import, OCR, PDF | Explorer selection on Win10, file and format matrix, language packs, output correctness, malformed/large inputs |
| Developer | core transforms, terminal and custom action handlers; confirmed execution | Verify exact command and working directory across shells; cancellation, Unicode and argument quoting |
| Calls/music | media_state, calls, audio; shared timer, default communications mic, supported call shortcuts, native session metadata and playback, speaker level and mute | Devices, sessions and supported applications; never treat an unsupported shortcut as successful hangup |
| Desktop | desktop view, launchers, clock/calendar/timer, metrics, configurable panel widgets | Long-running use, tray-only lifecycle, wake/resume, user layouts |
| Clipboard | clipboard/listener/formats/write/history; sequence validation, privacy markers, bounded reads/retries, SQLite history for text/files/images/HTML/RTF, optional native history, previews and periodic retention | PasteBar/Flow Launcher coexistence, delayed-render owners, privacy markers, native history permissions, simultaneous writes, lock recovery |
| Custom actions/plugins | builtins, actions, plugin_rpc, plugin_job, manifest editor/import/export | Rule validation, exact target, consent, timeout/crash/child process cleanup, disabled import, malicious manifest review |
| AI | ai, preferences, keyring integration, per-provider configuration, loopback HTTP tests | Provider compatibility/authentication, credential storage, timeout/cancel and disclosure UX |
| Settings and UI | persisted profiles, appearance, widget order, source preferences, tray, local UI | Persistence, hotkeys, multiple panels and focus/accessibility on actual WebView2 |

## Historical MVP hardening checkpoint

- Clipboard capture, explicit writes and selection UIA use separate bounded native subprocess protocols; no clipboard writes on capture. History writes are separate and invalidated by capture/history generation changes.
- Display reconciliation isolates creation failures per monitor; autohide activates from the edge strip. Interactive duplicate launches are redirected to settings, without blocking native helper startup.
- A single panel request retrieves configuration, media, timer and context; unchanged context is not retransmitted. Target HWND/PID tokens protect contextual dispatch. Audio sampling and updates are serialized.
- Explorer folder detection feeds the confirmed terminal working directory; JSON validation does not copy over clipboard contents. Pinned applications are saved locally and can be placed directly on selected panel profiles.
- Settings includes a copyable local diagnostic report with monitor dimensions, status, memory/CPU and capture counters; no clipboard text, filenames, credentials or monitor identifiers are included.

## Historical follow-up source audit

- Clipboard: lightweight context published before rich history capture; bounded retries for unchanged sequences; stale sequence rejection for file/image actions; alternate image encodings for explicit image processing; revision-driven history updates.
- Mixed DPI: common utility placement across all invoking monitors, including smaller displays and disconnected monitor fallback. Concurrent AI and file operations are guarded against reloading their input. Mouse wheel scrolls horizontal tool strips; short context previews are opt-in per profile.
- Media: application identity and supported controls checked before dispatch. Keyboard chords use SendInput with failure reporting and partial-release cleanup rather than silent keybd_event success.
- Explorer: bounded subprocess cleanup and exact-target checks. Custom file-extension rules support copied file lists and bounded non-recursive file placeholders, with disclosure confirmation for HTTP/RPC.
- AI: fixed an out-of-scope provider variable in the response parser; distinct instruction and data roles; provider controls locked while an operation is pending.

## Additional source hardening

- Clipboard: configurable retained item count, age and payload budget, persisted independently of recording opt-in; explicit full-text/path search without an additional plaintext index. Capture snapshots are tagged by generation; stale native reads are cancelled when the owner, focus or capture settings change; clipboard sequence is sampled under the native lock after delayed rendering and checked again before publication. Optional rich history capture has a shorter timeout than lightweight capture.
- Panels: optional CPU/RAM and countdown widgets, Windows history shortcut hidden by default, profile inheritance/reset, optimistic settings editor token to reject concurrent edits. Matching custom actions are cached across panels without retaining raw selection text; background loops share immutable settings snapshots.
- Native audio endpoint calls use their own supervised worker; media publication remains inside the worker serialization gate. All external action confirmations share one native dialog guard.
- Text: local whitespace/case/line-ending actions, explicit AI spelling/rewrite presets; path and text operations run outside synchronous IPC. Multiline Windows paths no longer classify as a single path.
- Plugin manifests: bounded imports and atomic non-overwriting exports; errors opening a plugin result utility are returned to the caller.
- A local Windows verification script is available at `scripts/verify-windows.ps1`. It only invokes already-installed tools, never creates a workflow or launches the interactive application.

## Pre-CI source audit

See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md) for the defect register, fixes, and Windows acceptance gate. The source review is not evidence of a successful native build.

## Known limitations and outstanding work

- Windows-native code has not been compiled or run in the current environment. Rust test code is present, but passing Rust tests and a working executable are not established. Resolve compiler and dependency errors and produce a lockfile from a successful local resolution.
- UIA selection availability depends on the application's accessibility provider; no simulated Ctrl+C fallback. Current clipboard remains available independently.
- Windows delayed-rendered clipboard data and UIA calls are isolated in supervised helper processes. The host discards timed-out workers and starts new ones when needed; no unbounded process-exit wait. Verify actual Windows clipboard lock recovery, UIA recovery and coexistence under stress. Media, OCR and native Windows history WinRT calls also use supervised workers with timeouts; a timed-out side effect is not automatically repeated. Cross-process UIA selections are accepted only when the focused and enclosing elements can be traced to the foreground window, with exclusions and password checks on that ancestry. Some providers may still fail closed; clipboard remains available. History payloads are capped at 8 MiB, explicit image input at 64 MiB with dimension/decoded-size bounds; large or unsupported formats may be rejected.
- Native Windows history requires OS capability/permission; own history is optional and disabled by default on restart. External clipboard manager coexistence is not yet demonstrated.
- AppBar reservation, monitor identity behavior and focus restore require real Windows verification. Fallback identity may be ambiguous when hardware identifiers are unavailable.
- External RPC plugins are trusted local executables, not sandboxed. Windows Job Objects limit process lifetime/child count after attachment, but launch and attachment are not atomic. A plugin that cannot be attached is rejected; no guarantee against hostile code.
- Native platform code is isolated from domain code; complete cross-platform trait/adaptor extraction and Linux/macOS implementations are future work. Licensing approval, installation/release packaging and registry signing remain separately tracked roadmap work.

## Local validation

1. From Windows PowerShell, run `powershell -NoProfile -File scripts/verify-windows.ps1` (or the individual commands in the README). The script checks existing tools, runs the UI contract, Rust tests/check and debug build; it does not install tools. After a successful dependency resolution, `-Locked` requires the existing lockfile.
2. Run `cargo run -p opensill-desktop` on Windows 10 22H2 x64 with WebView2.
3. Exercise all seven contexts, plus selected paths and confirmed command execution. Verify cancellation never executes a command or discloses text to a provider. Verify image output does not overwrite input.
4. Test single and multiple displays, differing DPI, vertical screen, negative origin, all edges, overlay/AppBar, dock/reconnect, suspend/resume and all profile modes. Verify source focus and keyboard navigation, including overflow.
5. Exercise clipboard text/files/PNG/DIB/HTML/RTF, opt-in and disabled history, delete/retention, private formats, large/invalid input and busy/delayed owners. Run alongside PasteBar and Flow Launcher; confirm capture alone does not write or replace clipboard.
6. Verify native music sessions, speaker slider, microphone endpoint, call timer and supported calls in actual applications; unsupported controls should remain unavailable.
7. Test external AI against a loopback mock first, then explicitly selected providers; confirm keys are not in JSON/UI logs and no outbound request occurs before approval. Test plugin enable/disable, imports, timeout and process cleanup.
8. Verify tray-only operation, restart settings, hotkeys, CPU and memory usage with several panels, and accessibility. Record exact OS/device details and failures in issue #1.

## Evidence at the source-review checkpoint

The dependency-free JavaScript contract was executed in the available JavaScript runtime against all ten UI pages: 111 literal command references and 308 literal DOM ID references matched 95 registered Rust handlers. Mock panel, plugin lifecycle, history and settings scenarios passed (32, five, nine and eight reported checks). Dynamic command dispatch is additionally exercised by the mock scenarios. These are not a browser/WebView2 or Rust integration run.

Rust unit, HTTP mock and Windows worker timeout/restart/cancellation tests were added but not executed: this environment lacks Cargo/Rust and cannot run Windows. No GitHub Actions workflows were created or executed. Do not request a runner until the owner approves the transition to build/acceptance.

## Extended source checkpoint — 2026-11-30

Source baseline `723d73c`, implementation head `c70554d`.

- Custom actions and plugin editor: independent optimistic concurrency token; reload after conflict; disabled controls on initial read failure. Action keys include the complete rule version, so a stale panel button cannot launch a modified command. RPC confirmation includes arguments.
- Desktop: interactive local month calendar (month navigation, Today, date entry, leap years, keyboard navigation); CPU/RAM and countdown can be reordered per monitor; legacy six-widget configurations migrate to the expanded order. Late speaker/timer reads cannot undo a more recent user action; hidden utility windows stop polling.
- Displays: unavailable AppBar reservation is reported as overlay fallback. If tray and usable panels are unavailable, open settings instead of reviving a disabled panel. Disabled profiles suppress contextual actions. Native recovery still needs Windows testing.
- Clipboard history: reuse a lazy serialized SQLite connection, avoid unnecessary retention scans on reads and revision updates on idle maintenance, isolate recording opt-out from long history reads, serialize policy saves. Retention and opt-in remain independent.
- Files: up to 100 Explorer entries with explicit omission count, separate 20-image processing limit, no silent truncation, open/reveal/copy/terminal actions per item, folder-only query for terminal. Explicitly reject ambiguous Windows device names, alternate streams, trailing dots/spaces and parent traversal; this deliberately conservative policy is not a filesystem sandbox. Failed/empty path loads cannot overwrite clipboard.
- Images: OCR returns recognized text even when other images fail, reports empty images and per-image errors, enforces an aggregate text cap and bounded batch duration. Empty OCR never overwrites clipboard.

Validation: the dependency-free contract was executed in a JavaScript runtime against all ten UI pages: **95 registered handlers, 109 literal command references, 328 literal DOM references; 83 reported mock checks** (panel 33, actions 7, desktop 12, settings 8, paths 8, history 9, images 6). Rust regression tests were added for revised actions/settings, history connection and expiry, widget migration, safe paths, display recovery and OCR batching; they are not executed. Native compilation, dependency resolution, actual Windows behavior and resource measurements are not established. No GitHub Actions or runner were invoked. Issue #1 remains open; no acceptance checkbox was changed.

## Follow-up audit checkpoint — 2026-11-30

Source baseline `5f67a24`, reviewed/fixed head `f7a1f57`. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md) for the defect register. The follow-up corrects late UI responses and repeated toggles, URL origin checks, AI provider recovery/response parsing, stale selection, capture-policy/history commit races, media lock scope, AppBar notification, plugin import preview ownership, image batch revisions, settings path handling and hotkey registration races.

All 10 UI pages matched 95 registered Rust handlers (108 literal command references and 344 DOM references). 105 reported mock checks passed, up from 83. Rust regressions remain unexecuted. Windows compilation, dependency resolution, Cargo.lock, actual API behavior and performance are still unverified; CI and the real runner remain untouched. Issue #1 acceptance is not established by this checkpoint.

## Native adapter audit checkpoint — 2026-11-30

Source baseline `fff6e28`, corrected head `18f238d`. Fixed an actual Windows-only stale tray API reference, foreground monitor selection, AppBar failure handling, GUI PowerShell launch, incremental PDF generation, local output/OCR bounds, utility placement, hotkey retry, history opt-out under DB errors/long reads, and result/QR failure handling. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).

122 reported JS mock checks passed across all ten UI pages (95 registered handlers, 108 literal command references, 366 DOM references). Native Rust regression tests are written but not executed. No CI/runner invoked, no native build asserted. Acceptance remains pending.

## Capture and IPC audit checkpoint — 2026-11-30

Baseline `1cf73ee`, source head `4747827`. Capture starts paused when persisted settings cannot be read, unknown non-null clipboard owners cannot bypass exclusions, retained targets are scoped to invoking panel, failed IPC removes stale stateful controls, countdown notifications are generation-checked. Settings failure is surfaced to the user. Source contract verifies 95 annotated command definitions and 107 literal argument lists; all 129 UI mock checks and five checker self-tests passed. Native Rust regression tests are written but not executed. No CI or real runner invoked; compilation, Cargo.lock, dependency audit and native acceptance remain outstanding. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).

## Retention recovery and asynchronous state audit — 2026-11-30

Baseline `2593a78`, source head `27f2340`. Protect existing history from default-policy pruning when settings fail to load, expose storage availability, retain Windows history independently, revalidate UIA selection, release invalid shell reservations, serialize image-save dialogs and prevent mid-mutation panel snapshots. All 136 reported UI mock checks and five checker self-tests passed. 96 registered Rust commands / matching annotated definitions, 108 literal argument lists checked. Rust regression tests added but not executed. No CI or runner used, native acceptance pending. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).

## Native input and history retention checkpoint — 2026-11-30

Baseline `527bd45`, source head `f1617b8`. Serialize native key injection, recheck exact target at send time, invalidate image state after failed reload, apply history retention transactionally and retry failed policy cleanup before reads. All 140 reported UI mock checks and five checker self-tests passed. 96 registered Rust handlers / matching annotated definitions and 108 literal IPC argument lists verified. Rust regression tests added but not executed. No CI/runner invoked; actual build, resolved dependency audit and native acceptance remain outstanding. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).

## Worker framing, target identity and audio error checkpoint — 2026-11-30

Baseline `c4d291c`, source head `3230b9b`. Reject truncated worker frames/late replies, carry the verified HWND/PID through asynchronous actions, invalidate uncertain media state after native errors, and recheck local paths after confirmation. 145 reported mock UI checks and five checker self-tests passed; all 96 registered IPC definitions and 108 literal argument lists checked. Rust regression tests added but not executed. CI/runner not used; actual compilation, dependency resolution and native acceptance remain outstanding. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).

## AppBar registration, plugin pipe and path recovery checkpoint — 2026-11-30

Baseline `d83f505`, source head `ae00da3`. Protect registration from reentrant invalidation, terminate plugin on oversized/broken output, handle thread creation failures, validate shortener output, and support retry of selected-path loading without exposing stale data. All 149 reported mock UI checks and five checker self-tests passed; 96 command definitions and 108 literal IPC argument lists verified. Rust tests written but not executed; native compilation and dependency resolution remain outstanding. No CI or runner used. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).

## Clipboard opt-in and decode bounds checkpoint — 2026-11-30

Baseline `069974b`, source head `af81531`. New clipboard sequence required for recording eligibility; exclude the opt-in baseline and preserve generation across retries. Explicit deletion on an open database no longer depends on successful automatic retention cleanup. Share bounded decoding across clipboard image previews and explicit image tools. All 149 reported mock UI checks and five checker self-tests passed; 96 command definitions and 108 literal IPC argument lists verified. Independent SQLite reproduction passed; Rust regression tests written but not executed. No CI or runner used. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).

## History recovery and unknown-sequence privacy checkpoint — 2026-11-30

Baseline `60230bb`, source head `98c92c1`. Clear stale history detail and search results, retry reads after temporary failure even at unchanged revision, conservatively establish unknown opt-in sequence baseline, and reject clipboard image reads with changed owner or unavailable sequence. All 153 reported mock UI checks and five checker self-tests passed; 96 command definitions and 108 literal IPC argument lists verified. Rust regression test extended but not executed. No CI/runner used. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).

## AI configuration and desktop recovery checkpoint — 2026-11-30

Baseline `d51cfb9`, source head `227d65b`. Preserve unsaved AI settings on cancelled switch, invalidate obsolete AI output, reject ambiguous endpoints, recover desktop polling after drag or errors, recheck executable after consent and restrict manifest export to .json. All 162 reported mock UI checks and five checker self-tests passed; 96 command definitions and 108 literal IPC argument lists verified. Rust tests written but not executed. No CI/runner used. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).

## Native clipboard revalidation and media identity checkpoint — 2026-11-30

Baseline `1cc16e3`, source head `fb5cdc0`. Require successful privacy revalidation before fallback history persistence, validate media app identity, suppress unbound per-session controls, bound display metadata. All 165 reported UI mock checks and five checker self-tests passed; 96 command definitions and 108 literal IPC argument lists verified. Two Rust tests added but not executed. No CI/runner used. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).

## Image output budget and window lifecycle checkpoint — 2026-11-30

Baseline `6aad38e`, source head `3f41021`. Bound encoded output writes and seeks, enforce PDF budget through trailer and avoid duplicate JPEG stream, reject late picker results and restore hidden settings recovery, clear frozen context on panel hide/destroy. All 165 reported UI mock checks and five checker self-tests passed; 96 command definitions and 108 literal IPC argument lists verified. Four Rust tests added but not executed. No CI/runner used. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).

## Lossless transforms and retention recovery checkpoint — 2026-11-30

Baseline `3bfa264`, source head `c925d80`. Preserve JSON tokens, enforce copy-compatible transform limits, reject ambiguous HTTP URLs, require loaded retention policy before destructive edits and recover actual limits after partial save failures. All 171 reported UI mock checks and five checker self-tests passed; 96 command definitions and 108 literal IPC argument lists verified. Three Rust regression tests added but not executed. No CI/runner used. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).

## Plugin deadlines and text response checkpoint — 2026-11-30

Baseline `f874851`, source head `890cf67`. Observe broken RPC input promptly, enforce response deadline, reject unusable HTTP/plugin text and malformed percent escapes, bind typed AI keys to the edited endpoint, disable empty-result copying. All 174 reported mock checks and five checker self-tests passed; 96 command definitions and 108 literal IPC argument lists verified. Rust tests written but not executed. No CI/runner used. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).


## Explorer, clipboard Unicode and launcher recovery checkpoint — 2026-11-30

Baseline `52b4bbb`, source head `c8482e4`. Harden Explorer output supervision, revalidate image batch after picker, retain valid OCR results, recover diagnostics and quick-app UI, reject ambiguous custom URL routes and unfinished editor drafts, revalidate actual local directory, clear stale panel focus state, reject malformed clipboard Unicode independently of other formats, and enforce atomic launcher mutation preconditions. All 188 reported UI mock checks and five checker self-tests passed; 96 registered command definitions, 108 literal IPC argument lists, 109 literal IPC names and 414 DOM references verified. Rust tests written but not executed. No CI or runner used, no Windows acceptance asserted. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).


## Selection consistency, history recovery and native deadlines checkpoint — 2026-11-30

Baseline `f9ec57c`, source head `3215eb7`. Revalidate UIA selection text and ancestry, invalidate stale history after IPC failure while preserving known opt-out, distinguish null media session from broker failure, recover from initial display enumeration errors, publish only initialized valid metrics, and enforce remaining OCR time budget with cancellation on utility closure. All 194 reported UI mock checks and five checker self-tests passed on the UI source at `7fcda16`, unchanged by the subsequent OCR/IPC commit; 96 registered command definitions and 108 literal argument lists verified. Four new Rust tests written but not executed. No CI/runner used. Native compilation and Windows acceptance remain pending. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).


## Native action dispatch and file utility revision checkpoint — 2026-12-01

Baseline `42c63fa`, source head `049dfab`. Custom actions derive native inputs from the reviewed current context rather than trusting webview payloads. Image and selected-path utilities reject stale publication after closure/replacement; selected-path UI validates its token. Executable launchers validate local working directory and canonical extension. All 199 reported mock UI checks plus five checker self-tests passed; 97 registered Rust commands and 109 literal argument lists verified. Four new Rust tests written but not executed, including one Unix-only test. No CI/runner used. Native compilation and Windows acceptance remain pending. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).


## Clipboard sequence, AppBar and settings recovery checkpoint — 2026-12-01

Baseline `8b8bcb7`, source head `8e092f7`. Fail closed when clipboard sequence is unknown; recheck observed owner/sequence before a worker read, verify privacy markers after delayed rendering and revoke a matching private preview. Preserve reentrant AppBar geometry invalidation. Do not invalidate capture/history epochs for unrelated settings edits; invalidate stale editor state after failed reload. All 202 reported mock UI checks and five checker self-tests passed; 97 registered Rust commands and 109 literal argument lists matched. Four new Rust tests written but not executed. No CI/runner used. Native compilation and Windows acceptance remain pending. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).


## History budget and utility lifecycle checkpoint — 2026-12-01

Baseline `9d9055a`, source head `fb29227`. Reject individually oversized history records before insertion and prune them before cumulative limits; the old and corrected SQL behavior was reproduced in local SQLite. Clean up failed utility windows and unpublished AI/QR/result payloads. Retain recovery access after implicit last-window closure and transient monitor enumeration failures. 202 mock UI checks and five checker self-tests passed; 97 registered Rust handlers and 109 literal argument lists matched. Three new Rust tests written but not executed. No CI/runner used. Native compilation and Windows acceptance remain pending. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).


## Initial retention recovery and media/polling checkpoint — 2026-12-01

Baseline `a1ef687`, source head `25c76a2`. Explicit history deletion no longer requires successful initial automatic retention; ordinary reads still enforce it. Reject changed media session targets, isolate background widget errors from action status, and count history write failures. Independent SQLite check passed; 204 mock UI checks, five checker self-tests, 97 Rust handlers and 109 literal IPC argument lists matched. Two new Rust tests written but not executed. No CI/runner used. Native compilation and Windows acceptance remain pending. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).


## Legacy history erasure and document/extension validation checkpoint — 2026-12-01

Baseline `b03c25b`, source head `4761fd9`. Explicit full history clear bypasses legacy decoding and atomically erases both schemas; independent SQLite reproduction passed. Document launch checks the canonical extension and reviewed target. JSON classification no longer unquotes non-path inputs. Failed extension reload invalidates the stale editor. 207 mock UI checks, five checker self-tests, 97 Rust handlers and 109 literal IPC argument lists matched. Five Rust tests written but not executed, including one Unix-only case. No CI/runner used. Native compilation and Windows acceptance remain pending. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).


## Focus lifecycle and image cancellation checkpoint — 2026-12-01

Baseline `9475e65`, source head `7244644`. Revalidate frozen focus and exact context slot; suppress context on obsolete/hidden panels, hide before destruction, and guard shutdown. Stop future image output publication after batch invalidation, preserving completed outputs. Clear selection/action preview immediately on blur and reject late replies. All 211 mock UI checks, five checker self-tests, 97 Rust handlers and 109 literal argument lists matched. Three Rust tests written but not executed. No CI/runner used. Native compilation and Windows acceptance remain pending. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).


## Allocation safety, action dispatch and recording baseline checkpoint — 2026-12-01

Baseline `d50f9b4`, source head `4a20774`. Initialize native clipboard allocation padding before ownership transfer; reject delayed context-validation replies after UI invalidation; refresh rejected media-session capabilities; establish missing opt-in baselines on ineligible observations; retain the masked AI key for retry only when storage fails. 217 mock UI checks, five checker self-tests, 97 Rust handlers and 109 literal IPC argument lists matched. All 33 desktop Rust modules searched for changed recording_ticket calls. Two new Rust regression tests written but not executed. No CI/runner used. Native compilation and Windows acceptance remain pending. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).


## Monitor and retention failure recovery checkpoint — 2026-12-01

Baseline `24b3c4e`, source head `64b150e`. Revoke stale monitor context when enumeration is unavailable; invalidate history rows/detail before retention mutation; notify history readers on failed periodic cleanup. Independent SQLite failure/recovery reproduced. All 221 mock UI checks, five checker self-tests, 97 Rust handlers and 109 literal argument lists matched. Two new Rust tests written but not executed. Local toolchain absent and Rust distribution endpoint DNS inaccessible. No CI/runner used. Native compilation and Windows acceptance remain pending. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).


## Manifest and action eligibility checkpoint — 2026-12-01

Baseline `04240d0`, source head `70f16ea`. Keep exported manifests within the import size limit (compact fallback); align text transform and shortener action visibility with actual input budgets; reject forward-slash UNC paths in local action planning. Independent boundary check passed; 221 mock UI checks, five checker self-tests and static IPC checks passed. Four new Rust tests written but not executed. No CI/runner used. Native compilation and Windows acceptance remain pending. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).


## Migration and canonical validation checkpoint — 2026-12-01

Baseline `fb7c34e`, source head `b37e6f1`. Preserve newer history duplicates during legacy migration, enforce normalized URL size limits, and align dotfile extension eligibility and native allowlists. Independent SQLite and Node reproductions passed. All 221 mock UI checks, five checker self-tests and static IPC checks passed. Three Rust tests written but not executed. No CI/runner used. Native compilation and Windows acceptance remain pending. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).


## Legacy migration and actual assertion counting checkpoint — 2026-12-01

Baseline `b17c38b`, source head `f5daccf`. Migrate one legacy payload at a time while preserving transactional rollback and ordering; align quick-launch path and AI model validation with runtime constraints; report actual mock assertion counts. Independent SQLite rollback/order reproduction passed. 236 actual mock assertions, five checker self-checks and static IPC checks passed. The previous manual total undercounted by 15; no 15-test addition is claimed. Three new Rust tests written but not executed, plus expanded quick-launch test. No CI/runner used. Native compilation and Windows acceptance remain pending. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).


## History expiry checkpoint — 2026-12-01

Baseline `82eb4fb`, source/test head `8a81cc8`. Hide expired local history previews/details even without a database revision change; revalidate storage and reject late expired list/detail responses. Eight new mock assertions; negative-control test failed on the baseline and passed after the correction. All 244 mock assertions, five checker self-checks and static IPC checks passed. No Rust source changes, CI or runner used. Native compilation and Windows acceptance remain pending. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).


## Settings round-trip and deletion recovery checkpoint — 2026-12-01

Baseline `05967a0`, source/test head `c704a9e`. Settings persistence uses compact JSON fallback within the shared read/write budget. History deletion invalidates displayed private data before IPC and revalidates after acknowledgement loss. Six new mock assertions; negative-control test failed on baseline and passed on corrected code. All 250 mock assertions, five checker self-checks and static IPC checks passed. One Rust regression written, not executed. No CI or runner used. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).


## Monitor-aware launch and review checkpoint — 2026-12-01

Baseline `e178128`, source/test head `7e5cea3`. Explicit terminal, pinned application, configured browser, custom Program and Explorer reveal launches use the invoking monitor's current work area through a shared Windows native launcher. New direct GUI processes additionally have a bounded, best-effort placement fallback; it never deliberately follows delegated/existing instances and abandons placement on subsequent input, process/window changes or monitor disappearance. Default shell associations and console hosts are not guaranteed to honor placement. Command confirmation rejects invisible/reordering characters without silently changing the command; optional explain/review code actions open the existing AI utility. All 253 mock UI assertions and five checker self-checks passed; static IPC checks passed. Seven new Rust regression tests written, not executed. Native build, lockfile, real Windows acceptance and performance remain pending. No CI or runner used. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).


## Optional link services, path actions and clipboard output checkpoint — 2026-12-01

Baseline `1320899`, source/test head `db12e1d`. URL shortening is configurable (is.gd, v.gd, disabled; preserves existing is.gd default), with provider-bound explicit consent and response validation. Native file/folder pickers and validation are integrated into settings; unchanged disconnected paths do not prevent unrelated edits. Custom actions support a single selected textual path as well as native copied file lists and hide single-file templates when their required input is unavailable. Computed text (transforms, shortening and custom Copy templates) uses a guarded writer with native clipboard sequence and owner checks under OpenClipboard; on a mismatch/unavailable version, open a result utility for explicit manual copy. GUI placement fallback now compares the monitor handle, device, bounds and work area across its bounded lifetime. All 272 mock UI assertions and five checker self-checks passed; static IPC checks passed. Twelve Rust test functions written (one earlier shortener test replaced), not executed. Native compilation, dependency resolution, lockfile, mixed-DPI placement and real clipboard manager coexistence remain unverified. No CI or runner used. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).


## Utility workflow and native result identity checkpoint — 2026-12-01

Baseline `09bb397`, source/test head `4b0e2f3`. Default Windows associations (including the default browser) receive a best-effort monitor hint; quick-launch terminal uses the configured local working directory or home. Custom actions distinguish selected text from clipboard context and expose path/image-presence triggers, without giving plugins raw clipboard image bytes. Desktop commands and AI configuration can be used without captured input; opening an existing AI editor preserves its draft unless replacing it is explicitly confirmed. Conversion preserves image dimensions by default; optional resizing, format-specific quality, batch ordering/removal and output reveal are implemented. OCR and shared result copying are bound to native result identities and preserve exact text; obsolete results cannot be copied automatically. All 309 mock UI assertions and five checker self-checks passed; static IPC checks passed. Thirteen Rust test functions added, not executed. Native build, lockfile, mixed-DPI placement, real Windows acceptance and performance remain pending. No CI or runner used. See [PRE-CI-AUDIT.md](PRE-CI-AUDIT.md).


## Startup privacy, OCR language selection and native launch checkpoint — 2026-12-01

Baseline `47e958a`, source/test head `ba827c6`. Persist independent startup choices for clipboard and selected-text capture; existing settings retain prior defaults and history remains separately opt-in. The tray can pause/resume either source without a panel. Installed Windows OCR languages are enumerated through the bounded WinRT worker, and each OCR batch may use an explicit installed language or the Windows profile preference. Display inventory exposes physical origins/work areas for mixed-DPI troubleshooting; unavailable topology hides panels and releases reservations without destroying windows. Utility transfers preserve the prior logical client size rather than relying on physical dimensions during a DPI transition. File reveal uses Shell PIDL selection instead of ambiguous Explorer arguments; Explorer owns the resulting window placement. Program/RPC/terminal approvals include resolved executable/working-directory paths and reject changed targets before launch. Bound native approval size and serialize AI credential/provider mutations. All 319 mock UI assertions and five checker self-checks passed; static IPC checks passed. Twelve new Rust test functions written, not executed. Native compilation, dependency resolution, lockfile, real Windows acceptance and performance remain pending. No CI or runner used.


## Endpoint identity, clipboard representations and cancellable file processing — 2026-12-01

Baseline `3b607ea`, source/test head `87f5518`. Native microphone/speaker mutations carry a hashed endpoint identity and reject a changed default endpoint rather than silently acting on another device; generic system media-key fallback remains global. Clipboard history supports restoring original formats, copying exact plain text and copying file paths as text. Hiding the native history preview invalidates its old controls. Collapsed auto-hide strips are no longer interactive context surfaces; keyboard activation reveals them before taking focus, and disabled profiles reject contextual access even before display reconciliation. Image conversion, PDF export and OCR support cooperative cancellation tied to the active operation. Completed individual outputs and completed OCR results are retained; unfinished PDFs are not published. Image output staging uses the resolved local directory and rechecks destination identity before publication. All 338 mock UI assertions and five checker self-checks passed; nine new Rust regression tests written but not executed. Native compilation, dependency resolution, lockfile, real Windows acceptance and performance remain pending. No CI or runner used.


## Shared control consistency, AI request lifecycle and action consent — 2026-12-01

Baseline `a4cbfcf`, source/test head `c31f99e`. Native mute actions set the reviewed state explicitly; relative speaker volume steps use the live level of the reviewed endpoint. Play/Pause use explicit native commands when supported, with state recheck before a toggle-only provider fallback. Generic media keys remain system-wide. Call timers carry generation tokens, rejecting stale starts/stops on other panels. Panel render generations revoke detached controls, and the calendar refreshes its current-day marker without changing the selected date. AI submissions and copies are bound to an editor generation and individual request; cancellation or editor reload/closure invalidates results and checks cancellation before network dispatch. The UI displays only endpoint-scoped key availability, never a stored key. Custom action input budgets match dispatch limits; HTTP approval shows method and canonical configured destination including fixed query parameters. Manifest export stages at the resolved local directory and checks alias identity before publication. All 357 mock UI assertions and five checker self-checks passed; eight new Rust test functions plus a rewritten call-timer regression test are unexecuted. Windows compilation, dependency resolution, real WebView2, native integration and performance remain unverified. No CI or runner used.


## Native history previews, capture transitions and display lifecycle — 2026-12-01

Baseline `e8d4f1c`, source/test head `9f3ee56`. Windows history restore is bound to the current native preview token and listed item IDs; hiding/reloading or closing invalidates previous access, and restoration rechecks Windows history availability. Selection capture transitions serialize tray toggles, generation invalidation and publication, rejecting late worker status. Display wakeups coalesce without losing topology notifications; topology epochs invalidate prior monitor inventories and cached identities, reconciliation cannot reenter itself, and AppBar removal refreshes the current work area before overlay placement. Image batch reload preserves paths while rotating operation/OCR identities; temporary directory cleanup is moved outside the selection lock and off the window-destroy callback. Detached result buttons cannot reveal obsolete output paths. Hidden/disabled media and call widgets no longer receive unused native data; shared device, timer, call and quick-launch commands check the actual current caller and widget visibility. All 362 mock UI assertions and five checker self-checks passed; nine new Rust tests written, not executed. Native compilation, dependency resolution, real WebView2, shell integration, performance and acceptance remain unverified. No CI or runner used.


## Countdown, modal review revocation and native selected-file dispatch — 2026-12-01

Baseline `191fd30`, source/test head `f158a57`. Countdown starts/stops use the observed native generation, and detached pinned-app controls cannot dispatch. Custom actions revalidate the exact enabled rule, capture policy/generation and source profile after native approval; pending terminal approval checks directory settings and shutdown. AI request IDs are single-use per editor lifetime, and custom AI seeds recheck their rule after draft-replacement consent. Selected-file operations dispatch by native view token and row index rather than webview-supplied path strings; reload invalidates all prior rows, and unsupported/unrepresentable paths are omitted. All 368 mock UI assertions and five checker self-checks passed; five new Rust regression tests written, not executed. Native compilation and Windows hardware acceptance remain outstanding; no CI or runner used.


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


## First native build gate — 2026-12-03

Windows x64 automated verification [47099884848 attempt 2](https://github.com/lgg/opensill/actions/runs/47099884848/attempts/2) succeeded at `5ba8ebb`: UI, Core tests, desktop check, desktop test check, desktop tests and build. The evidence-only run verified the local EXE and exact Cargo.lock as described in [WINDOWS-ACCEPTANCE.md](WINDOWS-ACCEPTANCE.md). The lockfile is committed, locked verification and real hardware acceptance are still pending. No installer or public release produced. Earlier source-only status is historical.
