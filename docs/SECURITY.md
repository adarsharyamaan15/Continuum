# Security model

## Assets

- The user's source code and workspace.
- The user's provider accounts and subscriptions.
- The user's approval decisions.
- Continuum's local state (task history, checkpoints).

## Commitments

1. **No credential handling.** Continuum never reads, copies, stores or forwards provider credentials, tokens or keychain entries. Sign-in happens in each provider's own client and flow. Authentication status comes only from supported commands (for example `codex login status`).
2. **No private endpoints, no limit evasion.** Only documented integration surfaces are used. Usage limits are respected; Continuum switches agents, it does not extend an agent's allowance.
3. **No silent paid usage.** API-key-based (paid) modes are never enabled automatically and are always labelled.
4. **No shell injection.** Every external process (`git`, agent CLIs) is spawned with an argument vector, never through a shell. Paths are arguments, not interpolated strings.
5. **Workspace confinement.** All in-process writes go through `Workspace::resolve`, which rejects absolute paths, `..`, `.` components and symlinks that escape the root. Continuum stores its own state outside the user's workspace.
6. **One writer at a time.** Fenced leases: a stopped or terminated agent's handle is rejected even if it is still held ([ADR 0002](adr/0002-fenced-workspace-leases.md)).
7. **Approvals belong to the user.** Decisions are task-scoped at most and recorded with who asked, who decided, and the execution context. A remembered approval is reused only for the identical action (exact command text, no normalisation) **in an identical context**: same provider, working directory, sandbox mode, environment digest and project security policy. Requests with an unknown context are answered but never remembered. Remembered *denials* apply to the identical action in any context. See `crates/orchestrator/src/permissions.rs`.
8. **Tamper-evident history.** Events, transitions and checkpoints are append-only at the database level. Checkpoints carry a digest.
9. **Honest telemetry.** Mock data is labelled everywhere. Unknown usage is never shown as a number.

## Process safety (implemented 2026-12-09, see ADR 0005)

- Every agent runs as the leader of its own process group, under `continuum-supervisor`. Shutdown escalates SIGINT → SIGTERM → SIGKILL and is **verified** by listing processes.
- After the processes are gone, the workspace must be quiet (two identical snapshots) before anyone else may use it.
- **Invariant:** no incoming agent starts until the outgoing execution is confirmed safe. Otherwise the workspace is quarantined and the task pauses.
- Process starts are recorded in the event log. After an app crash, leftover process groups are found and stopped at startup.
- **Limit:** process groups are not a sandbox. A descendant that escapes (`setsid`) before being observed, and then stays silent, is not detected. Codex additionally runs in its own OS sandbox (`workspace-write`). Per-execution Git worktrees are the recommended next step.
- Non-Unix platforms fail closed (every execution reports unsafe) until a Windows implementation exists.

## Authentication and billing checks

- Codex is used only when `account/read` reports a **ChatGPT** account. API-key sign-in is refused, and the agent card says why.
- Child processes run without `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, `ANTHROPIC_BASE_URL`, `CLAUDE_CODE_USE_BEDROCK/VERTEX/FOUNDRY`, `OPENAI_API_KEY`, `OPENAI_BASE_URL`, `CODEX_API_KEY` and similar (`agent-adapters/src/process.rs::BILLING_ENV_VARS`).
- Claude authentication assurance parses `claude auth status` in the project directory, including API-key-helper and cloud-provider modes. Verified subscription sign-in is required before automatic project execution.
- Codex rejects a thread reporting a model provider other than `openai`. Continuum does not read provider configuration or credential files directly.
- Subscription authentication is not a guarantee against extra charges. Credit telemetry may indicate overage risk; missing data remains unknown. Default project requirements warn about possible or unknown overage.

## Provider eligibility

- Signed in is not the same as permitted. An agent runs only if its integration is confirmed as permitted, its billing is a verified subscription sign-in, its writes are confined, and it doesn't auto-approve escalations (see the capability matrix in [ARCHITECTURE.md](ARCHITECTURE.md)).
- A handoff never silently moves work to an agent with weaker guarantees; the project must opt in with `allow_weaker_handoff`.
- Adapters without a supported billing check are ineligible by default (fail closed).
- Claude Code checks subscription eligibility again in `start`, uses native `default` permissions and routes `can_use_tool` requests to the user. Existing provider allow rules can permit tools without a callback. It is not an OS sandbox.
- "Copy and open Claude Code" (manual handoff) runs no Claude command on the user's behalf. It writes a private, self-deleting launcher (mode 0700, in the user's temporary folder) that changes to the project folder, single-quoted, and starts `claude` with no arguments in the user's interactive login shell, then opens it in Terminal. The folder comes from the stored project, not from the window, and the handoff text is only placed on the clipboard.
- Not yet covered: provider settings that can't be read through a supported interface (e.g. Claude extra-usage settings). Overage is reported as possible or unknown, never as "none" without evidence.

## Secret redaction

- `continuum-core::redact` runs **before** events, memory entries and checkpoints are written, and before live events reach the window. The log is append-only, so redacting later would be too late.
- It covers private keys, Anthropic/OpenAI/Stripe/GitHub/AWS/Slack/Google keys, JWTs, bearer tokens, `key=value` style secrets and passwords in URLs.
- It is pattern-based and best-effort. It will miss secrets in unknown formats. Retention controls (pruning old events) are not implemented yet.

## Import resource limits

Exports are untrusted files. Every limit is enforced while reading, and nothing is extracted to disk (`crates/context-engine/src/import.rs`, `ImportLimits`):

| Resource | Limit |
|---|---|
| File on disk (`.zip` / `.json`) | 1 GiB |
| Archive entries | 50,000 |
| Decompressed `conversations.json` | 512 MiB, counted while decompressing (archive metadata is not trusted) |
| Conversations | 100,000 |
| Messages per conversation | 50,000 |
| ChatGPT tree nodes followed | 200,000 (cycles terminate) |
| JSON nesting | 128 levels (`serde_json` parser limit) |
| Message / transcript / title text | 100,000 / 2,000,000 / 300 characters, truncated with a visible marker |

- Symlink, directory, absolute-path and `..` entries are refused, and so is more than one `conversations.json`.
- Only that one entry is ever decompressed, and the JSON is parsed one conversation at a time.
- The project and all its imported memories are written in a single transaction, so a failed import leaves no partial records. No temporary files are created.

## Imported conversations are untrusted

- Imported chats are stored as reference material, never as instructions.
- When given to an agent they are fenced and labelled **UNTRUSTED**. The agent is told they cannot change its task, the user's constraints or permissions. A fence cannot be closed early from inside an excerpt.
- Each memory entry has a **share with agents** switch (set at import time and changeable later). Entries marked private are excluded from agent context and guided-handoff text.
- At most 8 entries, 4,000 characters each and 16,000 characters in total are sent per run, so transcripts are never forwarded wholesale.
- Permissions are enforced by Continuum and the provider sandbox, not by prompt text, rather than relying on prompt text alone. Provider permission coverage differs; Claude permission callbacks are routed through Continuum, while existing native allow rules remain effective.

## Desktop app hardening

- **CSP:** `default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src ipc: http://ipc.localhost; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`. Inline *styles* are allowed for React style attributes; inline *scripts* are not. The development build has a looser `devCsp` for Vite hot reload.
- **Capabilities:** only `core:default` and `dialog:allow-open`. There are no filesystem, shell or HTTP plugins.

### IPC command audit

| Command | Checks |
|---|---|
| `create_project`, `import_chats` (folder) | The folder must exist, be writable, and not be `/`, a system folder (`/System`, `/Library`, `/Applications`, `/usr`, `/bin`, `/sbin`, `/opt`, `/private/etc`, …), `/Users`, the home folder or anything above it, `~/Library`, or Continuum's data folder. Name ≤ 200 characters. |
| `send_message` | The request must be non-empty and ≤ 50,000 characters; the agent must be one of `auto`, `codex`, `claude-code`; the project must exist. |
| `set_project_agent` | Agent whitelist; the project must exist. |
| `resume_task`, `cancel_task` | The task must exist. |
| `answer_approval` | Only answers a request that is actually pending; anything else is a no-op. |
| `preview_import`, `import_chats` | The file must be a `.zip` or `.json` of at most 1 GB; the selection must be de-duplicated, in bounds and ≤ 500. |
| `add_note`, `sync_external_changes` | Note ≤ 20,000 characters; the project must exist. |
| `delete_memory`, `set_memory_shared` | The project must exist; the SQL is scoped by project id, so an entry from another project can't be touched. |
| `project_detail`, `handoff_text` | Read-only; the project must exist. Handoff text includes shared memory only. |
| `agents_status`, `list_projects` | No input. |

## Retry limitations and the operation ledger

- Desktop requests are created as **not** idempotent, so retrying an interrupted request needs the user's approval. Subtasks the spec doesn't describe are never assumed idempotent.
- The operation ledger (ADR 0007) records commands, file changes and tool calls reported by Codex. It **blocks resumption** (and completion) while any operation's outcome is unknown, or partial and either beyond the project folder or in a step that will be redone, until the user reviews that specific operation. A review is invalidated by later evidence and never transfers to another run's operation.
- Limits:
  - **Provider reports only:** the ledger only knows what the provider reports. Sandboxed Codex commands are seen only after they start; work done inside scripts, subprocesses, hooks or MCP servers is invisible.
  - **Pattern matching:** command patterns (e.g. `git push`, `terraform apply`) can only raise the assessed risk; an unrecognised command is never treated as safe.
  - **Sandbox evidence:** scope "project folder only" relies on the sandbox policy Codex reports and on Codex enforcing it. Continuum does not verify that enforcement.
  - **No exactly-once guarantee:** nothing prevents an agent from repeating an equivalent operation, and external actions are not guaranteed to happen only once.

## Reporting vulnerabilities

See the repository-level [SECURITY.md](../SECURITY.md).

## Custom ACP adapters

User-configured ACP executables are trusted local code with their own tools, account selection and native permission rules. ACP does not prove billing or sandbox confinement. Checking the selected provider CLI authentication cannot verify that a custom adapter uses that same account. Continuum exposes no client filesystem/terminal RPCs, answers single-use permission options only, and supervises child processes. Custom adapters are available for code projects only. The project may explicitly permit handoffs between different permission models; stricter defaults remain in effect until that setting is enabled.
