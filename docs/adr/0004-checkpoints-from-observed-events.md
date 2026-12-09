# ADR 0004: Checkpoints are derived from observed events, not agent summaries

- Status: accepted
- Date: 2026-12-09

## Context

The obvious way to hand off is to ask the outgoing agent to "summarize what you did". That fails exactly when it matters most: when the agent hit a hard limit, crashed or was killed. It is also unverifiable, because the summary may be wrong.

## Decision

- Adapters translate each provider's stream into normalized `AgentEvent`s. The orchestrator appends every event to SQLite before reacting to it.
- A checkpoint is a deterministic fold over those events (completed and interrupted subtasks, files and hashes, commands, tests, decisions, errors, approvals), plus live inspection of the workspace (hashes, Git state).
- Agents *may* contribute decisions as events, but nothing in the checkpoint depends on an agent cooperating at the end.
- Checkpoints are validated against disk before use; an invalid one pauses the task rather than handing off.

## Consequences

- Reactive failover and crash recovery use exactly the same code path as proactive handoff.
- Real adapters must map provider events faithfully (for example Codex `item/fileChange/*`, `turn/completed`). Adapters also reconcile filesystem snapshots for writes the provider does not report. Snapshot size and file-count limits restrict this coverage; see the [security model](../SECURITY.md).
