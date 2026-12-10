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
| **Claude Code** | Manual: opens your installed CLI in Terminal for you to use | Available ("Copy and open Claude Code") |
| **Claude Code** | Automatic: headless CLI with streamed events | Disabled until Anthropic approves it in writing; never run live |
| **Cursor** | Planned adapter | Not implemented |

The repository records successful Codex runs with CLI version `0.175.0`. Compatibility across other versions is not yet guaranteed.

### What works today

| Flow | Status |
|---|---|
| Prompt once in Continuum and Codex does the work, with approvals, cancellation and recovery | **Works.** Exercised in live local runs. |
| Codex runs out of usage and Continuum hands the task to Claude Code automatically, on your Claude subscription | **Not available.** Anthropic's published guidance doesn't permit it without Anthropic's approval (see below), so automatic Claude runs are disabled. A handoff only goes to an agent that's allowed to run; otherwise the task pauses with its progress saved. |
| Continue a project yourself in Claude Code, from a handoff Continuum prepares | **Works.** You paste and send the handoff in Claude Code yourself. This is not an automatic handoff: Continuum doesn't see that session, and you bring the work back with "I worked outside Continuum". |
| Copy a handoff into the Claude or ChatGPT desktop app | **Works.** |
| Automatic handoff between two different providers in a live run | **Not verified.** Cross-agent handoffs are covered only by automated tests with simulated agents. |

Anthropic allows products to run the unmodified Claude Code CLI with users signed in to their own accounts, but doesn't permit third-party developers to route requests through a user's Pro or Max plan on their behalf ([legal and compliance](https://code.claude.com/docs/en/legal-and-compliance)). Its [Agent SDK overview](https://code.claude.com/docs/en/agent-sdk/overview) adds that, unless previously approved, third-party developers may not offer claude.ai login or rate limits for their products. Continuum's automatic Claude handoff would build the prompt and submit it to `claude -p` on your subscription, so it stays disabled until Anthropic approves it in writing. The manual route opens Claude Code for you and sends it nothing. Claude Code bills according to how it's signed in; an `ANTHROPIC_API_KEY` in its environment takes precedence over a subscription ([Anthropic: legal and compliance](https://code.claude.com/docs/en/legal-and-compliance)).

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
    Eligibility --> Claude["Claude adapter: automatic runs blocked"]

    Codex --> Supervision["Process supervision"]
    Claude --> Supervision

    Supervision --> Safety{"Execution safe?"}
    Safety -->|Yes| Checkpoint["Validate checkpoint"]
    Safety -->|No| Quarantine["Pause and quarantine"]

    Checkpoint --> Engine
    Engine <--> Storage["SQLite memory and events"]
```

The diagram includes the implemented automatic Claude execution path, which remains blocked. The manual "Copy and open Claude Code" route doesn't go through the orchestrator: it opens Claude Code in Terminal for you.

See the [architecture guide](docs/ARCHITECTURE.md) and [architecture decision records](docs/adr/) for component contracts, persistence, and execution boundaries.

## Getting started

### What's available today

| Route | Status |
|---|---|
| Download a ready-made installer | **Not available.** The [v0.1.0-alpha.1 release](https://github.com/adarsharyamaan15/Continuum/releases/tag/v0.1.0-alpha.1) is source-only, with no app or DMG attached. |
| Build from source on macOS | **Supported.** This is how to install Continuum today. |
| Build from source on Windows or Linux | Not tested. The core engine has CI jobs for both, but the desktop app has only been built and used on macOS. |

**Tested on:** macOS 27.0.1 on Apple Silicon (arm64), with Rust 1.100.1, Node.js 22.11, Codex CLI 0.175.0. Intel Macs haven't been tested.

Apps you build yourself aren't signed with an Apple Developer ID or notarized. macOS opens them on the Mac that built them, because they never carry the download quarantine flag. If you copy a self-built app to another Mac, macOS will refuse to open it from an unidentified developer; build it on that Mac instead.

### 1. Install the prerequisites

You need the Xcode Command Line Tools, Rust, Node.js 22 and Git ([Tauri's macOS prerequisites](https://v2.tauri.app/start/prerequisites/)).

```bash
xcode-select --install
```

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Install Node.js 22 from [nodejs.org](https://nodejs.org/) (or with your usual version manager). Then open a new Terminal window and check that everything is found:

```bash
cargo --version && node --version && git --version
```

If `cargo` isn't found, restart Terminal. If you installed Rust with Homebrew's `rustup` formula instead, add `/opt/homebrew/opt/rustup/bin` to your `PATH`.

### 2. Install at least one coding agent

| To… | You need | Install and sign in |
|---|---|---|
| Run tasks automatically in Continuum | **Codex CLI**, signed in with ChatGPT | [OpenAI's Codex CLI instructions](https://developers.openai.com/codex/cli). Sign in by running `codex` once in Terminal and choosing *Sign in with ChatGPT*. |
| Continue a project yourself in Claude Code | **Claude Code**, with a Claude plan that includes it | [Anthropic's Claude Code setup](https://code.claude.com/docs/en/setup). Sign in by running `claude` once and following its browser prompts. |

Continuum never asks for or stores your provider credentials; sign-in always happens in the provider's own CLI.

### 3. Build and install Continuum

```bash
git clone https://github.com/adarsharyamaan15/Continuum.git
```

```bash
cd Continuum/apps/desktop
```

```bash
npm ci
```

```bash
npm run tauri build -- --bundles app
```

The first build compiles the whole Rust workspace and takes a few minutes. The app is written to:

```text
apps/desktop/src-tauri/target/release/bundle/macos/Continuum.app
```

Copy it into Applications (still inside `apps/desktop`):

```bash
cp -R src-tauri/target/release/bundle/macos/Continuum.app /Applications/
```

Open it from Launchpad, Spotlight or the Applications folder. Continuum keeps its database in `~/Library/Application Support/dev.continuum.desktop/`.

### 4. Your first project

1. Open Continuum. It always opens on the dashboard; your projects are listed in the sidebar, and clicking the Continuum name takes you back to the dashboard. The **Agents** panel shows whether Codex and Claude Code are installed and signed in, with automatic runs and continuing in Claude Code yourself shown separately. Click **Refresh** after signing in to either.
2. Click **New project**, choose a project folder (empty or an existing codebase) and give it a name.
3. Then either:
   - **Start a Codex task:** type what you want built or changed and send it. Codex works in the project folder, and you'll be asked before anything outside it.
   - **Continue in Claude Code yourself:** click **Continue elsewhere**, review the handoff message, and choose which project memory is included through the memory panel's sharing switches. Click **Copy and open Claude Code**. Terminal opens your installed Claude Code in the project folder and waits. Paste the message (Cmd+V) and press Return. Continuum doesn't send anything to Claude Code and can't see that session.
   - **Continue in the Claude or ChatGPT desktop app:** in the same window, click **Copy message** and paste it into a new chat.
4. When you come back from Claude Code or another app, click **I worked outside Continuum**. Continuum compares the project folder with its last snapshot and records the changed files, plus any note you add, so the next agent knows what happened. It records only what it can see in the folder; it doesn't know what you sent or whether the work was finished.

If Claude Code isn't installed or Terminal can't be opened, the handoff window keeps the message available to copy and shows the exact commands to run by hand.

### Updating a source-built installation

From the repository root:

```bash
git pull
```

```bash
cd apps/desktop && npm ci && npm run tauri build -- --bundles app
```

Quit Continuum, then replace the installed copy (from `apps/desktop`):

```bash
rm -rf /Applications/Continuum.app && cp -R src-tauri/target/release/bundle/macos/Continuum.app /Applications/
```

Your projects and memory live in the database, not in the app, so they're kept. Newer versions upgrade the database the first time they open it. Going back to an older version after that isn't supported or tested, so copy that folder first if you might want to.

### Running the development app instead

For working on Continuum itself, run the app straight from source with live reload (from `apps/desktop`):

```bash
npm run tauri dev
```

This is not an installation: it runs only while that command does, and it uses the same database as the installed app. Don't run it at the same time as the installed Continuum.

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
- **Provider permission models differ.** Continuum never runs Claude Code automatically. When you open Claude Code yourself, its own permission prompts apply, and Continuum sees only the file changes you record afterwards.
- **Billing checks have limits.** Subscription sign-in does not rule out additional charges under every provider configuration.
- **Secret redaction is best-effort.** Unknown credential formats may be missed.
- **External side effects require review.** The operation ledger records the commands Codex reports and asks you to review uncertain ones before work is redone, but it can't see inside scripts or subprocesses and doesn't prevent duplicates. Review interrupted work before retrying migrations, deployments, or other external actions.
- **Verification remains incomplete.** Windows execution support, frontend automated tests, and live cross-provider handoff verification are unfinished.

Read the [security model](docs/SECURITY.md) before using Continuum on sensitive projects. Report vulnerabilities through the process in [SECURITY.md](SECURITY.md).

## Roadmap

Development priorities include:

- Reviewing and verifying the Claude Code integration.
- Exercising a live cross-provider handoff.
- Agent-proposed multi-step plans and finer handoff boundaries.
- Improved quota assessment and context preparation.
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