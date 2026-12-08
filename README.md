<div align="center">

<img src="docs/assets/logo.svg" width="88" height="88" alt="OpenSill icon">

<h1>OpenSill</h1>

**Your screen. Your context. Your rules.**

A context-aware desktop toolbar for Windows.<br>
Keep the right actions and everyday controls at the edge of every screen.

[![Download OpenSill](https://img.shields.io/badge/DOWNLOAD%20FOR%20WINDOWS-2469a6?style=for-the-badge&logo=windows&logoColor=white)](https://github.com/lgg/opensill/releases)

[![Release](https://img.shields.io/github/v/release/lgg/opensill?include_prereleases&label=preview&color=2469a6)](https://github.com/lgg/opensill/releases)
![Platform](https://img.shields.io/badge/platform-Windows%2010%20x64-555555)
![Distribution](https://img.shields.io/badge/distribution-portable-555555)

[Download](#download) · [Features](#features) · [Getting started](#getting-started) · [Plugins](#custom-actions-and-plugins) · [Documentation](docs/README.md) · [Roadmap](docs/ROADMAP.md)

</div>

---

OpenSill gives selected text, links, files and clipboard content a place to act on, without switching between a collection of separate utilities. It combines context-sensitive shortcuts and persistent desktop widgets in a configurable, multi-monitor toolbar.

Use it as a quiet desktop companion: keep the tools you need visible and let contextual actions appear when they are relevant.

## Download

| Platform | Availability |
| --- | --- |
| Windows 10 22H2 x64 | [Portable preview](https://github.com/lgg/opensill/releases) |
| Windows 11 | Planned validation and stable support |
| Linux / macOS | Planned |

Download the Windows x64 portable EXE from [GitHub Releases](https://github.com/lgg/opensill/releases). No installer, account or bundled AI model is required. Microsoft Edge WebView2 Runtime must be installed.

The downloadable build is an **unsigned preview**. Verify its SHA-256 against the release notes before running it. Automated Windows verification has passed; interactive acceptance on real Windows hardware is still pending. Source on master may include improvements not yet in the downloadable preview.

## Features

| | |
| --- | --- |
| **Contextual actions** | Copy selected text, translate it in a browser, open links, generate QR codes, shorten URLs and access GitHub shortcuts. |
| **Files and images** | Work with Explorer selections, copy paths, open files or folders, resize, convert or compress images, extract text with Windows OCR and export to PDF. |
| **Developer tools** | Format and validate JSON, encode or decode Base64, and review terminal commands before execution. |
| **Multi-monitor desktop** | Use mirrored, independent, follow-focus or hybrid panels with per-display profiles. |
| **Everyday widgets** | Pin apps, control music and volume, mute the microphone, use call and countdown timers, check the clock, calendar and system metrics. |
| **Clipboard history** | Optional local history for text, images, files and rich text, with retention settings and privacy exclusions. |
| **Personalization** | Choose themes, screen edges, auto-hide or reserved desktop space, widget order, pins and keyboard shortcuts. |
| **Extensibility** | Define custom actions, import declarative plugins and connect optional AI endpoints. |

Some actions depend on support from the foreground application, Windows capabilities or the configured external service. See the [user guide](docs/USER-GUIDE.md) for details.

## Getting started

1. Run the downloaded portable executable.
2. Open **Settings → Panel & displays** to choose a display mode, profile and placement.
3. In **Widgets & pins**, select the controls you want to keep on the panel.
4. Use **Actions** to choose contextual action families, and **Appearance** to adjust the visual style.
5. Save your changes. Select text or a file, or copy a link, to try the available context actions.

To update, quit the previous instance and download the newer executable. There is no automatic updater or installer in the current preview.

## Custom actions and plugins

OpenSill supports custom rules for text, URLs, applications and file types. Actions can open URLs, copy content, launch reviewed commands or use explicitly configured HTTP integrations. The experimental JSON-RPC host can invoke trusted external executables after consent; it is not an OS sandbox.

Optional AI actions use a local or remote endpoint you configure yourself. No model is downloaded or required by default.

Read the [Plugin SDK](docs/PLUGIN-SDK.md) or explore the [example plugins](examples/plugins/).

## Privacy and control

- No account or subscription is required.
- Local clipboard history is optional; capture and privacy exclusions are configurable.
- External AI and browser translation requests require explicit user actions.
- Commands and external plugin execution require review or consent; imported plugins are disabled until enabled.

## Build from source

OpenSill uses Rust, Tauri 2 and a static web UI.

**Requirements:** Git, Rust with the Windows MSVC toolchain, Visual Studio C++ Build Tools, Windows SDK and WebView2 Runtime. See [Tauri's Windows prerequisites](https://v2.tauri.app/start/prerequisites/). Node.js is needed for UI tests, not for the frontend build.

```powershell
git clone https://github.com/lgg/opensill.git
cd opensill
cargo run --locked -p opensill-desktop
```

To build without launching:

```powershell
cargo build --locked -p opensill-desktop
```

The debug executable is at `target/debug/opensill-desktop.exe` with the default Cargo target directory. See [Contributing](CONTRIBUTING.md) for tests and development guidelines.

## Documentation and feedback

[User guide](docs/USER-GUIDE.md) · [Documentation index](docs/README.md) · [Roadmap](docs/ROADMAP.md) · [Release notes](https://github.com/lgg/opensill/releases) · [Report a bug or suggest a feature](https://github.com/lgg/opensill/issues)

## License

OpenSill's source is publicly viewable. Final licensing terms are pending; the intended model is source-available with non-commercial redistribution terms, not an OSI-approved open-source license. No additional permission to copy or redistribute the project is granted until a license is published. See [Licensing policy](docs/LICENSING.md).
