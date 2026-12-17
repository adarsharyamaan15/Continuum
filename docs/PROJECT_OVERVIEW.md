# Project overview

Continuum is an early-alpha, local-first desktop workspace for coding-agent continuity. It stores task events, project memory, and checkpoints in SQLite and coordinates installed provider CLIs. The desktop workflow is macOS first.

## Current implementation

- A Tauri 2 and React desktop app provides projects, conversations, agent selection, approvals, memory, conversation import, and guided handoff.
- Nine Rust crates implement the domain model, persistence, workspace management, quota assessment, checkpoints, context, process supervision, provider adapters, and orchestration.
- Codex has recorded live runs. Experimental Claude Code project execution routes approvals through Continuum. Local tests exercised approval and denial, but shutdown verification failed under restricted process enumeration. Switching to weaker permissions requires project opt-in. See [provider evidence](PROVIDER_INTEGRATIONS.md).
- Provider eligibility combines declared capabilities, runtime billing assurance, and project security requirements. Subscription sign-in does not guarantee zero additional charges.
- Process termination and workspace quiescence are checked before ownership transfers. Uncertain execution safety pauses the task and quarantines the workspace.

## Request flow

1. The desktop submits a persisted task with one subtask.
2. The orchestrator checks for unreleased processes and selects an eligible provider.
3. Shared memory and checkpoint context accompany the request.
4. Provider events and observed file changes are recorded.
5. The adapter terminates supervised processes, checks quiescence, and reconciles changes.
6. A validated checkpoint supports completion or recovery with another eligible provider.

The desktop's single-subtask requests limit proactive switching to request boundaries. Reactive failover can transfer unfinished work. Automated scenarios cover orchestration; a live Claude Code → Codex handoff remains unverified.

## Limits and further reading

Process groups are not an OS sandbox. Silent descendants that escape observation can remain undetected. Snapshot coverage excludes files over 5 MiB and ignored directories and is capped at 50,000 files. Claude permissions are not routed through Continuum's approval interface. Import parsers have synthetic-fixture coverage; real-export validation and frontend automated tests remain open.

See the [README](../README.md) for setup and repository structure, [architecture](ARCHITECTURE.md) for implementation details, [provider integrations](PROVIDER_INTEGRATIONS.md) for evidence and compatibility, [security model](SECURITY.md) for boundaries, and [roadmap](ROADMAP.md) for planned work.
