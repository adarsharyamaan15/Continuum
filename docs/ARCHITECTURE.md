# Architecture

Continuum is a **modular monolith**: one desktop process, made of Rust crates with explicit boundaries. There are no services, queues or servers (see [ADR 0001](adr/0001-modular-monolith-crate-layout.md)).

## Crates and responsibilities

| Module | Where it lives today | What it does |
|---|---|---|
| Agent Registry | `agent-adapters::registry` | Registered agents in preference order; availability. |
| Agent Adapters | `agent-adapters` | `AgentAdapter` trait; discovery of installed CLIs; mock agents. |
| Orchestration Engine | `orchestrator::engine` | Owns the task lifecycle and agent selection. |
| Quota Intelligence Engine | `quota-engine` | Multiple windows per agent; confirmed / estimated / unavailable; threshold, warnings, exhaustion, reset. |
| Checkpoint Engine | `checkpoint-engine` | Versioned schema; built from events; validated against disk; context package. |
| Context Engine | `context-engine` + `storage::projects` + `orchestrator::memory_for` | Project memory (SQLite FTS5), chat-export import, guided-handoff text. The most relevant memory is added to every context package. |
| Workspace Manager | `workspace-manager` | Fenced leases, path safety, hashing, Git state. |
| Recovery Engine | `orchestrator::engine` (`recover`, `recover_after_restart`) | Interruptions, crashes, restarts, and execution-safety verification. |
| Permission Engine | `orchestrator::permissions` | Task-scoped decisions that survive handoff. |
| Event Store | `storage` | Append-only events and transitions (enforced by SQLite triggers). |

Recovery and permission policy remain part of the orchestrator; context processing and process supervision have dedicated crates.

## The adapter contract

```rust
#[async_trait]
pub trait AgentAdapter: Send + Sync {
    fn descriptor(&self) -> &AgentDescriptor;          // id, kind, simulated?, capabilities
    async fn availability(&self) -> Availability;      // installed? signed in?
    async fn quota_snapshot(&self) -> Vec<QuotaSignal>;// never guessed
    async fn assurance(&self, workspace: &Path) -> Assurance;
    async fn start(&self, req: ExecutionRequest) -> Result<AgentRun, AdapterError>;
}
```

An `AgentRun` is a pair of channels plus a completion handle:

- `events`: normalized `AgentEvent`s out (subtask started/completed, file written, command executed, test result, decision, error, quota signal, approval request, stopped).
- `control`: `ControlSignal`s in (graceful stop, cancel, approval decision, ack).
- `completion`: returns an `ExecutionSafety` verdict after process termination, quiescence checks, and file reconciliation. A timeout or uncertain verdict blocks workspace transfer.

### Provider capability matrix and eligibility

Each adapter declares a `ProviderCapabilities` entry (`core::capability`):
- integration status (permitted, unconfirmed, prohibited) and the evidence behind it;
- how sign-in can be checked;
- quota telemetry, streaming, interruption and graceful stop;
- write confinement (OS sandbox, permission system, in-process fenced, none);
- how escalations are handled (routed to the user, denied, auto-approved);
- whether in-workspace changes are auto-approved;
- execution modes;
- whether the entry was verified live, taken from docs, or simulated.

`assurance(workspace)` reports sign-in and billing through supported provider interfaces only. The default implementation reports *unverified*, which makes the agent ineligible.

During selection, the orchestrator evaluates each available agent against the project's `SecurityRequirements` (project settings key `security`, safe defaults):
- billing must be a verified subscription sign-in;
- the integration must be permitted;
- writes must be confined (at least by a permission system);
- escalations must be controlled.

A handoff is also refused if the replacement would weaken the outgoing agent's guarantees (write confinement, escalation control, approval of workspace edits, billing assurance), unless the project sets `allow_weaker_handoff`. The reasons for each candidate appear in the `agent_selection` event and in the UI.

Selection may use a cached check (Codex probes are cached for 30 s). Immediately before an agent starts, the orchestrator calls `assurance_fresh` (never cached) and re-evaluates eligibility. If the agent no longer qualifies, it is skipped with an `eligibility_changed` event.

### Approval reuse

Adapters attach an `ApprovalContext` to each approval request: provider, working directory, sandbox mode, and a digest of the agent's environment (names plus hashed values, never raw values). The orchestrator adds a digest of the project's security requirements. It drops the context entirely if the request claims a provider other than the agent asking. The context key is stored with the decision (`approvals.context_key`, migration v4). Reuse rules are documented in [SECURITY.md](SECURITY.md) (commitment 7).

| | Codex | Claude Code |
|---|---|---|
| Integration | Permitted (OpenAI app-server documentation) | **Unconfirmed: blocked** |
| Sign-in check | `account/read` + `account/rateLimits/read` (credits) | `claude auth status` (`authMethod`, `apiProvider`) |
| Write confinement | OS sandbox (`workspace-write`) | Claude Code permission system |
| Escalations | Routed to the user | Denied in `-p` mode |
| Workspace edits | Auto-approved inside sandbox | Auto-approved (`acceptEdits`) |
| Interruption | Protocol (`turn/interrupt`) | Signal |
| Evidence | Live | Documented |

## Task lifecycle

States: `Queued, Preparing, Running, HandoffPreparing, Checkpointing, Interrupted, Recovering, Resuming, Verifying, Completed, Failed, Paused, AwaitingApproval, Cancelled`. The transition table is in `core::task::TaskState::allowed_next`. Every transition is validated, then written in a compare-and-set SQLite transaction together with its reason.

### Proactive handoff (implemented)

```
Running ──quota signal ≥ threshold (confirmed) and a healthier agent exists──▶ HandoffPreparing
   preliminary checkpoint saved (marked not-valid-for-resume)
   graceful stop requested; deadline = stop_timeout
HandoffPreparing ──agent stops at safe boundary──▶ Checkpointing
   lease revoked (fencing epoch bumped) → checkpoint rebuilt from events → validated against disk
Checkpointing ──valid──▶ Resuming ──next agent selected, new lease──▶ Running ──▶ Verifying ──▶ Completed
Checkpointing ──invalid──▶ Paused   (never hand off on a checkpoint that does not match disk)
HandoffPreparing ──stop deadline passes──▶ Interrupted (agent terminated) ──▶ recovery path
```

### Reactive failover and crash recovery (implemented)

```
Running ──limit reached / crash / stream closed──▶ Interrupted ──▶ Recovering ──▶ Checkpointing ──▶ Resuming
startup: any in-flight state ──recover_after_restart──▶ Interrupted ──run_task──▶ same path
```

The interrupted subtask (started, not completed) is recorded. Only subtasks explicitly marked idempotent are redone without asking; anything else (including every desktop request, and any subtask the spec doesn't describe) requires user approval first.

### Operation ledger and recovery gate (ADR 0007, implemented for Codex)

Adapters report significant operations (commands, file changes, tool calls) as `AgentEvent::Operation` lifecycle events. The orchestrator stores them in an append-only ledger (`operations`, `operation_events`), correlated by task, run, agent, provider session and provider item id, so duplicate and out-of-order reports land on one record. State is derived by folding events, keeping five dimensions apart: lifecycle, authorization, side-effect scope (from the sandbox the provider *reported*; patterns only raise it), outcome certainty, and replay hints (display only).

- Codex approval requests are recorded **before** the decision, so before the operation can run. Sandboxed commands are only seen at `item/started`, after they began.
- When a run ends, and at startup, still-open operations are closed as `interrupted` with an unknown outcome.
- **Gate (enforced):** before any agent starts, and before a task is reported complete, every operation whose outcome is unknown (unless provably read-only), or partial with scope beyond the project, needs a user decision bound to that operation id. "Keep paused" pauses the task.
- **Advisory:** checkpoints and the next agent's prompt list uncertain and completed operations. Nothing prevents an agent from running an equivalent command again; the ledger does not provide exactly-once execution.

### Safety rules enforced by the engine

| Risk | Mechanism |
|---|---|
| Infinite switching | Proactive handoff only to an agent with a *healthier* assessment; `max_handoffs_per_task` (default 4) → `Paused`. |
| Switching to an unavailable agent | Selection checks availability and quota assessment on every switch; the reason for each candidate is logged. |
| Duplicate execution | Per-task runner claim (`UPDATE … WHERE runner IS NULL`); completed subtasks are never sent again; `subtask_completions` primary key. |
| Simultaneous writes | Single-holder fenced lease; writes serialized under one lock; revocation bumps the epoch. |
| Repeated external side effects | Operation ledger: uncertain outcomes block resumption until the user reviews them (per operation); interrupted subtasks not marked idempotent need approval before retry. No exactly-once guarantee. |
| No eligible agent | Checkpoint, then `Paused` with a reason per candidate. Resumable later. |
| Fabricated telemetry | Only `Confirmed` readings or warnings trigger proactive handoff; `Unknown` is a distinct assessment. |

## Persistence

SQLite (WAL mode). Tables: `projects`, `tasks`, `task_transitions`*, `events`*, `subtask_completions`, `checkpoints`*, `quota_signals`, `approvals`. Tables marked * reject `UPDATE`/`DELETE` via triggers. Quota knowledge is rebuilt from `quota_signals` at startup, so a restart does not forget that an agent is exhausted.

## Concurrency model

Tokio. One supervising future per running task, driven by `tokio::select!` over agent events, cancellation and deadlines. The SQLite connection sits behind a mutex and is never held across an `.await`. Live notifications go through a broadcast channel (`Orchestrator::subscribe`), consumed by the desktop UI.

## Current boundaries

- The task plan (subtasks) is supplied with the task. The desktop currently supplies one subtask per request; agent-proposed plans are planned.
- Ownership enforcement for out-of-process agents relies on process supervision plus checkpoint reconciliation. The guarded writer only applies to in-process mocks (see [ADR 0002](adr/0002-fenced-workspace-leases.md)).
- The lease epoch is in memory per app instance. The runner claim in SQLite stops two instances from executing the same task.

## Provider adapters

| Adapter | Transport | Unit of work | Safe boundary | Usage telemetry | Status |
|---|---|---|---|---|---|
| `CodexAdapter` | `codex app-server`, JSON-RPC over stdio | one turn per subtask, single thread | `turn/completed` | confirmed % (5-hour, weekly) | verified |
| `ClaudeCodeAdapter` | `claude -p … --output-format stream-json` | one invocation per subtask, `--resume` | end of invocation | warnings and limits only | execution blocked; experimental and unverified |

The execution paths in both adapters snapshot the project folder before work and diff it after each unit of work, emitting `FileWritten` / `FileDeleted` with real hashes. This catches changes made through shell commands, which provider events do not report.

## Desktop app (`apps/desktop`)

Tauri 2 + React. `src-tauri/src/state.rs` owns one `Store` (in the app data directory), one `Orchestrator` with the real adapters, and a forwarder that streams engine events to the window. `commands.rs` covers projects, requests, approvals, import, memory, guided handoff and syncing outside changes. Approvals go through `UiResolver`, which waits for the user's click; if the window closes, the answer defaults to deny. The window has only `core:default` and `dialog:allow-open` capabilities.

A user request becomes a `TaskSpec` with one subtask. Proactive handoff therefore takes effect at the next request, while reactive failover can move an unfinished request to another agent mid-way. Agent-proposed multi-step plans would allow mid-request proactive handoff; see the roadmap.

## Execution safety (ADR 0005)

```
agent run ends (stop, limit, crash, cancel, timeout)
  └─ adapter: supervisor.terminate()     SIGINT → SIGTERM → SIGKILL on group + tracked descendants
       └─ list processes: none left?     no → Unsafe
  └─ adapter: wait_for_quiescence()      files still changing? → Unsafe
  └─ adapter: reconcile file changes, emit final Stopped, return ExecutionSafety
orchestrator: Safe   → revoke lease → checkpoint → next agent
              Unsafe → quarantine workspace → pause task ("Stopped for safety …")
before every run:  ensure_environment_safe()  reap unreleased process groups from the event log, re-check quiet, clear quarantine
app start:         recover_after_restart()     same, eagerly, for interrupted tasks
```

Implementation: `crates/process-supervisor` (`continuum-supervisor`). Events: `process_started` (agent), `execution_released` / `execution_unsafe` (system). Redaction: `continuum-core::redact`, applied in storage and before events are broadcast.

Process supervision is not an OS sandbox. Silent descendants that escape observation may remain undetected. Snapshots skip files over 5 MiB and excluded directories and stop at 50,000 files. See the [security model](SECURITY.md) for these limits and provider permission differences.
