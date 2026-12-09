# Development history

This is a historical summary of implementation milestones, not a current compatibility or test report. Current behavior and limitations are documented in the [architecture](ARCHITECTURE.md), [provider integrations](PROVIDER_INTEGRATIONS.md), and [roadmap](ROADMAP.md).

## 2026-12-09

### Continuity engine

Implemented the task state machine, append-only SQLite history, fenced workspace leases, quota provenance, event-derived checkpoints, handoff, recovery, and deterministic mock scenarios. Added architecture decision records and a simulated orchestration demo.

### Desktop and provider integration

Added the Tauri desktop application, Codex app-server adapter, experimental Claude Code adapter, project memory with FTS5 search, conversation export parsing, guided handoff, and snapshot-based change tracking. Recorded live Codex runs with CLI `0.175.0`; the older `0.149.1` was rejected by the service for the tested model. Corrected Git inspection for projects nested inside larger repositories.

### Execution and security hardening

Added process-group supervision, termination verification, restart orphan cleanup, workspace quarantine, billing-environment filtering, secret redaction, untrusted import framing, memory sharing controls, CSP, IPC validation, and a desktop CI job. Real-process tests cover shutdown, escaped writers, and restart recovery. See the [historical hardening audit](HARDENING_AUDIT.md).

### Provider eligibility

Added a capability matrix, runtime authentication and billing assurance, project security requirements, and checks against weaker handoffs. Codex validates the reported model provider. Claude's supported authentication-status command is parsed, but the execution adapter remains blocked and unverified end to end.
