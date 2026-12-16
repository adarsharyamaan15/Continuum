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
> Codex and Claude Code both run inside Continuum on your own ChatGPT and Claude plans, and both have been exercised in recorded local live runs. Cross-agent orchestration is covered by automated scenarios; a live cross-provider handoff remains unverified.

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
| **Universal memory** | Preferences, decisions and facts shared by every agent across projects, added by you, by agents or imported from your files and chat exports |
| **Token minimizer** | A local model, learned from your own runs, that chooses which context each prompt gets and trims the rest |
| **Models per screen** | Model and effort for each agent screen, with best-result, balanced and lowest-usage team plans |
| **Agent skills** | 164 built-in skills in the open `SKILL.md` format, each installed only for the agent it suits |
| **Telegram remote** | Status, new work, messages, stops and notifications through your own Telegram bot, paired to one account |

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
| **OpenAI Codex** | Local `codex app-server` | Existing automatic project execution |
| **Claude Code** | Local `claude -p`, two-way stream JSON, hidden | Runs in code projects and on the dashboard; exercised in live runs |
| **Additional ACP adapters** | Local ACP v1 over stdio | Configurable for Claude Code / Codex subscription-backed adapters; experimental |
| **Other coding apps** | Require a compatible local CLI or ACP adapter | No universal GUI embedding or automatic compatibility |

### Use Claude inside Continuum

Install the official Claude Code CLI and sign in through its own login once. In a code project, select **Claude Code**, type your request and send it. Continuum submits the prompt, displays responses and tool approval cards, and records changes. You do not need to keep a separate Claude terminal open or copy handoff prompts. API-key and cloud-provider authentication are rejected by the subscription-only path.

For automatic switching between Codex and Claude, enable **Allow automatic handoffs between different permission models** in that project's composer. Codex supplies an OS write sandbox; Claude uses its native tool permissions. Without that opt-in, a handoff that weakens confinement pauses. Subscription checks and tool approvals continue to apply either way. Live cross-provider failover remains unverified.

[Anthropic's current subscription guidance](https://support.claude.com/en/articles/15036540-use-the-claude-agent-sdk-with-your-claude-plan) says `claude -p` and third-party app usage draw from subscription limits when signed in with a Claude plan. Continuum hosts the user's unmodified local CLI; it does not collect credentials or proxy requests through a server. The old blanket policy block has been removed. Provider extra-usage settings can still affect charges; Continuum cannot verify those settings.

### Connect another compatible agent

Open **Connected agents**, choose the installed ACP executable, enter its arguments as a JSON array, and choose its subscription provider. Restart after current tasks finish. The adapter then appears in the project agent selector. Install only an adapter you trust to use your existing provider login and native permissions. ACP itself cannot verify billing; checking the official CLI's sign-in does not prove a custom adapter uses that account. API-only adapters and arbitrary desktop apps are not supported by this subscription configuration.

The client supports ACP v1 initialization, sessions, prompts, text/tool updates, single-use permissions and cancellation. It does not expose client filesystem or terminal RPCs, so adapters requiring those capabilities are not yet compatible. Custom adapters use their own tools and are not OS-sandboxed by Continuum.

### Verification and remaining limits

- Claude Code 2.1.341 on a Claude Pro plan, live (2026-12-12): a code-project task completed after an approved `Write` (including final shutdown verification), and dashboard tasks stayed inside the shared files while Continuum refused every attempt to reach a private file, a symlink, a hard link or a write outside its working folder. Cancelling stopped it in about 7 seconds. Details: [ADR 0008](docs/adr/0008-general-desktop-access.md).
- Claude runs in the background with no Terminal window. Continuum removes `ANTHROPIC_API_KEY` and related variables before starting it, so it uses your plan sign-in, never per-use API billing.
- Usage: the top bar shows remaining 5-hour and weekly usage for both plans. Claude's comes from Claude Code's own `/usage`, which makes no model call and costs nothing.
- ACP transport has automated coverage; no third-party ACP adapter has been live-certified here.
- Optional manual handoff remains available under **Continue elsewhere**.

See the [provider integration guide](docs/PROVIDER_INTEGRATIONS.md) for permission and billing details.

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
    Eligibility --> Claude["Claude adapter: local CLI"]

    Codex --> Supervision["Process supervision"]
    Claude --> Supervision

    Supervision --> Safety{"Execution safe?"}
    Safety -->|Yes| Checkpoint["Validate checkpoint"]
    Safety -->|No| Quarantine["Pause and quarantine"]

    Checkpoint --> Engine
    Engine <--> Storage["SQLite memory and events"]
```

Both built-in adapters run through the orchestrator. The optional manual "Copy and open Claude Code" route opens a separate Terminal session.

See the [architecture guide](docs/ARCHITECTURE.md) and [architecture decision records](docs/adr/) for component contracts, persistence, and execution boundaries.

## Getting started

### What's available today

| Route | Status |
|---|---|
| Download a ready-made installer | **Not available.** The [v0.1.0-alpha.1 release](https://github.com/adarsharyamaan15/Continuum/releases/tag/v0.1.0-alpha.1) is source-only, with no app or DMG attached. |
| One-click installer in this repository (`Install Continuum.command`) | **Supported on macOS.** It builds Continuum from source on your Mac and installs it. This is the simplest route today. |
| Build from source by hand on macOS | **Supported.** The same steps the installer runs, shown below. |
| Build from source on Windows or Linux | Not tested. The core engine has CI jobs for both, but the desktop app has only been built and used on macOS. |

**Tested on:** macOS 27.0.1 on Apple Silicon (arm64), with Rust 1.100.1, Node.js 22.11, Codex CLI 0.175.0. Intel Macs haven't been tested.

Apps you build yourself aren't signed with an Apple Developer ID or notarized. macOS opens them on the Mac that built them, because they never carry the download quarantine flag. If you copy a self-built app to another Mac, macOS will refuse to open it from an unidentified developer; build it on that Mac instead.

### Quick install

```bash
git clone https://github.com/adarsharyamaan15/Continuum.git
```

Then open the `Continuum` folder in Finder and double-click **Install Continuum.command**. In Terminal, it:

1. checks for the Xcode Command Line Tools, Rust and Node.js 22, and offers to install any that are missing using each tool's official installer. It asks first. Xcode's tools use Apple's own installer window, so run the installer again once that finishes;
2. builds Continuum (a few minutes the first time);
3. copies `Continuum.app` into Applications, asking before it replaces an existing copy. Your projects and settings are kept;
4. checks whether the Codex CLI and Claude Code are installed, then opens Continuum.

If you downloaded the repository as a ZIP instead of cloning it, macOS treats the installer as an app from the internet and blocks it. Open **System Settings → Privacy & Security**, click **Open Anyway** next to "Install Continuum.command", and confirm. Cloning with Git avoids this. To update later, run `git pull` in the folder and double-click the installer again.

The sections below do the same thing by hand.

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
| Run project tasks with Claude Code | **Claude Code**, with a Claude plan that includes it | [Anthropic's Claude Code setup](https://code.claude.com/docs/en/setup). Sign in by running `claude` once and following its browser prompts. |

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

### 4. Your first task in the command center

1. Open Continuum. With no code project open, it fills the window with the **command center**: a desk scene with a large main display in the middle, agent screens on both sides, and a console on the desk. The top bar shows Codex's remaining usage and a status light for each agent. A fresh install starts with one Codex screen and one Claude screen.
2. Click a screen to choose who gets your request. **ADD AGENT** adds another screen: pick Claude Code or Codex and a role (63 built-in roles, from frontend developer and game developer to SEO specialist, tutor and finance analyst, each with default skills). **ROLES** in the top bar lets you write your own roles and skills. ⚙ under a screen changes it. You can also start a request with "Codex," or "Claude," to choose for that one request.
3. In the console, click **FILES** or **FOLDER** to share something. For each item you choose:
   - **Read**: Continuum may open it;
   - **Share with agents**: its contents may be sent to OpenAI or Anthropic when you ask;
   - **Allow changes** (folders only): Continuum may save results into it and move files within it. It asks before overwriting anything and never deletes.

   The agents can read only what you share. Codex is confined by its sandbox; Claude has only file tools, and Continuum answers each of its file requests from your grants.
4. Type what you want, for example "Summarize these reports into index.md", and press **START** (or ⌘↩). The screen animates while its agent works; progress, refused access attempts and the answer appear on the main display. Several screens can work at the same time. **Stop** ends a task.
5. Results are written to a private folder first. If you allowed changes to exactly one folder, new files are saved there automatically; otherwise choose **Save to…**. Moves the agent proposes are applied inside folders you allowed to change.
6. The **cabinet** on the right of the desk (or **ACCESS** in the top bar) opens the access drawer: change or revoke what you shared, and add apps such as TextEdit to get **Open** buttons. Revoking stops tasks using that item and discards their pending changes; it can't recall content already sent. The **bookshelf** on the left (or **PROJECTS**) opens your code projects.

**Every chat is a project.** With no project open, the main display offers a gallery of starting points. **◇ STACK ▾** in the console starts the project from one of 82 stacks: Next.js, React, Vue, Svelte, Astro, Angular, Express, FastAPI, Django, Rails, Laravel, Spring Boot, Go, Rust, Expo, Flutter, SwiftUI, Tauri, Electron, Phaser, Three.js, Streamlit, Jupyter, Chrome extensions, Discord bots and more. Continuum runs the stack's official setup when its tools are installed, or writes a small starter otherwise. Before anything is created, Continuum suggests the team for your request and stack: which roles, each on Codex or Claude with a model and effort (as a best-result, balanced or lowest-usage plan), with a coordinator and a reviewer when the work needs them, reusing your screens that already fit. **+ ADD ROLE** adds anyone else. **START WITH THIS TEAM** adds the screens and starts, so there's nothing to set up by hand. Your first message creates the project in `~/Continuum Projects/`, gives it `AGENTS.md` and `CLAUDE.md` and the right skills (164 built in, in the open `SKILL.md` format, read natively by Codex and Claude; each is installed only for the agent it was written for, at most 24 per agent), and starts a local git repository. You stay in that project, even after a restart, until you click **＋ NEW**. Inside a project:
- **⟲ CHECKPOINTS** records every agent turn. **CHANGES** shows the diff and sends your line comments back to the agent, and **UNDO TO HERE** puts the files back; an undo can be undone too.
- **▶ PREVIEW** runs the app and opens it in a preview window.

**Memory, tokens and remote control.**
- **◉ MEMORY** is shared by every agent in every project. Add notes yourself, or let agents save what they learn. **⇪ IMPORT FILES / FOLDER** turns your documents (text, code, Markdown, CSV, PDF, Word, RTF, HTML) into notes. From ChatGPT or Claude chat exports it keeps only what you said about yourself.
- **Prompts stay small.** A small local model learns from your runs which notes agents actually use and how many tokens each agent's prompts cost. It sends only what's worth it, within a budget set by the screen's effort, and shortens long earlier results. Each task card shows the prompt's estimated tokens and how much was trimmed.
- **⌁ REMOTE** connects a Telegram bot you make with @BotFather. Its token is kept in your Keychain, and a one-time code pairs your own account. From your phone you can check status, start a project, message it, stop work and, if you allow it, answer approvals, and you're told when work finishes, fails or needs you.

7. To have several agents work together, switch on **TEAM** in the console and send one request. The orchestrator picks a coordinator (a Project coordinator screen if you have one), which plans the work across your screens; the orchestrator then checks who does what. Steps that don't depend on each other run at the same time, and each step receives its prerequisites' summaries, notes and files. The team board on the main display shows the coordinator, every step's owner and status, and any step the orchestrator moved and why, with **STOP TEAM** and **RESUME** (which re-runs only unfinished steps). If you shared one folder with permission to change files, the run becomes a project in a new folder there (listed under **PROJECTS**): the final result, folders included, goes in it, and each step's own work goes in `team-work/`.

Every request passes through the **orchestrator** first. It runs locally and never calls a model. If another screen's role fits a request clearly better, the screen you picked can't take work right now (not ready, or a 5-hour or weekly usage window at 98% or more), or the request is really several jobs, its question replaces the console: **HAND OFF TO …**, **KEEP ON …** or **RUN AS TEAM**. An agent that finishes its part and finds the rest belongs to another screen's role can ask for the same handoff. A request you sent to one screen never moves without your answer. Inside a team run, the orchestrator moves steps between screens on its own, because the files were already shared with both agents. The top bar shows how much of each plan's 5-hour and weekly usage is left, for Codex and Claude.

### 5. Code projects

1. Click **New project**, choose a project folder (empty or an existing codebase) and give it a name.
2. Open it from the **PROJECTS** drawer; it opens inside the command center (✕ on the project chip closes it). Then either:
   - **Run a task:** pick a screen, type what you want built or changed in the console and press **START**; the screen's agent (and role) works on it. Codex works in the project folder inside its sandbox; each tool Claude wants to use appears as an approval card.
   - **Continue in Claude Code yourself (optional):** click **Continue elsewhere**, review the handoff message, and choose which project memory is included through the memory panel's sharing switches. Click **Copy and open Claude Code**. Terminal opens your installed Claude Code in the project folder and waits. Paste the message (Cmd+V) and press Return. Continuum doesn't send anything to Claude Code and can't see that session.
   - **Continue in the Claude or ChatGPT desktop app:** in the same window, click **Copy message** and paste it into a new chat.
3. When you come back from Claude Code or another app, click **I worked outside Continuum**. Continuum compares the project folder with its last snapshot and records the changed files, plus any note you add, so the next agent knows what happened. It records only what it can see in the folder; it doesn't know what you sent or whether the work was finished.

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
- **Provider permission models differ.** Codex runs inside an OS sandbox. Claude Code uses its own permission system: in code projects each of its tool requests becomes an approval card; on the dashboard Continuum answers them itself from your grants, and Claude has only file tools.
- **Billing checks have limits.** Subscription sign-in does not rule out additional charges under every provider configuration.
- **Secret redaction is best-effort.** Unknown credential formats may be missed.
- **Telegram remote control passes through Telegram.** Messages to and from your bot go through Telegram's servers and aren't end-to-end encrypted. Anyone with the bot's token can read them, so revoke it with @BotFather if it leaks. Not yet tested against live Telegram.
- **External side effects require review.** The operation ledger records the commands Codex reports and asks you to review uncertain ones before work is redone, but it can't see inside scripts or subprocesses and doesn't prevent duplicates. Review interrupted work before retrying migrations, deployments, or other external actions.
- **Verification remains incomplete.** Windows execution support, frontend automated tests, and live cross-provider handoff verification are unfinished.

Read the [security model](docs/SECURITY.md) before using Continuum on sensitive projects. Report vulnerabilities through the process in [SECURITY.md](SECURITY.md).

## Roadmap

Development priorities include:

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