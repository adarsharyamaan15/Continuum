# ADR 0001: Modular monolith as a Cargo workspace

- Status: accepted
- Date: 2026-12-09

## Context

Continuum runs on one user's machine, coordinates a few local agent processes and stores modest amounts of state. Explicit boundaries should make changes easier to review and maintain.

## Decision

One desktop process, built from a Cargo workspace of focused crates with a strict dependency direction:

`core` (types, no I/O) ← `storage`, `workspace-manager`, `quota-engine` ← `checkpoint-engine`, `agent-adapters` ← `orchestrator` ← `apps/desktop`.

Crates are created when they hold distinct logic. Context processing lives in `context-engine`; recovery and permission policy remain in `orchestrator`. Process supervision lives in `process-supervisor` (see [ADR 0005](0005-process-supervision-and-execution-safety.md)).

Package names are prefixed `continuum-` to avoid clashes on crates.io.

## Consequences

- Compile-time boundaries: `quota-engine` cannot touch SQLite, and `core` cannot do I/O.
- One binary to ship, no IPC or network between components.
- The `core` crate exists so that adapters, storage and the engine share one vocabulary without depending on each other.
