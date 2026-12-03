# Roadmap

Tracked by [#2](https://github.com/lgg/opensill/issues/2); MVP checklist [#1](https://github.com/lgg/opensill/issues/1).

1. Foundation: licensing, independent Rust core, Tauri 2 shell, monitor and context architecture.
2. Windows 10 MVP: all seven scenarios in MVP.md, custom actions, history and optional AI endpoints.
3. Windows 11 and stable Windows release: portable and installer, WinGet, GitHub Releases, accessibility, localization, profiling, update/rollback.
4. Plugins: versioned SDK/manifest, repository registry, JSON-RPC processes, permission prompts, lifecycle/timeouts, registry signing, examples and docs. User scripts and import/export with explicit consent.
5. Expanded functions: browser/website context, app-specific integrations, advanced media/call controls, file/image workflows, developer utilities (hash, UUID, timestamps, color, encoding), window management, notes, reminders, calendars, layouts, themes, automation rules, AI prompt templates. Adapt permissively licensed implementations only after verification.
6. Linux (X11 and Wayland capability-specific) and macOS (AppKit, Accessibility, media and clipboard), platform parity matrix, packaging.
7. Stability: profiling, security/permission audit, regressions, documentation, community feedback. No purchased domain needed.

No automated CI or runner use until explicitly approved. Test local where tools are available, report missing checks separately. No unchecked requirement becomes complete merely because its UI exists.

Current gate (2026-12-03): step 2 source implementation and Windows automated build/test gates passed; the exact dependency lockfile is captured; locked verification and interactive Windows acceptance are pending. Use [the Windows runbook](WINDOWS-ACCEPTANCE.md). Defer step 3+ feature expansion until the MVP acceptance defects are resolved.
