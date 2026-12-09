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
- Verify real Codex usage-limit failures and mid-turn interruption behavior.
- Route Claude approval requests through Continuum where supported.
- Validate imports with real exports; explore importing Codex sessions through supported interfaces.

## Planning and continuity

- Agent-proposed multi-step plans for proactive handoff within a desktop request.
- Quota scheduling with freshness, reset times, reserves, and anti-thrashing behavior.
- An operation ledger and verification before retrying external side effects.
- Context budgeting benchmarks and role-based routing.

## Isolation and product coverage

- Per-execution worktrees with reconciliation and conflict handling.
- Explicit reporting of skipped snapshot files and incremental hashing.
- Windows process supervision, Cursor integration, and signed distribution builds.
- Frontend automated tests, project removal, and retention controls.
