# Windows 10 MVP — build and acceptance gate

**Current verified candidate:** [`22548bf`](https://github.com/lgg/opensill/commit/22548bf309a125c213e400c15fb55360ef0a62ee). **Status:** locked Windows automated gate passed on 2026-12-08; PR #5 merged into master at [`48f797b`](https://github.com/lgg/opensill/commit/48f797b6a10fd471d6df33702772c5a5bc5ce99c); interactive acceptance remains pending in [issue #1](https://github.com/lgg/opensill/issues/1). See final evidence below. Older dated records are historical. No remote execution or workflow without explicit owner approval.

## 1. Source requirement traceability

| Required scope | Implemented source / UI | Native evidence required |
|---|---|---|
| Displays | `displays.rs`, `display_listener.rs`, `appbar.rs`, `panel_context.rs`, `utility.rs`, `settings.js`; mirrored, independent, follow-focus, hybrid | Mixed DPI, portrait, negative origin, disconnect/reconnect, resume, focus, overflow |
| Text | `selection.rs`, `clipboard.rs`, core `builtins.rs`, `run_builtin` | Selection in real apps, current clipboard, copy, configured Google Translate, AI spelling/rewrite |
| URL | Core builtins/shortener, `run_builtin`, QR utility | Default/configured browser, valid QR PNG copy/save, optional shortener, GitHub links |
| Files/images | `files.rs`, core `images.rs`, `winrt.rs`, paths/files utilities | Explorer selection, open/reveal/copy paths, resize/compress/convert, OCR and PDF |
| Code | Core transforms, `confirm_terminal_reviewed`, `launch.rs`, AI | JSON, Base64, explain/review, exact command and directory, cancel/no execution |
| Calls | Core calls/timer, `audio.rs`, `end_call` | Mic mute/unmute, speaker, elapsed timer, supported shortcut; no claim that shortcut proves hangup |
| Music | `media_state.rs`, `winrt.rs`, `media_key` | Identified media session, metadata, play/pause, previous/next, volume and unavailable-session handling |
| Desktop | `desktop.rs`, `timer.rs`, `ui/desktop.js` | Clock, calendar, quick apps, commands, history, CPU/RAM, countdown and expiry reminder; widget configuration |
| Clipboard | `clipboard_formats.rs`, capture/writer/listener workers, `history.rs`, `system_clipboard.rs` | Text/image/paths/HTML/RTF, opt-in and disabled recording, privacy, native history, PasteBar/Flow Launcher coexistence |
| Actions / SDK | Core actions/builtins/RPC, native `actions.rs`, `plugin_rpc.rs`, `plugin_job.rs`, action editor and examples | All trigger/action types, approval, disabled imports, crash/timeout and error isolation |
| External AI | Core `ai.rs`, native `ai.rs`, AI utility | Local/compatible endpoint and selected provider, credential storage, explicit disclosure, cancel/error; no mandatory model |
| Settings | Core settings, native preferences, tray/hotkey and settings editor | Persistence/restart, themes, profiles, independent capture preferences, recovery |
| Validation | `tests/ui-contract.cjs`, Rust tests, `scripts/verify-windows.ps1` | Native compilation, test logs, lockfile, hardware checks below |

The MVP reminder is a countdown with an expiry alert, not a persistent reminder scheduler; advanced reminders, registries, cross-platform parity and stable distribution belong to the roadmap. Native UIA access depends on application support; Windows history depends on OS capability; external plugins are trusted executables, not sandboxed. These constraints do not replace acceptance tests.

## 2. First build gate (after authorization)

Use Windows 10 22H2 x64 (build 19045), Rust MSVC, Visual Studio C++ Build Tools, WebView2, Node.js and Git. Record the OS build, compiler versions and exact source revision. Do not install tools automatically. Python 3 is optional for the SDK example.

From a clean checkout:
```powershell
git rev-parse HEAD
powershell -NoProfile -File scripts/verify-windows.ps1
```

The script executes the UI contract, core tests, desktop check, desktop tests and debug build, failing on any nonzero result. Capture full build/test logs. Fix actual compiler/API/dependency/test failures and rerun. Review and commit the resolved Cargo.lock after a successful resolution; then rerun the script with `-Locked`. Expected debug executable: `target/debug/opensill-desktop.exe` (unless a custom Cargo target directory is configured). Optional: `python examples/plugins/test_rpc_example.py -v`.

Do not report a passed build based on a workflow launch, a partial log, or a mock test. If a runner is used, wait for the real result and verify the build artifact. Do not claim a distributable installer: Tauri bundling is currently disabled.


### Runner privacy gate

OpenSill is public. The owner has authorized the first self-hosted Windows job and accepted GitHub-managed machine/runner identifiers. The job uses a pinned public-source checkout without actions/checkout, captures all Git/build process output locally and emits only allowlisted status lines. No automatic retries, external actions, raw log uploads or debug-binary publication. GitHub-managed setup, runner and shell errors remain outside step-level control and may expose paths; this is not an absolute privacy guarantee. Do not change repository visibility or runner registration automatically. A private build context is required for strict guarantees.

The local-only verification wrapper can be used without GitHub Actions:

```powershell
powershell -NoProfile -File scripts/verify-windows-private.ps1 -PreflightOnly
powershell -NoProfile -File scripts/verify-windows-private.ps1
```

It detects existing Git, Node.js, installed Rust x64 MSVC and Visual C++ tools, emits fixed stage names/statuses and Rust error codes only, and keeps raw stdout/stderr outside the checkout in `%LOCALAPPDATA%\OpenSillBuildLogs`. Windows SDK linking and WebView2 remain native acceptance checks. No system tool or toolchain installation is performed; a normal Cargo build may resolve/download project crates. Missing tools stop execution. The wrapper does not create workflows, upload logs, modify runner configuration or prove that GitHub's own setup output is private. Do not publish raw logs or debug binaries/PDB files before reviewing embedded paths and metadata.

## 3. Interactive acceptance

Run the debug executable on the actual Windows target with a normal user account and disposable test files/settings. Use harmless fixture commands (e.g. `Get-Location`) and dummy clipboard content.

- [ ] Startup, tray and recovery: start, close utilities, reopen settings, hotkey, second launch, exit; preserve configuration on restart.
- [ ] Monitors: four routing modes; 100%/150% DPI, portrait, negative coordinates, each edge, reserve/overlay, autohide, keyboard and wheel overflow; unplug/dock/resume and target preservation.
- [ ] Text/URL: selection in editor/browser and fallback to clipboard, translation and copy, URL open, QR save/copy, GitHub route, disabled and enabled shortener.
- [ ] Files: select single and multiple files in Explorer, copied paths, folder opening, copy, image PNG/JPEG/WebP conversions, dimensions and sizes, OCR languages, PDF pages; verify originals unchanged and cancel behavior.
- [ ] Developer: JSON validation/format, Base64 roundtrip, terminal correct directory and exact approved fixture; cancel does not execute.
- [ ] Calls/music: mic and volume on reviewed devices; timer; supported call shortcut only after consent; identified media controls, empty and failed session behavior.
- [ ] Desktop: pin/edit/reorder/launch apps on invoking monitor; clock/calendar keyboard navigation, metrics, countdown pause/resume and expiry alert.
- [ ] Clipboard: own history off/on independent of capture; text, rich text, paths and images; restore, deletion, retention, private markers, busy/delayed owners, no capture-only clipboard writes; PasteBar and Flow Launcher running together.
- [ ] Actions/AI: synthetic preview no execution, disabled imports, exact reviewed command/URL/path, RPC error/timeout cleanup, HTTP and AI consent/cancellation; local endpoint first, only authorized external providers.
- [ ] Stability: prolonged multi-panel use, CPU/RAM observation, startup/exit cleanup, recovery after disconnect and native worker timeout.

Record each case as PASS / FAIL / BLOCKED / NOT RUN, with build SHA, Windows version, monitor geometry/DPI, app or provider version, steps, expected vs actual and sanitized evidence. Keep user data and secrets out of logs. Stop and fix any startup, data-loss, privacy, unintended execution or core-context blocker first. Recheck affected cases after every correction. Do not close acceptance checkboxes without corresponding evidence.

## 4. Exit criteria

- Native build and all applicable automated checks pass; lockfile is reviewed and locked build succeeds.
- No reproducible critical defect remains in the mandatory scenarios; hardware acceptance is recorded on Windows 10.
- Owner can obtain and launch the verified first build; any unsupported optional capabilities and unresolved noncritical issues are explicitly documented.
- Close issue #1 only when its acceptance checklist is supported by evidence. Defer additional feature work to issue #2.

## Historical source-only evidence — 2026-12-02

699/699 UI mock assertions, 16 checker self-checks and 8/8 Python protocol test methods passed; all ten UI pages and 96 native handler definitions/registrations checked. No Windows execution, native Rust test results, dependency resolution, lockfile or executable available from the source-review environment. No CI run authorized or started.

### Repeated Windows checks

The owner-authorized master workflow now retains a dedicated local checkout and Cargo target between runs on the same runner account. A one-time migration can reuse the previous known checkout. A new runner/cache may still require a cold compilation. No cache or raw logs are uploaded. The log reports only allowlisted Rust codes and verified repository-relative source locations, plus failed test names. The original master workflow triggered verification on source changes. The post-MVP hardening candidate replaces that broad trigger with explicit dispatch or a narrowly scoped verification-request commit on the quality branch. Ordinary source pushes and PR edits do not start verification. No automatic retry loops. The local Cargo.lock is retained until it can be reviewed and committed.

### Native test build storage

Run 47090174728 passed UI, Core tests and the native Desktop check; the test build failed due to insufficient disk space (confirmed by diagnostics-only run 47099511614). The self-hosted workflow now uses a compact Cargo `ci` profile (no debug symbols or incremental compilation; local developer profiles unchanged), a dedicated persistent target directory, and a preflight free-space gate. It may delete only obsolete Cargo `target/debug` directories of its own verified previous OpenSill CI checkouts, after rejecting reparse points and validating the Cargo cache marker. It retains source, logs, the current compact target, other projects and personal files. No system tools are installed. The first compact build requires a cold compile; subsequent builds reuse its artifacts. The full test/build gate remains open until actual verification succeeds.

## First successful native build — 2026-12-03

[Windows verification run 47099884848, attempt 2](https://github.com/lgg/opensill/actions/runs/47099884848/attempts/2), source commit `5ba8ebbc1cb93d8935d11472bf028e2756188fd2`: all six verification stages passed (UI contract, core tests, desktop check, desktop test check, desktop tests, desktop build). The compact CI profile produces `target/ci/opensill-desktop.exe` in the dedicated runner checkout. Free build-volume space at start: 330 GiB. No tools installed, no raw paths or diagnostics published by project scripts. The executable is local to the build machine, not a public release. The native application itself was not interactively launched. The original issue remains open for lockfile verification and hardware acceptance. A short evidence-only workflow checks the existing executable and exports only strictly validated public Cargo dependency metadata; it never rebuilds or uploads the executable.

To locate the built executable on the same runner account, use the local checkout pointer under the environment's LOCALAPPDATA OpenSillBuilds directory, then open `source/target/ci/opensill-desktop.exe` manually. No administrator privileges or installer are intended.


### Verified executable and exact dependency resolution

The evidence-only run [47125555216](https://github.com/lgg/opensill/actions/runs/47125555216) verified that the local Windows executable exists with an MZ header, 37,224,448 bytes, SHA-256 `b51a7b5eda3e4233d037fed3785e2f0a18c869df49a5bb88e58dfd66654c3f95`. It exported only the validated public Cargo.lock content. Git blob SHA `18658419d6d9e52966435ad9c95122477a154994` matches the runner's exact lockfile bytes. The lockfile is now tracked; future Windows verification uses `--locked`. The one-time evidence workflow is removed. No executable or private log was uploaded. The locked confirmation result must be established from its actual run; this historical checkpoint is not evidence for the post-MVP candidate.

## Post-MVP hardening acceptance additions (issue #3)

The shared workflow entry point `windows-mvp.yml` takes an explicit dispatch on the quality branch or master, or an explicitly authorized request commit on `refactor/post-mvp-quality` which changes `.github/windows-verification-request.txt` and whose commit message starts with `ci: request Windows verification`. The request file records the source candidate being verified. This permits an authorized GitHub connector commit to start one consolidated verification without manual dispatch. The workflow checks out the triggering commit SHA, not a moving branch. Ordinary code commits do not match the path filter. Release publication is separate and requires explicit authorization on master. The v0.1.1 portable preview also permits the one explicitly prepared request commit described below. Do not start a build for each source commit, rerun unrelated old runs, publish a release or install system tools. Require actual results and complete formatting/review before merge.

Keep these interactive cases in issue #1, and record NOT RUN until reproduced on Windows:

- Display identity: reorder identical display names; disconnect/reconnect a dock, use negative coordinates and mixed DPI, and change the layout with an ambiguous hardware ID. Confirm unique hardware profiles persist, ambiguous profiles are not silently migrated, and a known duplicate is not promoted during the running session. Check restart behavior separately; insufficient IDs cannot prove physical identity.
- Clipboard privacy: delay a supported format and a privacy marker; test markers advertised by another delayed marker, unreadable markers, owner/sequence changes, a new copy from the same owner while worker startup is pending, and recovery after a timed-out renderer. Change the clipboard/selection while the panel computes its actions; an obsolete preview or unchanged-stamp response must be revoked. For explicit clipboard file/image actions, change the owner, sequence or capture settings between preview, filesystem checks, confirmation and reread; stale data must be rejected. A recycled HWND with a different PID must not match the reviewed capture or authorize an automatic result write; verify an unknown non-null owner refuses conditional replacement. An independently valid image must remain readable after malformed text/file formats only when the privacy gate has passed. During an unchanged busy or timed-out clipboard version, repeated notifications must not restart rapid retries or bypass the bounded recovery schedule; a new version or explicit refresh starts a new cycle. With history both off and on, private content must never appear in preview/actions/history. Repeat alongside PasteBar and Flow Launcher; confirm no capture-only writes and no permanent lock after worker termination.
- Native Explorer: single/multiple selection and empty folder, non-filesystem items, Unicode and long paths, close/switch windows during query, unsupported/network contexts, and a busy provider. Validate actual local-path filtering, bounded failure, no clipboard mutation, and correct recovery.
- Native process lifetime: run the existing descendant/revocation fixtures and check timeout/cancellation/worker reuse under the target runner's nested job environment. Containment is lifetime management, not a sandbox.
- Selection: toggle pause/resume during a provider read and change the foreground target or application exclusions; verify that late data/status never revives old context. Verify the familiar UI status labels. For Windows history, reload or hide while a native query is pending; only identifiers belonging to the current single published view can be restored. For playback, verify that a missing specific session never falls back to global media keys, while generic controls still work. For Explorer and clipboard path views, compare ordering, omitted counts, folder and image flags; reload while an action is pending and verify the previous view cannot be used; aliases resolving to unsupported document types must not become actionable as documents.

The candidate's new Rust regressions require compilation and execution on a Rust-capable Windows environment. A passing mock UI run or a source inspection alone cannot establish these native behaviors.


## Post-MVP automated gate — 2026-12-05

[Windows verification run 47519477728](https://github.com/lgg/opensill/actions/runs/47519477728), exact commit [`052f4f1`](https://github.com/lgg/opensill/commit/052f4f1db65c1a8044ab8ae8329c21f6352aa5d6), succeeded on the existing self-hosted Windows x64 runner. The actual job log confirms pinned checkout, tracked Cargo.lock, installed Git/Node/Rust MSVC/Visual C++ preflight, and all six verification stages: UI contract, core tests, desktop check, desktop test check, desktop tests, desktop build. Duration of the build step: 46 minutes 19 seconds. The candidate application source is identical to `b419025`. No release publication, no new tools installed, no raw build logs or executable uploaded. Earlier request validation failures did not start native jobs. The previously logged test count belongs to a prior run and is not reported as the current count.

This satisfies the automated native gate for the tested source, not a complete hardware or security acceptance. Full rustfmt remains unevidenced (not a stage in this workflow); finish the outstanding formatting/independent review work before treating #3 as fully closed. Interactive monitor docking/DPI, Explorer/clipboard coexistence, and actual application/provider behavior remain in [#1](https://github.com/lgg/opensill/issues/1). A new CI run is not needed for this documentation-only record.


### Explicit formatting-only request

When the editing environment lacks rustfmt, the existing authorized Windows runner may perform a source-only formatting operation before consolidated verification. Update `.github/windows-format-request.txt` on the quality branch with an explicit commit message beginning `ci: request Windows formatting`. The separate workflow uses an isolated pinned public checkout and the existing installed Rust x64 MSVC toolchain; it runs `cargo fmt --all` and its check, not a build or tests. Only compressed bytes of changed tracked Rust source and their Git blob IDs are exported through allowlisted lines. Commit the verified formatted bytes separately; never export private diagnostic logs or build paths. No installs, release, or normal source-push trigger.


## Final formatting and review gate — 2026-12-05

The formatting-only [run 47525024169](https://github.com/lgg/opensill/actions/runs/47525024169) successfully ran installed `cargo fmt --all` and `cargo fmt --all -- --check` (Unix newlines) on the isolated source at `a457edd`. All 58 tracked Rust files were returned; their Git blob IDs were compared with the committed tree, and every non-Rust blob was unchanged. Mechanical formatting commit: [`f386db7`](https://github.com/lgg/opensill/commit/f386db7fea69c7b949a95ca154107ddef6ee0412). No compiler build, tests, installation or release took place in the formatting job.

The UI source-contract checker now accepts standard Rust whitespace and trailing commas, counts actual handler names, and explicitly checks the built-in dispatch range. Added two formatting-related self-tests. Post-format local checks: 708 mock UI assertions, 18 checker self-tests, 96 native handler definitions/registrations, 112 literal IPC invocations, 638 DOM references, 20 asset references across ten pages. No new Rust behavior changes were made after the successful native run 47519477728.

Final source-review pass revisited affected comments and source boundaries for clipboard privacy/publication, panel snapshot authorization, native selection/Explorer validation, process containment/worker transport, path and image reviews, history retention and state, core action policy and media/progress handling. No new confirmed in-scope defect identified in this pass; prior platform limitations and interactive cases remain in #1. This is a bounded source review, not exhaustive security certification. The final consolidated native verification is requested for the formatted candidate. Do not mark the final gate passed before the actual run finishes. No release authorization.

## Final locked Windows verification — confirmed 2026-12-08

Final locked Windows verification [47525644973](https://github.com/lgg/opensill/actions/runs/47525644973) completed successfully on 2026-12-05 at exact source [`4e3b072`](https://github.com/lgg/opensill/commit/4e3b072f012e13a7b5957aef84d38bcaef8033c1). The actual job log confirms pinned checkout, tracked Cargo.lock, installed-tool preflight and PASS for all six stages: UI contract, Core tests, Desktop check, Desktop test check, Desktop tests and Desktop build. The prior-run test count printed by the workflow is not a count for this run. Formatting evidence is [47525024169](https://github.com/lgg/opensill/actions/runs/47525024169), with all 58 tracked Rust file blobs verified after formatting. No further build is needed for evidence-only documentation edits. This is automated verification of the quality candidate, not interactive acceptance or a new release.

The source-hardening and automated evidence for issue #3 are complete as recorded in PR #4. The interactive checklist and post-MVP acceptance additions above remain NOT RUN until reproduced on the actual target. Do not mark those boxes passed, and do not publish a release or merge without the applicable maintainer authorization.

## Integrated quality gate — 2026-12-08

The final control audit corrected the action-editor mock DOM's no-op form reset in [`7e450b5`](https://github.com/lgg/opensill/commit/7e450b57f6b99b0675fe2b96bb8190a31687973f). Tests no longer manually clear form fields after the application reset; the fixture's defaults are restored by the mock, with direct assertions and self-checks. The full local mock suite passed 712 assertions and 21 checker self-checks. Deliberately removing the production reset caused the regression check to fail. The test-only change and documentation were the only differences after native verification; the Rust sources, application UI, dependencies and workflows were unchanged. No repeated native CI or release was needed. This evidence does not establish real-device acceptance.

PR #4 merged into master; issue #3 is closed. Issue #1 tracks real-device/manual acceptance only. Any reproduced defect should be tracked separately. Future product scope remains in issue #2.

## Portable v0.1.1 release authorization — 2026-12-08

The maintainer authorized a new Windows x64 portable EXE only. Installer bundling remains disabled. The release workflow can run through explicit manual dispatch on master, or through the specific master commit `release: publish portable v0.1.1` changing `.github/windows-portable-release-request.txt` to `v0.1.1`. The entry point, shared job and publication script each check authorization or the requested version; ordinary master pushes do not publish. The existing pinned checkout, locked portable profile, embedded UI, PE validation, private-path and identifier scan, draft upload checks and refusal to overwrite published assets are retained. The release body includes the exact commit and SHA-256. No additional CI verification, installer or tool installation is requested. Publication is not considered complete until GitHub reports the uploaded release asset.

## Portable v0.2.0 design release request — 2026-12-08

The maintainer authorized a new portable-only build with the redesigned dock. The explicit `release: publish portable v0.2.0` master commit changes the dedicated release request to v0.2.0. The release wrapper runs the existing locked Windows verification once before building the portable EXE, and publishes only after verification, executable/privacy checks and upload verification succeed. No installer or other asset is requested. Real Windows visual and AppBar acceptance remain separate; existing saved overlay preferences are preserved.

## Subsequent CI optimization — 2026-12-08

The v0.2.0 run remains pinned to its original revision and is not restarted by this change. Future explicit verification uses UI contract, one locked workspace test command (both Rust packages), then the non-test desktop build. Release mode uses the portable profile and custom-protocol feature for workspace tests and the final portable build, with the same persistent checkout/target, lockfile and remapped compiler flags. Redundant separate cargo check/test-check and non-portable release verification builds are removed; the release still fails before publishing on any failed test, compilation, PE/privacy scan or upload verification. Cargo may still need separate test/binary linking or rebuilds on changed features, toolchain or source. Existing persistent cache is retained, no cache upload and no ordinary-push trigger. No stale test result is reused as proof of the current commit.

Both entry points use a shared live monitor: only complete allowlisted stdout lines are forwarded, stderr and raw logs stay local, exit codes are preserved, and a 30-second heartbeat appears during long silent stages. A short monitor integration fixture runs before the requested build, including a rejected partial-line/private-path case and nonzero exit propagation. Actual PowerShell/Windows execution and timing improvements require evidence from the next explicitly authorized CI run.
The monitor fixture requires acknowledgement of the first status while the child is still running, then verifies that neither an unsafe partial line, an unterminated final line nor stderr is forwarded. Previous-run diagnostics are no longer printed as part of a fresh verification; only current-run status is shown. Explicit non-release verification retains the assertion-enabled `ci` profile; release tests use the shipping profile, with its existing debug-assertion setting unchanged.

## Reusable release contract

Future portable releases require consistent Cargo workspace/lockfile and Tauri versions, a matching tracked `.github/windows-portable-release-request.txt` value (vX.Y.Z), version-specific `docs/releases/vX.Y.Z.md` notes, and either an explicitly confirmed master dispatch or an exact master commit message `release: publish portable vX.Y.Z` changing the request file. The pinned checkout verifies its actual commit message and revision; workflow prefix checks alone are not authorization. Ordinary code edits do not trigger publication. Already published or conflicting tags/drafts are rejected before compilation and rechecked immediately before upload. The monitor uses explicit raw byte pipes and shared local files, preserving incomplete lines instead of relying on platform-specific Start-Process redirection. The next authorized Windows run tests both the monitor and version contract before any build. The previous v0.2.0 run remains pinned to the original commit.
Explicit verification requests can now also be made on master by changing only the dedicated verification marker with a commit message beginning `ci: request Windows verification`. The shared workflow serializes verification and publication using the existing concurrency group, so a requested verification can queue behind a pinned release without interrupting it. No release is requested by the verification marker. The previous quality branch remains supported.

## v0.2.0 publication recovery — 2026-12-08

Run 47998258191 passed all six checks, portable compilation and PE/privacy validation; the publication stage failed without exposing a specific HTTP status. Its attested EXE is 41,592,320 bytes, SHA-256 AAC9B73E78F1F38731223A2ED34CE1AC84CB6ED186AAF91778FD45548F9B524C, source b5d17496c4e457557900738402274b125610a71a. Run 48007244487 then passed the consolidated native verification and monitor self-tests on 9d80f28. The recovery path uses a separately authorized exact commit message and tracked JSON evidence; it does not compile or run tests again, and fails closed if the cached executable differs from the attested bytes. It repeats PE/privacy checks and publishes against the original build SHA, not the recovery commit. Future publication reports allowlisted API operation and HTTP status only, supports matching authenticated drafts with exact asset digests, refuses conflicting assets, and checks the published tag. No raw API responses or credentials enter public logs. Actual original publication error remains unknown because the previous wrapper did not expose it.

## Recovery result and current-head release contract

Recovery run 48016876771 completed its real Windows self-tests, validated the original failed run, and independently confirmed the exact cached EXE hash and privacy scan. GitHub rejected create-draft with HTTP 403. The original build revision has different workflow files from master; GitHub documents that the Actions GITHUB_TOKEN cannot authorize releases targeting revisions with differing workflow content (https://docs.github.com/en/rest/releases/releases). No tag or v0.2.0 release exists after the failed request. The exact server error body was not logged; this documented restriction is consistent with the observed failure.

For this recovery only, publish v0.2.0 against the current, explicitly authorized master release revision, preserving the original binary build revision separately in the release body. Before reusing the binary, fetch the exact build source, compare all tracked paths to the current pinned source, and reject any difference except the enumerated CI orchestration and release documentation paths. The original run evidence, exact size/SHA-256 and repeated PE/privacy checks remain mandatory. No assertion of a reproducible build is made. Do not change the original build evidence, fabricate a tag for a different product version, move an existing tag, or grant broader credentials. Normal releases still build the exact release revision. Both modes check the default branch head before starting expensive work and immediately before publishing; do not advance master during an active release. Stage subsequent development on a separate branch until the release is complete. A changed head is a hard failure, not a reason to redirect the tag silently.


## v0.2.1 visual refinement

The prior v0.2.0 portable was published successfully by recovery run 48017919766. This release is a new application build (not a recovery): borderless edge-to-edge material, native undecorated-window shadow disabled, transient feedback instead of a persistent debug row, complete local icon coverage, Desktop/Media/System tool groups, five-item combined contextual recommendation budget, compact audio controls and adaptive layout. Local evidence is in [VISUAL-DESIGN.md](VISUAL-DESIGN.md). Check native 100/125/150/200% DPI, actual left/right screen alignment, all four edges, mixed monitors/taskbars, Media and System controls, reduced motion and keyboard/ARIA behavior, scroll overflow and transient feedback. Existing stored profile dimensions and overlay/docked choices are preserved. No new installer. One authorized release job runs tests, build, privacy scan and publication; do not advance master during the active release.

## v0.2.2 candidate
Local source-level UI verification: 775 assertions across eleven suites, 21 test-harness self-checks, 48 required icon names. Seven Chromium settings layout fixtures exercised 900, 560 and 420 px widths, light/dark and diagnostics. Native Windows release CI and real-device visual/DPI/monitor acceptance are separate. Verify profile-specific pins in Independent and Hybrid modes, default hidden brand/context, opt-in context indicator, disabled widget pins, and settings navigation/save/reset/copy. Do not equate the CSS material with native Apple Liquid Glass.


Post-v0.2.2 follow-up: after the release request, a separate dock candidate corrects hidden identity width, pinned DOM order, focus recovery, hidden-control dispatch and vertical icon dimensions. Local mock evidence: 788 UI assertions across 11 suites, 24 checker self-tests, 48 required icon names. Nine Chromium geometry fixtures used the candidate HTML and layout-only CSS with synthetic DOM states. The published v0.2.2 binary does not include this follow-up.

## Verified dock follow-up — 2026-12-08

PR #5 merged into master at [`48f797b`](https://github.com/lgg/opensill/commit/48f797b6a10fd471d6df33702772c5a5bc5ce99c). The exact code candidate [`22548bf`](https://github.com/lgg/opensill/commit/22548bf309a125c213e400c15fb55360ef0a62ee) passed [Windows verification 48039656307](https://github.com/lgg/opensill/actions/runs/48039656307): monitor/release-contract self-tests, pinned checkout, locked UI contract, workspace tests and desktop build. Only README/contribution/status/roadmap documentation differs between the verified candidate and merge. No repeat CI is necessary for this evidence record. Local evidence: 788 UI assertions, 24 checker self-tests, 48 icon names, nine layout-only Chromium fixtures, and four mutation checks that rejected removal of the hidden-action guard, identity layout, pin ordering and playback focus identity. These follow-up fixes are integrated but not in the published v0.2.2 EXE. Real-device acceptance remains open in #1.
