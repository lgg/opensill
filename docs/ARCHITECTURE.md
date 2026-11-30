# Architecture decisions

- Rust workspace; opensill-core independent of Tauri, UI and OS. Domain types, geometry, context classification, action planning, validation, tests.
- opensill-desktop is the Tauri 2 adapter; local static UI initially, can be replaced without changing domain logic. Keep filesystem, network, clipboard, OS access in Rust; narrow typed command boundary. Never load remote pages inside privileged webviews.
- Platform traits for context capture, monitor enumeration, clipboard, action execution, media, window management. Windows adapters first (Win32, UI Automation, WinRT, COM); macOS and Linux later.
- One shared application state, one panel window per display. Initial panel placement uses physical work area; production stable display IDs (not enumeration index), event-driven display reconciliation, per-display DPI and focus routing; Win32 AppBar/overlay behavior user-selectable. Tauri WebView2 is a dependency on Windows 10; test memory per panel and compositor effects.
- Clipboard design: event-driven AddClipboardFormatListener + sequence number; one worker, bounded retries with jitter, copy limited data quickly, release lock before decode/DB/IO, deduplicate, no write on capture, cancellation and metrics; delayed-rendering risks handled explicitly. Separate optional WinRT history provider. SQLite store, retention and privacy exclusions. External clipboard managers can coexist; do not intercept or overwrite data on capture.
- AI provider abstraction; external endpoints only, explicit consent, keyring, timeouts, no logs of content, no default request. Browser translation separate.
- Plugin manifests with typed triggers/actions and permissions; versioned JSON-RPC for external processes, timeouts and failure isolation. Untrusted process is not a sandbox; document and restrict trust. No shell interpolation; command execution is explicit and previewed.
- Tests: unit domain geometry/classification/encoding, mocked providers, Windows integration for mixed DPI, native clipboard, UIA, media; real hardware separately. No remote CI before approval.

## Implementation checkpoint

See [Implementation status and acceptance](IMPLEMENTATION-STATUS.md) for what is present in source and what still requires validation. Native display broadcasts complement periodic reconciliation; clipboard capture and history writes are separate workers, and explicit image decoding occurs outside the native lock. The current native reader can still be delayed by a Windows clipboard owner. External RPC lifetime containment is not a security sandbox.
