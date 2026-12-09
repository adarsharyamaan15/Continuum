# ADR 0005: Process supervision and the execution-safety invariant

- Status: accepted
- Date: 2026-12-09
- Supersedes part of ADR 0002 (fenced leases remain, but are no longer the main protection for real agents)

## Context

Fenced leases (ADR 0002) only stop writes made through Continuum's own `GuardedWriter`, which only the in-process mock agents use. Real agents (Codex, Claude Code) are separate OS processes that write files directly and start their own children (shells, build tools, test runners). The audit (docs/HARDENING_AUDIT.md) found two problems:

1. `child.kill()` only killed the direct child. `codex` is a Node wrapper, so the real Codex binary and its shell commands survived.
2. The orchestrator treated the end of a Tokio task as proof that the agent had stopped.

## Decision

**Invariant:** *no incoming agent may start until the outgoing execution environment is confirmed safe.* "Safe" means both:

- every process the execution started is confirmed gone; and
- the workspace has stopped changing.

Anything uncertain is unsafe (fail closed).

Mechanism:

1. **`continuum-supervisor` crate.** Each agent runs as the leader of its own process group (`process_group(0)`). The supervisor records the leader's identity (PID, group, OS start time) and periodically tracks descendants, including ones that leave the group. Termination escalates SIGINT → SIGTERM → SIGKILL with bounded grace periods, signalling the group and every tracked descendant. It then **lists processes to verify** they are gone. Drop is a best-effort SIGKILL, and a dropped supervisor never reports "safe".
2. **Quiescence check** (`continuum-workspace::wait_for_quiescence`). After the processes are gone, two consecutive snapshots must be identical. If files keep changing, some writer escaped the supervisor and the verdict is unsafe.
3. **Adapters report a verdict.** `AgentRun::completion` resolves to `ExecutionSafety`. Adapters finalize (terminate, verify, check quiescence, reconcile files) **before** reporting their final stop event.
4. **Orchestrator enforces it.** It hands off only on `Safe`. On `Unsafe`, the workspace is **quarantined** (`acquire` refuses) and the task is paused with an explanation. A timeout or a crash of the adapter task is also unsafe.
5. **Re-verification before every run.** `ensure_environment_safe` reaps any recorded process group that was never released, for every task in the project. It re-checks quiescence when anything was in doubt, and only then clears a quarantine.
6. **Crash recovery.** Every supervised spawn is recorded as an append-only `process_started` event. On startup, `recover_after_restart` finds unreleased groups and stops them before any agent can start. A recorded leader PID that now belongs to a process with a different start time is treated as reused and never signalled. (POSIX does not reuse a PID while a process group with that ID exists.)
7. **Platform abstraction.** Unix is implemented with `nix` (safe API) and `ps`. Other platforms fail closed: process listing errors, so every execution is unsafe until a Windows implementation (Job Objects) exists.

## Isolation: what this does not provide

Process groups are **not a security boundary**. A descendant can `setsid()` and be orphaned before the supervisor observes it. The real-process test `unobserved_escape_is_caught_by_the_quiescence_check` demonstrates this. In that case only the quiescence check catches it, and only while the process keeps writing. A process that waits silently and writes later is not detected.

Stronger options investigated (not implemented in this phase):

| Option | What it gives | Cost and limits | Status |
|---|---|---|---|
| Provider sandbox: Codex `sandbox: workspace-write` | OS-enforced (Seatbelt on macOS): Codex's commands cannot write outside the workspace (plus temp) | Doesn't stop writes *inside* the workspace after a handoff | **In use** for Codex |
| Provider sandbox: Claude Code sandboxing | Documented by Anthropic for Bash commands | Unverified here; interaction with `-p` unknown | To verify (P1) |
| **Per-execution Git worktrees** | Each agent run gets its own worktree. An escaped writer can only touch the old worktree, never the one the next agent uses. Changes are merged back when the run is confirmed safe | Git-only; needs a merge step and conflict UI; more disk; users must understand it | **Recommended next isolation step** |
| macOS `sandbox-exec` profile around agents | OS-level write restriction for any agent | Deprecated API; can break CLIs | Not pursued |
| Separate macOS user / VM / container | Strong isolation | Heavy; hurts the "no setup" goal | Not pursued |

## Consequences

- Real-process tests: 7 supervisor tests, plus 3 orchestrator tests with real process trees (cooperative writer, escaped writer leading to quarantine and resume after re-verification, crash-orphaned writer reaped on restart). Disabling the verdict check or the restart reaping each makes a test fail (verified by mutation).
- The live Codex test passes with supervision; no Codex processes are left afterwards.
- Every handoff waits for verification: up to about 8 s of signal escalation plus up to 5 s of quiescence checking in the worst case. A well-behaved agent takes well under a second plus about 0.5 s of quiescence.
