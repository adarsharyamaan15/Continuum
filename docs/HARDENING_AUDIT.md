# Hardening review

This summary records hardening work from 2026-12-09. It is not a certification or a fresh test report. Current boundaries are described in the [security model](SECURITY.md) and [provider integrations](PROVIDER_INTEGRATIONS.md).

## Implemented mitigations

| Area | Implementation |
|---|---|
| Process lifetime | Process-group supervision, tracked descendants, signal escalation, and termination verification |
| Workspace transfer | Quiescence checks, execution-safety verdicts, quarantine on uncertainty, and checkpoint validation |
| Restart recovery | Persisted process identities and cleanup of unreleased executions |
| Authentication and billing | Supported account-status checks, billing-environment filtering, provider eligibility checks, and Codex model-provider validation |
| Stored secrets | Best-effort pattern redaction before persistence and event broadcast |
| Imported conversations | Untrusted-reference framing, per-entry sharing controls, and context budgets |
| Desktop interface | Content Security Policy, restricted Tauri capabilities, and IPC input validation |
| Validation configuration | Core workspace CI and a separate macOS desktop job; configuration alone does not establish a passing CI run |

## Remaining limitations

- Process groups are not an OS security boundary. A silent descendant that escapes before observation can evade detection.
- Fenced leases constrain in-process writers; external providers write directly to the workspace. Per-execution worktrees remain planned.
- Subscription sign-in and environment filtering cannot guarantee zero extra charges. Unknown credit telemetry remains unknown.
- Codex has recorded live runs. Experimental Claude Code project execution routes approvals through Continuum. Local tests exercised approval and denial, but shutdown verification failed under restricted process enumeration. Switching to weaker permissions requires project opt-in. See [provider evidence](PROVIDER_INTEGRATIONS.md).
- The [operation ledger](adr/0007-operation-ledger.md) tracks observed operations and gates recovery after interruption. Unobserved effects can still repeat.
- Snapshot coverage skips files over 5 MiB and excluded directories and is capped at 50,000 files; skipped-file reporting remains planned.
- Real-export import validation, frontend automated tests, retention controls, and Windows execution supervision remain incomplete.

## Verification scope

The repository includes deterministic orchestration tests, real-process shutdown and recovery tests, and opt-in live Codex tests. Historical live Codex runs are recorded in the provider guide. Automated mock scenarios do not establish live cross-provider handoff compatibility.
