# OpenSill repository instructions

Applies to all work in this repository, including AI-generated code, automated edits, tests, scripts, documentation and code review.

Read [CONTRIBUTING.md](CONTRIBUTING.md) before changing code. It defines mandatory engineering and review rules. Read the relevant architecture/MVP documents and open issues. The post-MVP quality gate is [issue #3](https://github.com/lgg/opensill/issues/3).

## Non-negotiable quality rules

- Fix the root cause. Never use a comment to justify defective code, a missing validation, an ignored error, a race, a security gap, an incomplete implementation or an avoidable workaround.
- Comments explain non-obvious intent, invariants, API contracts, ownership and genuine limitations. They must match the implementation. Keep useful comments; do not delete them to conceal a problem or optimize comment count.
- Prefer readable, cohesive and typed code over accumulating special cases, dense expressions, magic strings or duplicate implementations. Refactor the affected boundary when a patch would otherwise add fragile complexity.
- Handle failures explicitly. Best-effort behavior is acceptable only for genuinely optional operations with bounded impact and appropriate safe diagnostics. Do not silently hide primary-operation failures.
- Preserve existing functionality and security. A clean-looking diff that weakens privacy, authorization, consent, validation or lifecycle guarantees is not acceptable.
- Do not claim a guarantee that is not enforced and tested. If a necessary platform limitation remains, describe its actual impact, mitigation and verification; track unresolved material debt explicitly rather than calling it fixed.

## Execution

- Before editing, identify the invariant, root cause, existing implementation and tests. Add regression tests for changed behavior. Review surrounding code and all affected comments after the change.
- Follow the definition of done in CONTRIBUTING.md. Do not mark an issue complete without evidence.
- Keep source changes separate from mechanical formatting when practical. Keep public README product-focused; implementation details belong in developer documentation or tracked issues.
- Code-first: use available local checks. Do not initiate CI, a runner job, a system/tool installation, a deployment or a release without explicit maintainer authorization for the relevant action. For an authorized consolidated Windows verification, use manual dispatch or the dedicated request commit documented in `docs/WINDOWS-ACCEPTANCE.md`; never update the request file during ordinary code edits. Do not leak local account names, machine identifiers, credentials or absolute paths in project-generated logs or public binaries. GitHub-managed runner metadata is outside project control.
