<p align="center">
  <img src="docs/assets/logo.svg" alt="OpenSill logo" width="160"/>
</p>

<h1 align="center">OpenSill</h1>

<p align="center">
  <strong>Your screen. Your context. Your rules.</strong><br/>
  A context-aware desktop toolbar for Windows.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Windows-10%20%7C%20x64-2469a6" alt="Windows 10 x64"/>
  <img src="https://img.shields.io/badge/Tauri-2-555" alt="Tauri 2"/>
  <a href="https://github.com/lgg/opensill/actions/workflows/windows-mvp.yml"><img src="https://github.com/lgg/opensill/actions/workflows/windows-mvp.yml/badge.svg?branch=master" alt="Windows build"/></a>
  <img src="https://img.shields.io/badge/status-preview-orange" alt="Preview"/>
</p>

<p align="center">
  <a href="#features">Features</a> ·
  <a href="https://github.com/lgg/opensill/releases">Releases</a> ·
  <a href="#getting-started">Getting started</a> ·
  <a href="docs/PLUGIN-SDK.md">Plugin SDK</a> ·
  <a href="docs/ROADMAP.md">Roadmap</a> ·
  <a href="https://github.com/lgg/opensill/issues">Issues</a>
</p>

---

OpenSill brings useful actions to the edge of your screen. Instead of switching between apps and utilities, you can work with selected text, clipboard content, files, links and media from one configurable toolbar.

Designed for multi-monitor desktops, OpenSill combines contextual actions with everyday shortcuts and widgets.

## Features

| Context | What you can do |
| --- | --- |
| **Text** | Copy selected text, translate it in your browser, or rewrite it with an optional AI provider. |
| **Links** | Open URLs in your preferred browser, generate QR codes, shorten links and access GitHub shortcuts. |
| **Files & images** | Work with Explorer selections, copy paths, resize, convert or compress images, extract text with OCR and export to PDF. |
| **Developer** | Format and validate JSON, encode or decode Base64, run explicitly approved terminal commands. |
| **Calls** | Control microphone mute, speaker volume, call timers and supported call shortcuts. |
| **Music** | View track information, control playback and adjust volume. |
| **Desktop** | Pin applications, launch commands, view system metrics, use a clock, calendar and countdown timer. |

### Make it yours

- **Multi-monitor support** — mirrored, independent, follow-focus and hybrid panel modes, with per-display profiles.
- **Customizable toolbar** — themes, placement, reserved desktop space or auto-hide, widget order and keyboard shortcuts.
- **Persistent widgets** — pin microphone, call timer, media, volume, countdown, metrics, desktop, clipboard or quick apps to individual display profiles; keep the contextual action rail focused.
- **Clipboard history** — optional local history for text, images, files and rich text, with retention settings and privacy exclusions.
- **Custom actions and plugins** — configurable rules, URL and command actions, HTTP integrations and external JSON-RPC plugins.
- **Optional AI** — connect your own local or remote model endpoint for text and code assistance.

### Privacy by design

No account, subscription or bundled AI model is required. Clipboard history is optional, external AI requests require an explicit action, and commands are reviewed before execution. Imported plugins are disabled until enabled.

## Getting started

> **Preview:** Windows x64 portable builds and automated tests pass. Interactive acceptance on Windows 10 22H2 remains pending. No installer is provided.

### Run the portable preview

1. Download the Windows x64 portable `.exe` from [GitHub Releases](https://github.com/lgg/opensill/releases).
2. Make sure Microsoft Edge WebView2 Runtime is installed.
3. Run the executable; no installation or account is required. The preview is unsigned. Verify its SHA-256 against the release notes before running it.
4. Open **Settings → Panel & displays** to select a display mode and profile. Use **Widgets & pins** to choose persistent controls, **Actions** to select context-action families, and **Appearance** to opt into the compact context indicator. Save to apply changes.

To update, quit the previous instance and download the newer portable executable. No automatic update or installer is provided.

### Build from source

**Prerequisites:** Git, Rust with the Windows MSVC toolchain, Visual Studio C++ Build Tools, Windows SDK and WebView2 Runtime. Node.js is needed only for UI tests. See [Tauri's Windows prerequisites](https://v2.tauri.app/start/prerequisites/).

```powershell
git clone https://github.com/lgg/opensill.git
cd opensill
cargo run --locked -p opensill-desktop
```

To build the executable without launching the application:

```powershell
cargo build --locked -p opensill-desktop
```

The executable is available at `target/debug/opensill-desktop.exe`.

<details>
<summary>Development and tests</summary>

```powershell
node tests/ui-contract.cjs
cargo test --locked -p opensill-core
cargo test --locked -p opensill-desktop
```

For the complete local Windows verification, run:

```powershell
powershell -NoProfile -File scripts/verify-windows.ps1 -Locked
```

OpenSill uses a Rust core, a Tauri 2 desktop host and a static web UI. No Node.js frontend build is required.

</details>

## Documentation

| Guide | Description |
| --- | --- |
| [Architecture](docs/ARCHITECTURE.md) | Project structure and native integrations |
| [Plugin SDK](docs/PLUGIN-SDK.md) | Create custom actions and external plugins |
| [MVP](docs/MVP.md) | Supported scope and requirements |
| [Roadmap](docs/ROADMAP.md) | Planned features, Windows 11, Linux and macOS |

## Feedback

Have an idea, found a bug or encountered an unsupported application? [Open an issue](https://github.com/lgg/opensill/issues/new). Please remove personal information and local paths from diagnostic logs before sharing them.

## License

OpenSill's source code is publicly viewable. The intended license is non-commercial and source-available, but the final license text is not yet published. See [licensing policy](docs/LICENSING.md) for details.
