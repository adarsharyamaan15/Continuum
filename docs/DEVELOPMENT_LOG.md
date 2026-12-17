# Development history

This is a historical summary of implementation milestones, not a current compatibility or test report. Current behavior and limitations are documented in the [architecture](ARCHITECTURE.md), [provider integrations](PROVIDER_INTEGRATIONS.md), and [roadmap](ROADMAP.md).

## 2026-12-09

### Continuity engine

Implemented the task state machine, append-only SQLite history, fenced workspace leases, quota provenance, event-derived checkpoints, handoff, recovery, and deterministic mock scenarios. Added architecture decision records and a simulated orchestration demo.

### Desktop and provider integration

Added the Tauri desktop application, Codex app-server adapter, experimental Claude Code adapter, project memory with FTS5 search, conversation export parsing, guided handoff, and snapshot-based change tracking. Recorded live Codex runs with CLI `0.175.0`; the older `0.149.1` was rejected by the service for the tested model. Corrected Git inspection for projects nested inside larger repositories.

### Execution and security hardening

Added process-group supervision, termination verification, restart orphan cleanup, workspace quarantine, billing-environment filtering, secret redaction, untrusted import framing, memory sharing controls, CSP, IPC validation, and a desktop CI job. Real-process tests cover shutdown, escaped writers, and restart recovery. See the [historical hardening audit](HARDENING_AUDIT.md).

### Provider eligibility

Added a capability matrix, runtime authentication and billing assurance, project security requirements, and checks against weaker handoffs. Codex validates the reported model provider. Claude's supported authentication-status command is parsed, but the execution adapter remains blocked and unverified end to end.

## 2026-12-10

### Provider eligibility enforced and verified

- Agent selection now evaluates every available agent against the project's security requirements and refuses handoffs that would weaken guarantees.
- The agent cards in the desktop app show sign-in, billing and the exact blocking reasons.
- Read-only checks confirmed the Codex `account/read`, credits and `modelProvider` fields, and the `claude auth status` field shape.
- The Claude blocker text was corrected: Anthropic documents conditions for running Claude Code in products, and Continuum has not been reviewed against them. Claude remains blocked.
- Tests: 103 passing in the root workspace and 4 in the desktop backend. 17 of the root tests are new: capability rules, Codex and Claude assurance parsing, Claude start refusal, and four orchestrator scenarios.
- Mutation check: disabling eligibility enforcement made three scenarios fail.
- The live Claude ↔ Codex handoff was not run, because Claude execution is blocked.

### Hardened Codex workflow

- Conversation imports now have explicit limits enforced while reading: streaming JSON parsing, decompression capped by byte count rather than archive metadata, refusal of unsafe archive entries, and an atomic project+memory write. 12 adversarial tests were added.
- Approval reuse is now scoped to the execution context: provider, working directory, sandbox, environment digest and policy digest. Requests with an unknown context are never remembered, and denials apply in any context. The Codex adapter now refuses approval requests that have no command.
- A fresh, uncached billing check runs immediately before each execution.
- Checks: 124 root tests and 4 desktop tests pass, plus 3 opt-in live Codex tests (adapter, full engine workflow, cancellation of a running command), all passing.
- Mutation checks covered context-scoped reuse and the fresh re-check.
- Restart recovery with real Codex and real usage-limit events remain unverified.
- Proposed designs: per-execution worktrees (ADR 0006) and an operation ledger (ADR 0007).

### Operation ledger (ADR 0007, bounded Codex version)

- **Baseline:**
  - The 3 previously reported failures reproduce at commit `16be07b` (root workspace: 94 passed, 3 failed). They are the 3 `real_process_handoff` tests: at `16be07b` the test agent has no billing check, so the fail-closed eligibility rule blocks it. They are fixed in the working tree, not on GitHub.
  - Process listing now uses the POSIX `ps -A -o` form instead of BSD-only `-axo` (Linux CI).
  - Hosted CI on `16be07b` (GitHub Actions run 48274710521):
    - Ubuntu: the same 3 test failures.
    - Windows: clippy failed (`parse_ps` is unused on non-Unix, `-D dead-code`). It is now allowed there; not yet confirmed by a hosted run.
    - Both macOS jobs: cancelled after 15 minutes without running a step, so no hosted macOS result exists.
- **ADR 0007 corrected and accepted:** no "no prompt means no effect", no idempotence inferred from scope, partial outcomes for failed or cancelled commands, digests are not idempotency keys, five separate state dimensions.
- **Implemented:**
  - ledger model, storage (schema v5, append-only) and Codex/mock reporting;
  - reconciliation at run end and restart;
  - the recovery gate, enforced before any agent starts and before completion;
  - checkpoint and prompt summaries, plus a minimal desktop list and review card;
  - desktop requests are no longer marked idempotent.
- **Tests:** 146 root and 4 desktop tests pass, including 7 deterministic ledger scenarios. Mutation checks: disabling the gate fails 6 of the 7 scenarios; disabling reconciliation fails 2.

### Operation-ledger verification pass

- **Bugs confirmed and fixed:**
  1. A late completion after Continuum closed an operation made its outcome certain.
  2. Reviews were not invalidated by later evidence.
  3. Identity wasn't run-scoped, so a reused provider item id in a later run merged into the earlier record.
  4. A failed workspace command inside a subtask that would be redone was never reviewed, so a partial append could be replayed silently.
  5. The retry card's footer and the "Keep paused" feed line were misleading.
- **Compatibility:**
  - A synthetic v3 database (the published schema) upgrades with tasks, approvals, checkpoints and memory sharing intact.
  - Legacy approvals stay non-reusable.
  - Checkpoints without `operations` load, and re-serialize byte-identically.
  - Migration v5 was revised in place; it was never published.
- **Live Codex:** a successful command, a cancelled command and a real app crash with restart were all run. Surviving-process reaping was not exercised.
- **Desktop:** the crash, restart, retry and review flow was exercised in a debug build against a backed-up copy of the app database, which was restored afterwards. No frontend test runner exists.


## 2026-12-11 through 2026-12-17

The desktop orchestrator now suggests agents and coordinates dependent team steps. Chats create projects, and the office scene presents seats with skills and roles. Project restore points and preview controls support reviewing changes. Memory import and context selection help manage token use. Telegram provides paired remote control.

See [projects](adr/0009-every-chat-is-a-project.md), [restore and preview](adr/0010-restore-points-and-preview.md), [memory](adr/0011-memory-models-and-token-minimizer.md) and [Telegram](adr/0012-telegram-remote-control.md). Live cross-provider recovery and Telegram verification remain open.
