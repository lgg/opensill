# Roadmap

[Back to OpenSill](../README.md)

OpenSill is Windows-first. The long-term goal is a configurable, context-aware desktop toolbar with native integrations on each supported platform.

| Area | Direction |
| --- | --- |
| Windows 10 | Portable preview available; complete real-device acceptance, multi-monitor and application interoperability testing. |
| Windows 11 | Validate native behavior and accessibility; work toward stable distribution, an installer, WinGet and update/rollback support. |
| Plugins | Expand the declarative SDK and experimental RPC host with version negotiation, permissions, lifecycle controls, registry and signing. |
| Actions and widgets | Expand browser and app-specific context, developer utilities, image/file tools, media and calls, window management, notes, reminders, layouts and automation. |
| Linux and macOS | Develop native platform adapters, capability-specific support (X11/Wayland and AppKit/Accessibility), packaging and a parity matrix. |
| Quality and distribution | Profile performance, improve accessibility and localization, audit permissions and security, finalize licensing and collect community feedback. |

The [Windows portable preview](https://github.com/lgg/opensill/releases) is available now. Automated verification and source implementation do not substitute for interactive hardware acceptance. Later roadmap items are not promises of release dates or current capabilities.

Follow [issue #1](https://github.com/lgg/opensill/issues/1) for Windows acceptance and [issue #2](https://github.com/lgg/opensill/issues/2) for the broader roadmap. Technical checkpoints and previous quality gates are recorded in [Implementation status](IMPLEMENTATION-STATUS.md) and [Windows acceptance](WINDOWS-ACCEPTANCE.md).
