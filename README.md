<div align="center">

<img src="./assets/banner.jpg" width="100%" alt="Continuum — one conversation, continuous progress"/>

<br/>

# Continuum

### One conversation. Multiple coding agents. Continuous progress.

A local-first coding workspace that keeps project context together<br/>
through agent switches, usage limits, and interrupted execution.

<br/>

<a href="https://github.com/adarsharyamaan15/Continuum/actions/workflows/ci.yml">
<img src="https://github.com/adarsharyamaan15/Continuum/actions/workflows/ci.yml/badge.svg" alt="CI"/>
</a>
<img src="https://img.shields.io/badge/STATUS-EARLY_ALPHA-65B8AD?style=flat-square" alt="Early alpha"/>
<img src="https://img.shields.io/badge/PLATFORM-macOS-267D8D?style=flat-square" alt="macOS first"/>
<a href="./LICENSE">
<img src="https://img.shields.io/badge/LICENSE-MIT-EFB786?style=flat-square" alt="MIT license"/>
</a>

<br/><br/>

<img src="https://img.shields.io/badge/Rust-192E2A?style=for-the-badge&logo=rust&logoColor=EFB786" alt="Rust"/>
<img src="https://img.shields.io/badge/Tauri_2-192E2A?style=for-the-badge&logo=tauri&logoColor=65B8AD" alt="Tauri 2"/>
<img src="https://img.shields.io/badge/React-192E2A?style=for-the-badge&logo=react&logoColor=65B8AD" alt="React"/>
<img src="https://img.shields.io/badge/TypeScript-192E2A?style=for-the-badge&logo=typescript&logoColor=65B8AD" alt="TypeScript"/>
<img src="https://img.shields.io/badge/SQLite-192E2A?style=for-the-badge&logo=sqlite&logoColor=EFB786" alt="SQLite"/>

<br/><br/>

[Getting started](#getting-started) · [How it works](#how-it-works) · [Architecture](#architecture) · [Provider status](#provider-status) · [Roadmap](docs/ROADMAP.md)

</div>

---

## Keep the context. Continue the work.

A coding task rarely ends when an agent reaches its usage limit.

The files remain, but the conversation, decisions, unfinished steps, and execution state are spread across different tools. Switching agents means reconstructing that context before development can continue.

**Continuum makes continuity part of the workspace.**

It records execution events, maintains searchable project memory, and builds checkpoints from observed progress. Its orchestration engine evaluates provider availability, quota signals, and project requirements to determine whether work should continue, pause, recover, or transfer to another eligible agent.

> **Early alpha · macOS first**
>
> Codex integration has been exercised in recorded local live runs. Claude Code is experimental and currently blocked pending integration review and end-to-end verification. Cross-agent orchestration is covered by automated scenarios; a live cross-provider handoff remains unverified.

## What Continuum brings together

| Capability | Implementation |
|---|---|
| **Project conversation** | Requests, progress, and recorded execution within one project workspace |
| **Quota-aware orchestration** | Agent selection informed by availability, preferences, eligibility, and provider usage signals |
| **Persistent project memory** | Decisions, notes, completed tasks, and imported conversations stored locally with SQLite FTS5 search |
| **Verified checkpoints** | Progress reconstructed from recorded events and checked against workspace state |
| **Execution recovery** | Persisted task transitions, restart recovery, and verification before workspace transfer |
| **Provider eligibility** | Capability, authentication, billing-assurance, and project-security checks |
| **Conversation import** | ChatGPT and Claude export parsers tested with synthetic fixtures |
| **Guided handoff** | Shared project context for external tools, followed by recording observed folder changes |

### Local state, explicit sharing

Continuum stores project memory and execution history locally in SQLite.

Agent requests and selected shared context are sent to the provider executing the task. Imported conversations are treated as untrusted reference material, with explicit controls for sharing memory with agents.

Authentication stays within each provider’s own tooling. Continuum does not extract provider credentials.

## How it works

### From request to verified progress

1. **Record the task.** Persist the request and its state transitions.
2. **Select an eligible agent.** Evaluate project preferences, provider capabilities, availability, and quota signals.
3. **Prepare context.** Assemble relevant shared memory and checkpoint information.
4. **Observe execution.** Record normalized agent events and reconcile workspace changes.
5. **Verify shutdown.** Terminate supervised execution and check workspace quiescence before transferring ownership.
6. **Validate the checkpoint.** Check recorded progress against files on disk before resuming work.

If execution safety cannot be confirmed, Continuum pauses the task and quarantines the workspace.

### Handoff boundaries

The desktop currently submits each request as one subtask. Proactive handoffs therefore take effect between requests. Reactive recovery can transfer unfinished work when another eligible agent is available.

Agent-proposed multi-step plans and finer handoff boundaries are planned.

### Honest usage telemetry

Usage readings carry provenance: **confirmed**, **estimated**, or **unavailable**. Missing telemetry stays unknown rather than becoming an invented percentage.

When no agent is eligible, the task pauses with its recorded state preserved.

## Provider status

| Provider | Integration | Status |
|---|---|---|
| **OpenAI Codex** | `codex app-server` over JSON-RPC | Exercised in recorded local live runs |
| **Claude Code** | Headless CLI with streamed events | Experimental; execution blocked; verification pending |
| **Cursor** | Planned adapter | Not implemented |

The repository records successful Codex runs with CLI version `0.175.0`. Compatibility across other versions is not yet guaranteed.

Subscription authentication alone does not guarantee the absence of additional billing. Provider configuration, credit settings, and compatibility limitations are covered in the [provider integration guide](docs/PROVIDER_INTEGRATIONS.md).

## Architecture

Continuum is a modular Rust monolith behind a Tauri desktop interface.

Provider adapters translate execution into a common event protocol. The orchestrator manages task state, provider selection, handoffs, and recovery. Dedicated crates handle storage, quota assessment, context preparation, checkpoints, workspace ownership, and process supervision.

```mermaid
flowchart TD
    Desktop["Tauri desktop workspace"] --> Engine["Orchestrator"]
    Quota["Quota assessment"] --> Engine
    Context["Shared project context"] --> Engine

    Engine --> Eligibility["Provider eligibility"]
    Eligibility --> Codex["Codex adapter"]
    Eligibility --> Claude["Claude adapter: blocked"]

    Codex --> Supervision["Process supervision"]
    Claude --> Supervision

    Supervision --> Safety{"Execution safe?"}
    Safety -->|Yes| Checkpoint["Validate checkpoint"]
    Safety -->|No| Quarantine["Pause and quarantine"]

    Checkpoint --> Engine
    Engine <--> Storage["SQLite memory and events"]
```

The diagram includes the implemented Claude execution path, which remains blocked.

See the [architecture guide](docs/ARCHITECTURE.md) and [architecture decision records](docs/adr/) for component contracts, persistence, and execution boundaries.

## Getting started

### Prerequisites

- macOS for the currently exercised desktop workflow.
- A stable Rust toolchain with Cargo, rustfmt, and Clippy.
- Node.js 22 and npm.
- Git.
- Xcode Command Line Tools for native builds.
- Codex CLI authenticated through its supported sign-in flow.
- Python 3 for tests that exercise real process supervision.

Claude Code is optional; its execution adapter is currently blocked.

### Start the desktop application

```bash
git clone https://github.com/adarsharyamaan15/Continuum.git
cd Continuum/apps/desktop
npm ci
npm run tauri dev
```

### Build the macOS application

From `apps/desktop`:

```bash
npm run tauri build -- --bundles app
```

Build output:

```text
apps/desktop/src-tauri/target/release/bundle/macos/Continuum.app
```

This command creates a local application bundle. It does not establish release signing or notarization.

## Development checks

Continuum has two Cargo workspaces. Validate both when changing shared Rust code or the desktop backend.

### Core workspace

From the repository root:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

### Desktop workspace

From the repository root:

```bash
cd apps/desktop
npm ci
npm run build
cd src-tauri
cargo fmt -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Live provider tests are opt-in, may consume provider usage, and are excluded from default test runs.

### Try the orchestration engine

The terminal demo exercises the engine with simulated agents:

```bash
cargo run -p continuum-orchestrator --bin continuum-demo -- proactive
```

Additional scenarios:

```bash
cargo run -p continuum-orchestrator --bin continuum-demo -- reactive
cargo run -p continuum-orchestrator --bin continuum-demo -- unknown-telemetry
```

Demo workspaces and databases are written beneath `target/continuum-demo/`. Simulated events and telemetry are labelled.

## Repository structure

| Path | Responsibility |
|---|---|
| `apps/desktop` | React interface and Tauri desktop backend |
| `crates/core` | Domain types, task states, events, and redaction |
| `crates/agent-adapters` | Provider discovery, execution adapters, and test agents |
| `crates/orchestrator` | Task lifecycle, selection, handoffs, and recovery |
| `crates/quota-engine` | Usage assessment and quota signals |
| `crates/checkpoint-engine` | Checkpoint creation and validation |
| `crates/context-engine` | Conversation import and handoff context |
| `crates/storage` | SQLite persistence and searchable project memory |
| `crates/workspace-manager` | Workspace leases, snapshots, and Git inspection |
| `crates/process-supervisor` | Process supervision and termination verification |
| `protocols` | Checkpoint protocol example |
| `docs` | Architecture, security, roadmap, and decision records |
| `assets` | Repository branding |

## Security and limitations

Continuum executes coding agents against local source code. Its protections have defined boundaries:

- **Process supervision is not an OS sandbox.** A silent descendant that escapes supervision before being observed may remain undetected.
- **Snapshot coverage is bounded.** Files over 5 MiB and excluded directories are skipped, with a cap of 50,000 files.
- **Provider permission models differ.** Claude Code does not yet have full approval coverage through Continuum’s interface, and its execution remains blocked.
- **Billing checks have limits.** Subscription sign-in does not rule out additional charges under every provider configuration.
- **Secret redaction is best-effort.** Unknown credential formats may be missed.
- **External side effects require review.** Desktop requests are currently marked idempotent, and there is no dedicated operation ledger. Review interrupted work before retrying migrations, deployments, or other external actions.
- **Verification remains incomplete.** Windows execution support, frontend automated tests, and live cross-provider handoff verification are unfinished.

Read the [security model](docs/SECURITY.md) before using Continuum on sensitive projects. Report vulnerabilities through the process in [SECURITY.md](SECURITY.md).

## Roadmap

Development priorities include:

- Reviewing and verifying the Claude Code integration.
- Exercising a live cross-provider handoff.
- Agent-proposed multi-step plans and finer handoff boundaries.
- Improved quota assessment and context preparation.
- An operation ledger for external side effects.
- Per-execution worktree isolation.
- Frontend automated tests and Windows process supervision.

See the [roadmap](docs/ROADMAP.md) for implementation status and planned work.

## Documentation

| Guide | Contents |
|---|---|
| [Architecture](docs/ARCHITECTURE.md) | Components, contracts, persistence, and execution flow |
| [Provider integrations](docs/PROVIDER_INTEGRATIONS.md) | Recorded observations, compatibility, and unresolved questions |
| [Checkpoint protocol](docs/CHECKPOINT_PROTOCOL.md) | Checkpoint structure and validation |
| [Security model](docs/SECURITY.md) | Protections, trust boundaries, and limitations |
| [Roadmap](docs/ROADMAP.md) | Current priorities and planned capabilities |
| [Architecture decision records](docs/adr/) | Design decisions and their rationale |

## Contributing

Contributions to the engine, provider adapters, desktop interface, tests, and documentation are welcome.

Read [CONTRIBUTING.md](CONTRIBUTING.md) for development conventions and validation requirements.

## License

Released under the [MIT License](LICENSE).

---

<div align="center">

<sub>ONE CONVERSATION. CONTINUOUS PROGRESS.</sub>

</div>