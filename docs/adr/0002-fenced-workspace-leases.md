# ADR 0002: Fenced leases for workspace ownership

- Status: accepted
- Date: 2026-12-09

## Context

During a handoff, two agents briefly exist: the outgoing one, which may still be finishing or may ignore a stop request, and the incoming one. If both write, the workspace is corrupted and the checkpoint is wrong.

A simple "owner" flag is not enough: an agent told to stop may still hold a handle and write later. Distributed systems solve this with **fencing tokens**: every grant of ownership carries a number that only increases, and writes with an old number are refused.

## Decision

- A workspace has at most one holder. `acquire` fails while it is held.
- Every `acquire`, `revoke` and `release` increments an epoch. A `Lease` is `(agent, epoch)`.
- `GuardedWriter::write` holds the workspace lock for the duration of the write and checks `holder == lease.agent && epoch == lease.epoch`. Rejected writes are logged.
- The orchestrator revokes the lease **after** it has confirmed the agent stopped (or terminated it), and **before** building the checkpoint. Checkpoint validation fails if the workspace is still owned.
- For out-of-process agents, which cannot be forced through the guarded writer, the same guarantee comes from process supervision (the agent process is gone) plus checkpoint validation (any file whose hash differs from the last observed write blocks the handoff).

## Consequences

- Proven by `no_simultaneous_workspace_writes`: an agent that ignores the stop request is terminated, its writes stop before the next agent's begin, and its retained handle is rejected afterwards.
- The epoch is in memory per app instance. Across restarts, safety comes from the runner claim in SQLite and from recorded process identities, restart cleanup, and quiescence checks (see [ADR 0005](0005-process-supervision-and-execution-safety.md)).
