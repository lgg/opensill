# Roadmap

Tracked by [#2](https://github.com/lgg/opensill/issues/2); MVP checklist [#1](https://github.com/lgg/opensill/issues/1).

1. Foundation: licensing, independent Rust core, Tauri 2 shell, monitor and context architecture.
2. Windows 10 MVP: all seven scenarios in MVP.md, custom actions, history and optional AI endpoints.
   - **Quality gate before expansion:** [#3 — root-cause fixes, comment audit and refactoring](https://github.com/lgg/opensill/issues/3). Fix correctness/privacy/lifecycle findings first, then simplify architecture and improve readability; verify against [contribution rules](../CONTRIBUTING.md). Existing MVP hardware acceptance continues separately in #1.
3. Windows 11 and stable Windows release: portable and installer, WinGet, GitHub Releases, accessibility, localization, profiling, update/rollback.
4. Plugins: versioned SDK/manifest, repository registry, JSON-RPC processes, permission prompts, lifecycle/timeouts, registry signing, examples and docs. User scripts and import/export with explicit consent.
5. Expanded functions: browser/website context, app-specific integrations, advanced media/call controls, file/image workflows, developer utilities (hash, UUID, timestamps, color, encoding), window management, notes, reminders, calendars, layouts, themes, automation rules, AI prompt templates. Adapt permissively licensed implementations only after verification.
6. Linux (X11 and Wayland capability-specific) and macOS (AppKit, Accessibility, media and clipboard), platform parity matrix, packaging.
7. Stability: profiling, security/permission audit, regressions, documentation, community feedback. No purchased domain needed.

Follow [repository engineering rules](../AGENTS.md) and [contribution rules](../CONTRIBUTING.md). No automated CI or runner use until explicitly approved. Test local where tools are available, report missing checks separately. No unchecked requirement becomes complete merely because its UI exists.

Current gate (2026-12-04): Windows automated locked build/test gates passed and [v0.1.0 portable preview](https://github.com/lgg/opensill/releases/tag/v0.1.0) is published. Interactive acceptance remains in #1. The next code-quality phase is #3; defer feature expansion until MVP acceptance defects and the quality gate are resolved. Use [the Windows runbook](WINDOWS-ACCEPTANCE.md).
