<div align="center">

<img src="docs/assets/logo.svg" width="88" height="88" alt="OpenSill icon">

<h1>OpenSill</h1>

**Your screen. Your context. Your rules.**

A free-to-use, source-available, context-aware desktop toolbar.<br>
Windows 10 first; Linux and macOS planned. No accounts, subscription or Microsoft Store.

[![View MVP status](https://img.shields.io/badge/VIEW%20MVP%20STATUS-2469a6?style=for-the-badge)](docs/IMPLEMENTATION-STATUS.md)

![Platform Windows 10 first](https://img.shields.io/badge/platform-Windows%2010%20first-2469a6)
![Tauri 2](https://img.shields.io/badge/Tauri-2-555)
![Development status](https://img.shields.io/badge/status-Windows%20build%20passed-2ea44f)

[MVP](docs/MVP.md) · [Status](#status) · [Roadmap](docs/ROADMAP.md) · [Architecture](docs/ARCHITECTURE.md) · [Development](#local-development-windows-10-22h2-x64)

</div>

---

## Status

The Windows 10 MVP has reached its feature implementation checkpoint: all seven required context families and supporting settings/extensions have source implementations. The first Windows x64 CI build and all automated tests passed on 2026-12-03 ([verification run](https://github.com/lgg/opensill/actions/runs/47099884848/attempts/2)). **Interactive Windows acceptance and a public release are still pending.** The authoritative acceptance checklist is [#1](https://github.com/lgg/opensill/issues/1); the long-term roadmap is [#2](https://github.com/lgg/opensill/issues/2).

- [MVP](docs/MVP.md) · [Implementation status and acceptance](docs/IMPLEMENTATION-STATUS.md) · [Roadmap](docs/ROADMAP.md) · [Architecture](docs/ARCHITECTURE.md) · [Research](docs/RESEARCH.md) · [Licensing policy](docs/LICENSING.md)
- Independent Rust domain core, Tauri 2 host, local static web UI.
- Per-display panels, profiles, focus routing, edge placement, overlay/AppBar, appearance presets, widget order, autohide, keyboard navigation, wheel overflow and monitor-aware utility windows. Refresh monitor inventory without discarding unsaved settings.
- Selection and clipboard context, configurable browser translation, optional external AI, URLs/QR with image copy and PNG export, GitHub links, Explorer selection and checked subsets, file paths, incremental image batches, on-demand local thumbnails, image resize/convert/compress with measured output sizes, dimensions and operation progress, local OCR and PDF output.
- Developer transformations, confirmed terminal and custom actions, call timer and supported controls, native media controls, volume, desktop utilities (direct clipboard history, image tools, custom actions and AI access), pausable countdown and configurable pinned applications with in-place editing.
- Optional local multi-format clipboard history with configurable retention, full-text/path search, format filters and privacy exclusions, optional Windows history integration (shortcut hidden by default), supervised native capture/selection/write helpers and local diagnostics.
- Built-in action groups, searchable and reorderable custom rules with disabled duplication, a native executable picker and side-effect-free sample previews, imported plugin manifests and external RPC process lifecycle. Imported plugins are disabled until explicitly enabled.

The first local CI executable was independently checked for existence, size and SHA-256. The exact resolved Cargo.lock is tracked; locked verification is pending. Automated build success is not proof of interactive native behavior. See [the Windows verification and acceptance runbook](docs/WINDOWS-ACCEPTANCE.md) for the next gate, known limitations and reproducible checks. Feature expansion is deferred until the first Windows acceptance pass.

## Local development (Windows 10 22H2 x64)

Install Rust MSVC toolchain, Visual Studio C++ Build Tools and WebView2 manually if absent. See [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/). From the repository root:

```powershell
cargo test -p opensill-core
cargo check -p opensill-desktop
cargo test -p opensill-desktop
cargo run -p opensill-desktop
```

With Node.js available, run `node tests/ui-contract.cjs` for dependency-free UI contract and mocked interaction tests. No Node build is required to run the application. To execute the local UI/Rust checks and debug build in one pass on Windows, run `powershell -NoProfile -File scripts/verify-windows.ps1`. The script uses existing tools and never creates or starts CI.

For local verification with controlled console output, see [the runner privacy gate](docs/WINDOWS-ACCEPTANCE.md#runner-privacy-gate). The private-log wrapper never uploads raw compiler logs.

**CI policy:** owner authorized the first Windows self-hosted verification with GitHub-managed runner/machine identifiers accepted. Our verification steps suppress private paths and raw compiler logs. No automatic retries or installation of system tools. GitHub-managed setup/runner errors are outside step-level control. No license granted yet; see licensing policy.
