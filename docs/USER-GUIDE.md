# User guide

[Back to OpenSill](../README.md)

## Install and update

Download the portable Windows x64 EXE from [Releases](https://github.com/lgg/opensill/releases). Windows 10 22H2 x64 is the current validation target. Microsoft Edge WebView2 Runtime is required. Verify the SHA-256 listed in the release notes; the preview is unsigned. Quit the running instance before replacing it with a new download. No installer or automatic updater is provided.

## Set up the panel

Open Settings and select the display and profile in **Panel & displays**. Choose a screen edge and whether the panel should reserve desktop space, overlay other windows or auto-hide.

| Display mode | Behavior |
| --- | --- |
| Mirrored | The default profile is shown on all displays. |
| Independent | Each display can have its own profile, with shared live context. |
| Follow focus | The default panel follows the focused display. |
| Hybrid | Per-display profiles with contextual actions on the focused display. |

Use **Appearance** for themes and the optional context indicator, **Widgets & pins** for persistent controls, and **Actions** for contextual action families. Save preferences to apply changes.

## Work with context

Select text in a supported application, select files in Explorer, or copy content to the clipboard. The available actions depend on the detected context and enabled action families. Use the context refresh control when selection access is unavailable. Some applications do not expose their selection through Windows accessibility APIs.

Pinned widgets are independent of automatically suggested actions. Select them per display profile in **Widgets & pins**. Media controls require a supported media session; microphone mute operates on the default communications endpoint. The call timer is manual, not a live-call detector. See [Call integrations](CALLS.md) for supported shortcuts.

Windows OCR uses installed recognizer languages. It does not install language packs automatically.

## Privacy and extensions

In **Privacy**, configure clipboard history, retention, exclusions and capture preferences. Current clipboard actions do not require keeping a history. Review any command or external request before approving it. Browser translation sends the selected text to the configured translation service when invoked; AI actions use your configured endpoint only after an explicit action.

For custom actions and external plugins, see [Plugin SDK](PLUGIN-SDK.md). Only run trusted executables: external plugins run with your user permissions and are not sandboxed.

## Troubleshooting and feedback

Check **Diagnostics** in Settings if the panel or an integration does not behave as expected. Report reproducible problems in [GitHub Issues](https://github.com/lgg/opensill/issues), including your OpenSill version, Windows version, display arrangement where relevant, and steps to reproduce. Remove personal data, clipboard content, credentials and local paths from any shared diagnostics.

The current preview has automated Windows verification, but interactive hardware acceptance is still [in progress](https://github.com/lgg/opensill/issues/1).
