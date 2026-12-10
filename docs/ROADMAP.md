# Roadmap

Continuum is an early alpha. Implemented features do not imply verification across all providers or platforms.

## Implemented

- Task lifecycle, append-only history, fenced leases, quota provenance, checkpoints, and automated handoff/recovery scenarios.
- Codex app-server adapter with recorded live runs; experimental Claude Code adapter with execution currently blocked.
- Desktop projects, conversation, memory search, export import, guided handoff, agent selection, and approval prompts.
- Process supervision, verified termination, quiescence checks, quarantine, and restart cleanup on Unix.
- Provider capability and billing checks, project security requirements, and prevention of weaker handoffs by default.
- Secret redaction, import sharing controls, CSP, IPC validation, and desktop CI configuration.

## Provider readiness

- Reconcile Claude's integration block with current provider terms before enabling execution; verify stream events, permissions, and live cross-provider handoff.
- Add CLI version compatibility checks and clearer update guidance.
- Verify real Codex usage-limit failures, partial writes after mid-turn interruption, and restart recovery with real Codex (cancellation of a running command is verified).
- Route Claude approval requests through Continuum where supported.
- Validate imports with real exports; explore importing Codex sessions through supported interfaces.

## Planning and continuity

- Agent-proposed multi-step plans for proactive handoff within a desktop request.
- Quota scheduling with freshness, reset times, reserves, and anti-thrashing behavior.
- Operation ledger: implemented for Codex and mocks with a recovery gate ([ADR 0007](adr/0007-operation-ledger.md)). Next: verify it against real interrupted Codex commands, cover more provider item types, and evaluate provider-level enforcement (none is used today).
- Context budgeting benchmarks and role-based routing.

## Isolation and product coverage

- Per-execution worktrees with reconciliation and conflict handling (design proposed: [ADR 0006](adr/0006-per-execution-worktrees.md)).
- Explicit reporting of skipped snapshot files and incremental hashing.
- Windows process supervision, Cursor integration, and signed distribution builds.
- Frontend automated tests, project removal, and retention controls.
