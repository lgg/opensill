# Windows 10 MVP

Issue [#1](https://github.com/lgg/opensill/issues/1) is the authoritative checklist. Windows 10 22H2 x64 first. Every approved demo scenario must be delivered before declaring code complete. Actual acceptance on real hardware is separate from implementation.

| Context | Required actions |
|---|---|
| Text | selection and clipboard, browser translation (Google Translate URL, configurable languages), copy, spelling/rewrite, optional AI |
| URL | open/default or configured browser, QR, optional configurable shortening (is.gd/v.gd or disabled), GitHub shortcuts |
| Images/files | Explorer selection, open path/folder, copy path, compress/resize/convert, OCR, PDF |
| Code | JSON format/validate, Base64, optional AI explain/review, terminal preview and explicit execute confirmation |
| Call | microphone mute, volume, timer, supported call controls |
| Music | play/pause, previous/next, title and volume |
| Desktop | clock, calendar, clipboard, system metrics, launcher, commands, reminders/timer |

Paths and commands are first-class. No automatic execution of clipboard/selected content. Launch a terminal with the explicitly approved command, arguments and working directory; preview exact command. Opening paths must not implicitly execute a file or network share without confirmation. Browser translation sends selected text to Google only on explicit click; no AI dependency.

Multi-monitor: identical panels by default; independent, follow-focus and hybrid profiles. Physical work area and DPI per display, negative coordinates, portrait, unplug/replug, docking, sleep/resume and display reorder. Keep source selection/focus when toolbar is clicked; explicit refresh fallback if access is unavailable. Mirrored uses the default profile on all displays; Independent supports per-display profiles with the shared live context; Follow focus shows the default panel only on the focused display; Hybrid uses per-display profiles with contextual actions on the focused display (or the keyboard panel that owns its frozen target). Refreshing monitor inventory preserves the settings draft. No invisible buttons; overflow/keyboard controls.

Clipboard: internal history (text, image, file paths, HTML, RTF), Windows history optionally, external coexistence or disabled. Reading current clipboard for actions never depends on history. Own history local, limits/retention and exclusions, no read-to-write loops. No required Windows history toggle. Native API limitations must be communicated clearly.

AI: only external endpoints with user-configured keys/models; no bundled or auto-installed models. Ollama, llama.cpp server, LM Studio, LocalAI, OpenAI, Gemini, Anthropic, OpenRouter, DeepSeek, Groq, Mistral, custom compatible. No external request without user action. Keep keys out of logs and web UI storage.

Plugins: built-ins behind interfaces, custom action rules and manifest/SDK; no untrusted arbitrary code by default. Settings persisted, themes, edge/autohide, shortcuts, independent profiles. No telemetry, account, paywall or Store.

Acceptance: core tests, local Windows build and smoke test, multi-monitor real testing including dock and mixed DPI; clipboard coexistence with PasteBar and Flow Launcher. No CI until explicit approval.

Source status and reproducible acceptance steps: [IMPLEMENTATION-STATUS.md](IMPLEMENTATION-STATUS.md). The acceptance requirements above are unchanged.

Startup privacy: clipboard and selected-text capture can be independently disabled for subsequent launches in Settings. Runtime pause/resume remains separate. OCR supports the installed Windows recognizer languages and the default profile-language selection, with no automatic language-pack installation.

QR codes can be copied as PNG/DIB or saved as a new PNG locally. Explorer/copied path lists support explicit checked subsets; native indices identify the reviewed items. Image batches support ordered incremental additions, retaining existing temporary clipboard input. Rejected picker choices and invalid processing options retain prior reviewed results. Desktop provides direct access to clipboard history, image tools, custom actions and AI settings without requiring a selection. Pinned apps can be edited in place; duplicate ordinary Windows path spellings are rejected instead of replacing an existing entry. Local history can be filtered by format in addition to preview/full-content search. Custom rule previews use explicitly entered sample data only and cannot execute commands or send requests.

The image editor offers on-demand local thumbnails with original decoded dimensions and encoded size. Previewing a file neither modifies it nor uploads it. Saved image/PDF results can be revealed, copied as paths, or opened in the default application after native confirmation. Successful image conversions report observed encoded input length, saved output length and resulting dimensions; PDF compares the combined input lengths with the final PDF. Image conversion, PDF and OCR show native operation progress, counting processed inputs rather than predicting time remaining. Cancelling the folder picker before processing retains the previous reviewed result. File-processing cancellation is cooperative: retain completed individual files and recognized text, do not publish unfinished PDFs, and do not claim that running native codecs or folder dialogs can be forcibly interrupted. Clipboard history copy offers original formats, exact plain text, or file paths as text.

Call timer and countdown actions are generation-bound across panels. The countdown can be paused/resumed from the Desktop utility, with its frozen remaining duration visible on panels. Identified speaker/microphone controls apply explicit desired state and endpoint-bound relative volume steps. AI cancellation prevents pending disclosure when observed before send and discards obsolete responses; it cannot recall data already sent to a provider. The credential status indicator never returns the stored secret.

QR generation also supports explicitly selected or copied plain text and JSON, including Unicode and multiple lines. It encodes the exact text locally, with the same 1024-byte limit and preview/copy/PNG export as URL QR codes. It does not automatically encode file paths or send text to a service.

Monitor profiles may be copied to another known monitor or the default profile, and their widget order reset independently. The image editor reports aggregate compression for successful outputs and copies all saved paths from the current native result. Installed plugin actions can be copied into disabled independent custom rules for editing. Custom-action status distinguishes cancellation, native dispatch and clipboard/manual-result outcomes.

OCR results may be exported to a new local UTF-8 TXT file using an explicitly chosen folder. Export uses the reviewed native result and preserves its original text/line endings. Local history initially shows 50 matching rows with incremental expansion; searching and format filtering still use the full bounded result. Collapsing the optional Windows history section revokes its native preview. Panel action outcome feedback is independent of live context status.

Disabled custom action drafts can be previewed against synthetic sample input without enabling or saving them. Built-in and custom AI editor opening distinguish cancellation from success. Settings drafts are checked for existing profile and language/exclusion limits before saving.

History item detail previews are bounded (64 KiB UTF-8 text and 64 KiB ordered whole file paths); the UI indicates truncation and copy uses the full stored native representation. OCR results are tied to the exact operation, including partial cancellation results. AI tools offer an explicit initialization retry preserving user-entered drafts.

AI input shows the native UTF-8 byte limits; sending requires storing or clearing a typed API key. Settings distinguish inherited and overridden monitor profiles and remove a reset disconnected override from the selector after leaving it. Native confirmation focus changes retain only nonprivate operation receipts, not stale selection or paths.

Transient history read errors preserve unsaved retention limits if the stored policy has not changed. Replacing a nonempty image selection from the panel or path utility requires explicit approval; cancellation keeps the current editor. Conversion completion and cancellation are verified against the exact native operation and result counts.

Image encoding explicitly converts high-bit-depth inputs to the destination codec's supported sample precision (WebP/BMP 8-bit RGB(A), PNG integer precision up to 16-bit). Malformed media state does not expose playback controls; invalid or oversized result text cannot replace a reviewed native result.


QR preview can be reloaded after a failed read or decode. Clipboard-history refresh invalidates obsolete queued recordings. Image processing retains committed previous outputs on failed processing or cancellation without completed results; restoring actionable output controls after an uncertain response requires the exact native output token. Calendar keyboard navigation uses a single tab entry, day/week arrows, Home/End and month/year navigation with PageUp/PageDown and Shift. Panel snapshot validation rejects malformed context and unbound call actions, recovering on a subsequent valid snapshot.

Failed native media queries suppress playback controls and stale metadata independently of speaker controls. Timer elapsed time is monotonic on Windows and is independent of wall-clock changes. Panels, utilities and launch-origin hints validate physical monitor work areas; the settings editor stays usable when display enumeration or DPI is unavailable. Custom action buttons require valid input-dependent action plans before dispatch.

Settings recovery can open using native OS placement when no monitor exposes valid geometry. History list and inspection publication revalidate native revision after the read. RPC wire budgets and HTTP consent plans are shared by core matching and dispatch; the SDK includes a disabled manifest, UTF-8 reference process and dependency-free protocol tests.

The final source-scope review is complete as of 2026-12-02. Proceed to [the Windows verification and acceptance gate](WINDOWS-ACCEPTANCE.md) after explicit authorization. This milestone does not certify native behavior or close any original acceptance item.
