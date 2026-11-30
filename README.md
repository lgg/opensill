# OpenSill

**Your screen. Your context. Your rules.**

A free-to-use, source-available, context-aware desktop toolbar. Windows 10 first; Linux and macOS planned. No accounts, subscription or Microsoft Store.

## Status
Initial implementation; not yet a verified build or release. The complete MVP is tracked in [#1](https://github.com/lgg/opensill/issues/1); the long-term roadmap in [#2](https://github.com/lgg/opensill/issues/2).

- [MVP](docs/MVP.md) · [Roadmap](docs/ROADMAP.md) · [Architecture](docs/ARCHITECTURE.md) · [Research](docs/RESEARCH.md) · [Licensing policy](docs/LICENSING.md)
- Rust core + Tauri 2 host + replaceable local web UI.
- Current first slice: shared automatic clipboard text inspection with pause/refresh and privacy markers, URL/path/JSON detection, browser translation, safe path/URL opening, JSON/Base64 transformations, panel geometry and multi-display windows with periodic topology reconciliation, and fixed Windows media/volume keys, default communications microphone mute and a shared manual call timer. QR preview, GitHub quick links, and PowerShell execution after a native confirmation (initially home directory) are wired to UI. Windows UI Automation selection capture is experimental and does not simulate Ctrl+C.
- Current capture is text only; opt-in SQLite text history (100 entries, seven-day retention checked on access, disabled on each restart), and explicit Windows history shortcut are wired. No image/file/HTML/RTF history yet; display identity is provisional, selection support depends on the target application's UIA provider. Remaining acceptance items are not implemented or verified yet.

## Local development (Windows 10 22H2 x64)
Install Rust MSVC toolchain, Visual Studio C++ Build Tools and WebView2 manually if absent. See [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/). With Tauri CLI v2 installed, run `cargo tauri dev` from repository root; alternatively `cargo run -p opensill-desktop` uses the static UI. Core tests: `cargo test -p opensill-core`. No Node build is necessary for the first slice.

**CI policy:** no workflow files or remote CI runs until the owner explicitly authorizes and provides a runner. No license granted yet; see licensing policy.
