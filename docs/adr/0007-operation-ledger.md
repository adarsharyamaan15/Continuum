# ADR 0007: Operation ledger (accepted, bounded Codex implementation)

- Status: **accepted** (revised 2026-12-10 after review; first version implemented for Codex)
- Related: [ADR 0004](0004-checkpoints-from-observed-events.md), [ADR 0005](0005-process-supervision-and-execution-safety.md), [CHECKPOINT_PROTOCOL.md](../CHECKPOINT_PROTOCOL.md)

## Problem

Checkpoints know files, completed commands and tests. They cannot tell whether an operation that was running when an agent stopped had effects outside the files (a push, a deployment, a migration, a payment), or whether repeating it is harmless. The next agent, or a resumed run, may repeat it.

## What the ledger is, and what it is not

The ledger **records** what Continuum observed about each significant operation, and **gates resumption** when an outcome is uncertain. It does **not**:

- guarantee exactly-once execution of anything;
- prevent an agent from running an equivalent command again (it has no control over what an agent chooses to run inside its sandbox);
- make external systems transactional;
- prove an operation had no external effect.

## Corrections to the first draft (2026-12-10)

| Draft assumption | Correction |
|---|---|
| A command that ran without an approval prompt had no external effect. | Not sufficient. The absence of a prompt only means the provider didn't ask. Scope is limited only by **inspected** sandbox evidence: the effective `SandboxPolicy` that Codex reports for the session (`workspaceWrite` with `networkAccess: false` and known writable roots), with no approved escalation linked to the item. If that evidence is missing or weaker (`dangerFullAccess`, network enabled, extra writable roots, unknown policy), scope is **unknown**. Even with the evidence, the claim relies on Codex's own sandbox enforcement, which Continuum does not verify. |
| Workspace-local operations are idempotent and may be re-run. | Not automatically. A workspace-local operation (a local database migration, `npm install`, a code generator) can be non-idempotent. The ledger never infers replay safety from scope. |
| A completed ledger entry prevents repetition. | It doesn't. A completed entry is information for the next agent ("already done, don't repeat"). This part is **advisory**. |
| Failed or cancelled means "nothing happened". | A failed or cancelled command may already have produced partial effects, outside the workspace included. Its outcome certainty is **partial**, not "none". |
| The argument/context digest is an idempotency key. | It only identifies the recorded context. It says nothing about whether an external system would treat a repeat as a duplicate. |

## Model: five separate dimensions

Each operation's state is **derived** by folding its append-only events. Five independent fields are derived; none is inferred from another.

1. **Lifecycle:** `requested` (Continuum saw it before dispatch) → `started` → `completed` | `failed` | `declined` | `cancelled` | `interrupted` (closed by Continuum when the run ended or the app restarted without a provider report).
2. **Authorization:** `not_requested` (the provider ran it under its own policy) | `pending` | `approved` | `denied` | `unknown`.
3. **Side-effect scope**, with the evidence that supports it:
   - `none`: `readOnly` sandbox policy without network;
   - `workspace`: `workspaceWrite` without network and no linked escalation;
   - `local_system`;
   - `external`: raised by a known pattern or by an approved network or write escalation;
   - `unknown`: the default.

   Patterns can only **raise** risk.
4. **Outcome certainty:**
   - `confirmed`: completion reported with exit code 0;
   - `partial`: failed or cancelled; effects may have happened;
   - `unknown`: never reported finished, or conflicting reports.
5. **Replay-safety evidence:** `none` (the default, and the only value this version derives), or provider hints recorded for display, such as `commandActions` read/search ("best-effort parsing" per OpenAI) or an MCP `readOnlyHint`. **Hints never establish safety.**

## Recording

| Moment | Who controls it | What is recorded |
|---|---|---|
| Approval request for an escalated command or file change (Codex sends `itemId` before it runs) | Continuum (the command cannot run without the decision) | `requested`, then the authorization decision |
| `item/started` for `commandExecution`, `fileChange`, `mcpToolCall` | Codex dispatches by itself | `started`: **observed after it began**. This is an explicit limitation: sandboxed commands are never seen beforehand |
| `item/completed` | Codex | `completed`, `failed` or `declined`, with the exit code |
| Run ends (any reason) with open operations | Continuum, after the safety verdict | `interrupted`, certainty `unknown` |
| App restart with open operations | Continuum, at startup | `interrupted`, with reason `restart` |

Correlation: task, run (one id per agent execution), agent, provider session (Codex thread id) and provider item id, plus the subtask in progress when the operation was first reported.

**Identity (revised in the verification pass, 2026-12-10).** The key is `(task, run, agent, session, item)`.
- Repeated or out-of-order reports **within one run** update one record.
- A report from **another run** is always a new operation, even if the provider reused its identifiers (for example a resumed session). It is linked to the earlier one through `prior_operation`, so it can neither erase the earlier operation's uncertainty nor inherit its review.
- Events without an item id cannot be correlated and create separate records.
- A same-run report whose details differ materially (kind, command text, working directory or sandbox; omitted fields don't count) is kept as an `observation_changed` event.

Event-handling rules:
- **Duplicate completions:** the first terminal event wins; later ones are kept but ignored, with a note.
- **Conflicting completions** (e.g. completed and failed): certainty `unknown`.
- **Completion without a start:** accepted, with the note "start not observed".
- **Start after completion:** the terminal state is kept.
- **Late completion** after Continuum closed the operation as interrupted: noted, but the outcome stays `unknown`. A late report never makes an outcome certain.
- **Review invalidation:** any material event after a review (a late completion, a changed observation, a new authorization) clears the review, so the operation must be reviewed again. Exact duplicates are not material.

**Coverage limits.** The ledger sees only what the provider reports:
- **Pattern matching:** pattern checks are text-based and can't see inside scripts (`./deploy.sh`, `make release`, `npm run x`). Variables, aliases and anything run by subprocesses are invisible to them.
- **Compound commands:** these are split on `;`, `&&`, `||`, `|` and newlines; a match in any part raises the risk of the whole command.
- **What isn't reported at all:** anything the provider doesn't report as an item, such as work done by hooks or by MCP servers internally.
- **Commands that aren't recognised** keep the default: scope unknown.

## Enforcement: recovery gate

Before any agent starts work on a task, and before a task is reported complete, the orchestrator finds operations that **need a decision**. Scope `none` (a read-only sandbox without network) is never gated. Otherwise:
- certainty `unknown`: always;
- certainty `partial` (failed or cancelled after starting): when the scope is `local_system`, `external` or `unknown`, **or when the operation may be replayed**, because its subtask isn't complete (or it isn't attributed to one) and the next agent will redo it.

The rule separates three situations (revised in the verification pass):
1. **Ordinary failure.** A command failed inside a subtask the same agent went on to complete. The agent saw it and handled it. It is listed for the next agent but not gated.
2. **Possible replay.** The command was interrupted, or failed or was cancelled inside a subtask that will be redone. It is gated, even inside the project folder: workspace confinement doesn't make a replay safe, and a nonzero exit code doesn't mean nothing happened (for example a partial append).
3. **Explicit authorization to retry.** Redoing an interrupted subtask that isn't declared idempotent needs its own retry approval, which lists what the subtask had already run. Confirmed operations inside a redone subtask are covered by that retry decision (or by the spec's idempotence declaration), not gated one by one.

Each gated operation is shown with its subject, its outcome, how far it could reach, the evidence for that, and **what continuing authorizes**. That is either "the next agent will redo subtask X, which may run this again", or "work carries on; Continuum won't re-run it". The user chooses:
- **"Continue: I've checked the outcome"**: recorded as a review bound to that operation id. It records that the user checked. It doesn't prove the outcome and doesn't prevent duplicates. It is invalidated by later material evidence.
- **"Keep paused"**: the task pauses.

A decision for one operation never resolves another. No agent starts while any gated operation is unresolved. **This gate is enforced.**

Separately, an interrupted desktop request is **no longer assumed to be safe to repeat**. Desktop subtasks are created as non-idempotent, so re-running an interrupted request needs a decision too.

## Advisory parts (not enforced)

- The checkpoint and the next agent's context list unresolved, partial and completed operations ("verify before repeating"; "already done, don't repeat").
- Nothing stops an agent from running the same command again inside its sandbox. Only an OS or provider mechanism could do that, and none is used.

## Tests

Deterministic mocks and local fixtures (no real pushes, payments, deployments or remote databases) cover:
- a crash after an effect but before the completion was recorded;
- a cancellation with a partial outcome;
- duplicate completion events;
- missing start events and missing completion events;
- a failed command that had already changed state;
- a non-idempotent local action;
- a compound command containing an external action;
- a restart with an unresolved operation;
- a decision bound to one operation leaving another gated.

## Verification status (2026-12-10)

- **Deterministic:** 12 orchestrator scenarios, plus core, storage, checkpoint-compatibility and migration tests. Mutation checks cover the gate, reconciliation, the replay rule, review invalidation and run-scoped identity.
- **Live Codex (codex-cli 0.175.0):**
  - A successful command was recorded with run, thread and item ids and Codex's reported `workspaceWrite`/no-network sandbox, and went `Started` → `Finished(Completed, 0)`.
  - A cancelled `sleep`: Codex reported no completion. Continuum closed the operation as `interrupted`/`unknown`, and it needs review.
  - A real app crash (SIGKILL of the process running the engine), then restart: the operation was closed on restart, resumption paused at the gate, and Codex was not started again.
  - **Not exercised live:** reaping a Codex process tree that *survives* the crash. In the observed runs, Codex and its command exited with the killed app.
- **Desktop app:** the crash, restart, retry-approval and review card flow was exercised manually in a debug build. There are no automated frontend tests.

