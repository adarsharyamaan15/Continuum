# Roadmap

Continuum is an early alpha. Implemented features do not imply verification across all providers or platforms.

## Implemented

- Task lifecycle, append-only history, fenced leases, quota provenance, checkpoints, and automated handoff/recovery scenarios.
- Codex has recorded live runs. Experimental Claude Code project execution routes approvals through Continuum. Local tests exercised approval and denial, but shutdown verification failed under restricted process enumeration. Switching to weaker permissions requires project opt-in. See [provider evidence](PROVIDER_INTEGRATIONS.md).
- Desktop projects, conversation, memory search, export import, guided handoff, agent selection, and approval prompts.
- Process supervision, verified termination, quiescence checks, quarantine, and restart cleanup on Unix.
- Provider capability and billing checks, project security requirements, and prevention of weaker handoffs by default.
- Secret redaction, import sharing controls, CSP, IPC validation, and desktop CI configuration.

## Provider readiness

- Verify Claude shutdown, live cross-provider handoff and real usage-limit recovery.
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
