# Checkpoint protocol (schema v1)

A checkpoint is a portable description of where a task stands. It lets a *different* agent continue the task with no access to the previous agent's conversation.

Source of truth: `crates/checkpoint-engine/src/lib.rs`. Example: [`protocols/checkpoint-v1.example.json`](../protocols/checkpoint-v1.example.json) (a real proactive-handoff checkpoint produced by the mock demo, with IDs replaced by placeholders).

## Design rules

1. **Built from observed events, not from agent summaries.** The orchestrator records every normalized agent event in the append-only event store. The checkpoint is a deterministic fold over those events plus the workspace on disk. If an agent dies without a word, the checkpoint can still be built.
2. **No private provider state.** No conversation transcripts, hidden reasoning or provider session tokens.
3. **Validated before use.** A checkpoint is only used to resume if it passes validation against the real workspace.
4. **Immutable.** Stored checkpoints cannot be updated or deleted (SQLite triggers).
5. **Labelled.** `contains_simulated_data` is true when any input came from a mock agent or mock telemetry.

## Fields

| Field | Type | Meaning |
|---|---|---|
| `schema_version` | int | `1`. Unknown versions fail validation. |
| `checkpoint_id` | string | Unique id. |
| `created_at` | ms since epoch | |
| `project_id`, `task_id` | string | |
| `objective` | string | The user's original objective. |
| `acceptance_criteria` | list | Machine-checkable: `file_exists`, `file_contains`, `all_subtasks_completed`. |
| `constraints` | list of string | User instructions every agent must honour. |
| `status` | task state | State when written. |
| `reason` | tagged | `proactive_handoff_preliminary`, `proactive_handoff`, `reactive_failover`, `crash_recovery`, `no_eligible_agent`, `blocked`, `cancellation`, `completion`. |
| `completed_subtasks` | list `{id,title,agent}` | First completion of each subtask, with who did it. |
| `pending_subtasks` | list | Plan order, excluding completed. |
| `interrupted_subtask` | id or null | Started but not completed when the agent stopped. |
| `decisions` | list of string | Architectural/implementation decisions the agents recorded. |
| `files` | list `{path, sha256, last_writer}` | Last observed write per file. |
| `workspace` | tagged | Git `repository {head, branch, changed_paths}`, `not_a_repository`, or `git_unavailable`. |
| `commands` | list | Program, args, exit code, output excerpt, `external_side_effect`. |
| `tests` | list | Suite, passed, failed. |
| `known_errors` | list | Errors observed, including crashes. |
| `unresolved_problems` | list | Derived: interrupted subtasks, failing suites. |
| `pending_approvals` | list | Approval requests with no decision yet. |
| `permission_grants` | list | User decisions (`approve`/`deny`, `once`/`task`). |
| `previous_agent` | id | The outgoing agent. |
| `recommended_next_action` | string | Derived deterministically: redo the interrupted subtask, or start the next pending one, or verify. |
| `last_event_seq` | int | Highest event included. |
| `contains_simulated_data` | bool | |
| `operations` | list | Operation ledger summaries (ADR 0007): subject, agent, lifecycle, authorization, certainty, scope with evidence, notes, `needs_decision`. Optional: absent in checkpoints written before it existed (read as empty), and omitted when empty, so those checkpoints re-serialize to identical bytes and keep their digest. Each summary also carries `subtask` and `redo_pending` (both optional). Operations needing a decision are also listed in `unresolved_problems` and change `recommended_next_action`. |

## Validation

Errors (block resumption; the task is paused instead):

- `unsupported_schema`
- `unknown_subtask`: a completed subtask is not in the task.
- `subtask_both_completed_and_pending`
- `workspace_still_owned`: someone still holds the workspace lease, so the outgoing agent is not confirmed stopped.
- `unobserved_modification`: a file's hash on disk differs from the last observed write.
- `file_missing`, `file_unreadable`
- `preliminary`: preliminary checkpoints are written while the agent is still running and are never used to resume.

Warnings (recorded, not blocking):

- `untracked_change`: Git reports a change no agent write accounts for (for example the user edited a file).

## Digest

`digest` = SHA-256 of the canonical JSON encoding, stored next to each checkpoint to detect corruption.

## Context package

`context_package(checkpoint)` derives what the incoming agent receives: objective, constraints, criteria, completed (do-not-repeat) and remaining subtasks, the interrupted subtask, decisions, modified files, known errors, unresolved problems, task-scoped permission decisions and the recommended next action. `ContextPackage::render_prompt()` turns it into plain-text instructions for a real CLI agent.

## Versioning

Additive fields may be introduced within v1 only if older readers can ignore them. Any change in meaning bumps `schema_version`, with a migration in the checkpoint engine.
