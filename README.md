<div align="center">

# Continuum

### One conversation. Multiple coding agents. Continuous progress.

A local-first coding workspace for project memory, quota-aware orchestration, and cross-agent handoffs.

[Architecture](docs/ARCHITECTURE.md) · [Provider integrations](docs/PROVIDER_INTEGRATIONS.md) · [Security](docs/SECURITY.md) · [Roadmap](docs/ROADMAP.md)

</div>

---

Continuum keeps your project context together as work moves between AI coding agents.

Instead of rebuilding context every time you switch tools, Continuum records task events, maintains searchable project memory, and creates checkpoints that can be verified against the workspace. Its orchestration engine uses available provider signals to decide when to continue, pause, recover, or hand work to another eligible agent.

Built with **Tauri 2, React, TypeScript, Rust, and SQLite**.

> **Early alpha · macOS first**
>
> The Codex integration has been exercised against the live CLI. Claude Code support is experimental, blocked pending integration-policy review, and has not completed end-to-end adapter verification. Cross-agent orchestration is covered by automated scenarios; a live Claude Code → Codex handoff remains unverified.

## Why Continuum

Multiple coding subscriptions should not mean multiple disconnected project histories.

Continuum brings together:

- **A continuous project conversation** across supported coding agents.
- **Quota-aware routing** based on confirmed usage signals where available.
- **Persistent project memory** for decisions, notes, completed tasks, and imported conversations.
- **Verified checkpoints** built from recorded events and workspace state.
- **Execution recovery** that checks the outgoing environment before another agent starts.

Continuum runs locally. Agent requests and selected context are sent to the provider running the task.

## Capabilities

| Capability | Current implementation |
|---|---|
| Project workspace | Connect an existing folder and work through a project conversation |
| Agent selection | Choose a preferred agent or allow automatic selection |
| Usage telemetry | Codex usage windows with provenance; unavailable telemetry stays unknown |
| Checkpoints | Record progress and validate recorded file hashes against disk |
| Project memory | Local SQLite storage with FTS5 search |
| Conversation import | Parse ChatGPT and Claude exports; parser coverage uses synthetic fixtures |
| Guided handoff | Copy project context into an external tool and record subsequent changes |
| Recovery | Persist task history and handle interrupted execution |
| Execution supervision | Stop and verify supervised processes before transferring workspace ownership |

### Provider status

| Provider | Integration | Status |
|---|---|---|
| OpenAI Codex | `codex app-server` over JSON-RPC | Verified in local live runs |
| Claude Code | Headless CLI with streamed events | Experimental; execution blocked; verification pending |
| Cursor | Planned adapter | Not implemented |

Users authenticate through the provider’s own tooling. Continuum does not extract provider credentials.

Provider compatibility and subscription-integration questions remain documented in [Provider integrations](docs/PROVIDER_INTEGRATIONS.md).

## How continuity works

1. A request becomes a persisted task.
2. Continuum selects an eligible agent using availability, project preferences, and quota signals.
3. The agent receives the task and relevant shared project memory.
4. Execution events and workspace changes are recorded.
5. When execution ends or a handoff is needed, Continuum terminates and checks the supervised execution environment.
6. A checkpoint is validated before work resumes with another agent.

If execution safety cannot be confirmed, Continuum pauses the task and quarantines the workspace.

**Current boundary:** the desktop app submits each request as one subtask. Proactive handoffs take effect between requests; reactive recovery can transfer an unfinished request. Multi-step planning for finer handoff boundaries is planned.

## Run locally

### Prerequisites

- macOS for the currently exercised desktop workflow.
- A stable Rust toolchain with Cargo, rustfmt, and Clippy.
- Node.js 22 and npm.
- Git.
- Xcode Command Line Tools for native builds.
- The Codex CLI, authenticated through its own sign-in flow.
- Python 3 for tests that exercise real process supervision.

The repository records successful Codex integration runs with CLI version `0.175.0`. Compatibility across other versions is not yet guaranteed.

Claude Code is optional; its adapter is experimental and currently blocks execution. See the provider guide for policy and verification status.

### Start the desktop app

From the repository root:

```bash
cd apps/desktop
npm ci
npm run tauri dev
```

### Build the macOS app

From `apps/desktop`:

```bash
npm run tauri build -- --bundles app
```

The application bundle is written to:

```text
apps/desktop/src-tauri/target/release/bundle/macos/Continuum.app
```

## Development checks

Continuum has two Cargo workspaces. Check both.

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

Live provider tests are opt-in and are excluded from the default test run.

### Orchestration demo

From the repository root:

```bash
cargo run -p continuum-orchestrator --bin continuum-demo -- proactive
```

Additional scenarios: `reactive` and `unknown-telemetry`.

The demo uses simulated agents and writes its temporary workspace and database beneath `target/continuum-demo/`.

## Repository structure

| Path | Responsibility |
|---|---|
| `apps/desktop` | React interface and Tauri desktop backend |
| `crates/core` | Domain types, events, task states, and redaction |
| `crates/agent-adapters` | Provider discovery, adapters, and test agents |
| `crates/orchestrator` | Task lifecycle, selection, handoffs, and recovery |
| `crates/quota-engine` | Usage assessment and quota signals |
| `crates/checkpoint-engine` | Checkpoint creation and validation |
| `crates/context-engine` | Conversation import and handoff context |
| `crates/storage` | SQLite persistence and searchable memory |
| `crates/workspace-manager` | Workspace leases, snapshots, and Git inspection |
| `crates/process-supervisor` | Process supervision and termination verification |
| `protocols` | Checkpoint protocol example |
| `docs` | Architecture, security, roadmap, and decision records |

## Security and limitations

Continuum executes coding agents against local source code. Review the [security model](docs/SECURITY.md) before using it on sensitive projects.

- Process supervision is not a complete operating-system sandbox.
- A silent descendant that escapes supervision before being observed may remain undetected.
- Snapshots skip files over 5 MiB and ignored directories, and cap coverage at 50,000 files.
- Claude Code permissions do not yet have full coverage through Continuum’s approval interface.
- Subscription sign-in does not establish that every provider configuration is free from additional billing.
- Secret redaction is best-effort; unknown credential formats may be missed.
- Imported conversations are treated as untrusted reference material, with explicit sharing controls.
- Desktop requests are currently marked idempotent; external side effects do not have a dedicated operation ledger. Review interrupted work before retrying it.
- Windows execution support, frontend automated tests, and live cross-provider handoff verification remain incomplete.

Report vulnerabilities using the process in [SECURITY.md](SECURITY.md).

## Documentation

- [Architecture](docs/ARCHITECTURE.md)
- [Provider integrations](docs/PROVIDER_INTEGRATIONS.md)
- [Checkpoint protocol](docs/CHECKPOINT_PROTOCOL.md)
- [Security model](docs/SECURITY.md)
- [Roadmap](docs/ROADMAP.md)
- [Architecture decision records](docs/adr/)

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for development conventions and validation requirements.

## License

[MIT](LICENSE)
