# Contributing to OpenSill

These engineering rules apply equally to humans and automated contributors. [AGENTS.md](AGENTS.md) makes them explicit for coding agents. See [architecture](docs/ARCHITECTURE.md), [MVP scope](docs/MVP.md) and [roadmap](docs/ROADMAP.md).

## Getting involved

Report bugs and propose features in [GitHub Issues](https://github.com/lgg/opensill/issues). Include reproducible steps, application and Windows versions, and relevant display configuration. Remove personal data, clipboard contents and local paths from diagnostics. For substantial changes, discuss the scope in an issue before submitting a focused pull request.

## Development setup

Follow the [source build instructions](README.md#build-from-source). Run the relevant local checks from the repository root:

```powershell
node tests/ui-contract.cjs
cargo test --locked -p opensill-core
cargo test --locked -p opensill-desktop
```

For the full local Windows verification, use:

```powershell
powershell -NoProfile -File scripts/verify-windows.ps1 -Locked
```

See the [documentation index](docs/README.md) for architectural context, SDK examples and acceptance records. Final licensing terms are pending; read the [licensing policy](docs/LICENSING.md) before copying or redistributing project code.

## Code quality and comments

**Fix defects in code; never excuse them in comments.** A comment is not a validation, test, synchronization primitive, error handler or implementation.

| Required | Not acceptable |
| --- | --- |
| Explain why a non-obvious design or platform constraint exists. | Explain away a known defect or missing requirement. |
| Document Win32/COM contracts, ownership, synchronization, safety and privacy invariants. | Assert a guarantee the code does not enforce. |
| State a real limitation precisely, with bounded behavior and a tracked resolution if needed. | Hide an avoidable workaround behind words such as “intentional”, “fallback” or “temporary”. |
| Keep comments and implementation consistent. | Delete or weaken a comment to conceal an unresolved mismatch. |
| Use named functions, types, constants and explicit state transitions. | Add layers of conditionals and comments where the architecture needs repair. |

Do not impose a zero-comment rule or a comment-count target. A necessary compatibility adapter, retry or fallback is legitimate when the platform constraint is verified, the behavior is bounded, failures are explicit and tests establish its contract. Prefer the simpler correct implementation; document why a non-obvious alternative is needed. If a material workaround cannot be removed now, record its issue, rationale, risk, mitigation and exit criteria, and obtain maintainer agreement before treating the work as complete.

## Architecture and implementation

- Keep the Rust Core independent of OS, network, UI and process authority; put native effects behind explicit adapters.
- Use typed states and errors for policy, lifecycle and authorization. Human-readable messages are presentation, not control-flow contracts.
- Prefer cohesive modules and shared primitives. Split by responsibility, not arbitrary line counts. Avoid both copy-paste duplication and speculative abstractions.
- Avoid dense multi-statement lines, cryptic identifiers, unexplained constants and unnecessarily complex conditions. Format Rust consistently with rustfmt; keep JS, HTML, CSS and PowerShell readable. Separate formatting-only and behavior changes when practical.
- Preserve IPC boundaries, consent, capture privacy, input limits, cancellation, multi-monitor behavior, compatibility and stored user data. Native code must enforce safety; UI restrictions alone are insufficient.
- For concurrency and native resources, review ownership, ordering, race windows, timeouts, partial failure, cleanup, and retry behavior. A comment describing intent does not make an operation atomic. Document unsafe preconditions and check them at the actual effect boundary.
- Never swallow errors in critical operations. Optional best-effort work may fail without failing the primary operation only when the impact is bounded and appropriately observable. Do not log secrets, captured content or local paths.

## Review and definition of done

Before a change is considered complete:

- [ ] Root cause identified; solution is the simplest correct implementation consistent with project architecture.
- [ ] Existing behaviors preserved, security/privacy checks enforced in code, edge cases and failure paths reviewed.
- [ ] No new unjustified workaround, duplicate logic, hidden primary failure, misleading comment or placeholder.
- [ ] Comments in affected code explain current intent and constraints accurately; useful comments retained.
- [ ] Regression tests cover the defect and relevant error/race cases. Pure domain tests and native adapter tests are separated where practical.
- [ ] Relevant local checks executed if tools are available. Report actual results, skipped checks and reasons separately; a successful compile is not proof of interactive behavior.
- [ ] Diff reviewed for readability, maintainability and unintended changes. Remaining material debt is explicitly tracked and not presented as resolved.

## Verification and release policy

Use the existing test commands and [Windows acceptance runbook](docs/WINDOWS-ACCEPTANCE.md). Keep dependency resolution locked. Use installed tools only; report missing prerequisites. CI, runner jobs, system/tool installation, deployments and release publication require explicit maintainer authorization for the relevant action. Avoid automatic retries and unnecessary builds; preserve cache reuse. Do not publish raw diagnostic logs or binaries containing private build paths. GitHub-managed metadata is not controlled by project scripts.

Manual hardware acceptance is separate from automated verification; never mark it passed without evidence. Public README describes the product and how to use it, not development history.

## Project tracking

Current acceptance and engineering work is tracked in [GitHub Issues](https://github.com/lgg/opensill/issues). Historical quality gates and evidence are retained in [Implementation status](docs/IMPLEMENTATION-STATUS.md).
