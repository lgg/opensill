# Implementation status and Windows acceptance

This document records source implementation and validation separately. The requirements remain in [MVP.md](MVP.md) and [issue #1](https://github.com/lgg/opensill/issues/1). Do not close acceptance items on source inspection alone.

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

## Current hardening checkpoint

- Clipboard capture, explicit writes and selection UIA use separate bounded native subprocess protocols; no clipboard writes on capture. History writes are separate and invalidated by capture/history generation changes.
- Display reconciliation isolates creation failures per monitor; autohide activates from the edge strip. Interactive duplicate launches are redirected to settings, without blocking native helper startup.
- A single panel request retrieves configuration, media, timer and context; unchanged context is not retransmitted. Target HWND/PID tokens protect contextual dispatch. Audio sampling and updates are serialized.
- Explorer folder detection feeds the confirmed terminal working directory; JSON validation does not copy over clipboard contents. Pinned applications are saved locally and can be placed directly on selected panel profiles.
- Settings includes a copyable local diagnostic report with monitor dimensions, status, memory/CPU and capture counters; no clipboard text, filenames, credentials or monitor identifiers are included.

## Known limitations and outstanding work

- Windows-native code has not been compiled or run in the current environment. Rust test code is present, but passing Rust tests and a working executable are not established. Resolve compiler and dependency errors and produce a lockfile from a successful local resolution.
- UIA selection availability depends on the application's accessibility provider; no simulated Ctrl+C fallback. Current clipboard remains available independently.
- Windows delayed-rendered clipboard data and UIA calls are isolated in supervised helper processes. The host discards timed-out workers and starts new ones when needed; no unbounded process-exit wait. Verify actual Windows clipboard lock recovery, UIA recovery and coexistence under stress. Cross-process UIA selections may be rejected by the conservative PID check; clipboard remains available. History payloads are capped at 8 MiB, explicit image input at 64 MiB with dimension/decoded-size bounds; large or unsupported formats may be rejected.
- Native Windows history requires OS capability/permission; own history is optional and disabled by default on restart. External clipboard manager coexistence is not yet demonstrated.
- AppBar reservation, monitor identity behavior and focus restore require real Windows verification. Fallback identity may be ambiguous when hardware identifiers are unavailable.
- External RPC plugins are trusted local executables, not sandboxed. Windows Job Objects limit process lifetime/child count after attachment, but launch and attachment are not atomic. A plugin that cannot be attached is rejected; no guarantee against hostile code.
- Native platform code is isolated from domain code; complete cross-platform trait/adaptor extraction and Linux/macOS implementations are future work. Licensing approval, installation/release packaging and registry signing remain separately tracked roadmap work.

## Local validation

1. Run `cargo test -p opensill-core`, `cargo check -p opensill-desktop`, `cargo test -p opensill-desktop` and `node tests/ui-contract.cjs`.
2. Run `cargo run -p opensill-desktop` on Windows 10 22H2 x64 with WebView2.
3. Exercise all seven contexts, plus selected paths and confirmed command execution. Verify cancellation never executes a command or discloses text to a provider. Verify image output does not overwrite input.
4. Test single and multiple displays, differing DPI, vertical screen, negative origin, all edges, overlay/AppBar, dock/reconnect, suspend/resume and all profile modes. Verify source focus and keyboard navigation, including overflow.
5. Exercise clipboard text/files/PNG/DIB/HTML/RTF, opt-in and disabled history, delete/retention, private formats, large/invalid input and busy/delayed owners. Run alongside PasteBar and Flow Launcher; confirm capture alone does not write or replace clipboard.
6. Verify native music sessions, speaker slider, microphone endpoint, call timer and supported calls in actual applications; unsupported controls should remain unavailable.
7. Test external AI against a loopback mock first, then explicitly selected providers; confirm keys are not in JSON/UI logs and no outbound request occurs before approval. Test plugin enable/disable, imports, timeout and process cleanup.
8. Verify tray-only operation, restart settings, hotkeys, CPU and memory usage with several panels, and accessibility. Record exact OS/device details and failures in issue #1.

## Evidence at the source-review checkpoint

The dependency-free JavaScript contract was executed in the available JavaScript runtime against all ten UI pages: 106 command references and 256 DOM ID references matched 89 Rust handler registrations. Mock panel and action lifecycle scenarios passed (14 and five reported checks). These are not a browser/WebView2 or Rust integration run.

Rust unit, HTTP mock and Windows worker timeout/restart tests were added but not executed: this environment lacks Cargo/Rust and cannot run Windows. No GitHub Actions workflows were created or executed. Do not request a runner until the owner approves the transition to build/acceptance.
