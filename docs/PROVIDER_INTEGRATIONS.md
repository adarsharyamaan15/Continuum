# Provider integrations

This document separates what has been **verified** from what is **documented but not yet verified**, and from what is **unresolved**. Nothing here was obtained by reading credential files, extracting tokens or calling private endpoints.

Evidence recorded on 2026-12-09. Live results below are historical observations, not a guarantee across CLI versions. Discovery uses PATH lookup and supported version commands without reading credentials.

## OpenAI Codex

### Recorded protocol observations (2026-12-09)

1. **`codex app-server` speaks JSON-RPC 2.0 over stdio.** The CLI marks it `[experimental]`. Transports offered: `stdio://` (default), `unix://`, `ws://`.
2. **The protocol schema can be generated locally** with `codex app-server generate-json-schema --out <dir>`. From the generated schema (v2):
   - Client requests include `initialize`, `thread/start`, `thread/resume`, `thread/fork`, `turn/start`, `turn/steer`, `turn/interrupt`, `account/read`, `account/rateLimits/read`, `account/usage/read`, `command/exec`, `model/list`.
   - Server notifications include `turn/started`, `turn/completed`, `turn/diff/updated`, `turn/plan/updated`, `item/started`, `item/completed`, `item/fileChange/*`, `item/commandExecution/*`, `thread/tokenUsage/updated`, **`account/rateLimits/updated`**, `error`, `warning`.
   - Server→client requests include **`item/commandExecution/requestApproval`**, **`item/fileChange/requestApproval`**, `item/permissions/requestApproval`. Approvals can therefore be routed through Continuum.
3. **Live, read-only probe** (`initialize` → `account/rateLimits/read`, with no turn started and no model usage). It returned a snapshot with:
   - `limitId: "codex"`;
   - `primary`: `usedPercent`, `windowDurationMins: 300` (5-hour window), `resetsAt`;
   - `secondary`: `usedPercent`, `windowDurationMins: 10080` (weekly window), `resetsAt`;
   - `rateLimitReachedType: null` (enum includes `rate_limit_reached`, `workspace_*_usage_limit_reached`, `*_credits_depleted`).

   **Conclusion: Codex exposes confirmed percentage telemetry for two simultaneous windows, plus a push notification on change.** This is exactly the input the quota engine's `Confirmed` path expects. A configurable 85% threshold is meaningful for Codex.
4. `account/rateLimits/updated` is documented in the schema as a *sparse* update to be merged into the last full snapshot. The adapter merges per window: each non-null window replaces only that window's reading, and null windows are ignored.

### Recorded live runs (2026-12-09, codex-cli 0.175.0)

- `CodexAdapter` ran real turns from the app and from `crates/agent-adapters/tests/live_codex.rs` (opt-in). In those runs:
  - `thread/start` was used with `sandbox: workspace-write` and `approvalPolicy: on-request`, and `turn/start` with the context package as text input;
  - `item/completed` notifications were mapped to agent messages and commands, and `turn/completed` to subtask completion;
  - `account/rateLimits/updated` arrived during the turn (usage-window percentages changed) and was recorded as confirmed telemetry;
  - files were written through shell commands, not file-change items. The snapshot diff (`ChangeTracker`) caught them, which confirms on-disk diffing is required.
- **Version requirement:** codex-cli 0.149.1 was rejected by the service for the account's default model ("requires a newer version of Codex"), and 0.175.0 worked. Continuum surfaces this error as is. A future version check should tell users to update.
- A recorded desktop follow-up used shared project memory after external changes were synced. This is a historical observation, not a general accuracy guarantee.

### Hardening (2026-12-09, phase 1)

- **Sign-in type:** `account/read` returns `account.type` (`chatgpt`, `apiKey`, `amazonBedrock`, …), as confirmed from the generated schema. Continuum runs Codex only if it is `chatgpt`. Availability also refuses `codex login status` output that mentions an API key.
- **Process tree:** `codex` is a Node wrapper (`#!/usr/bin/env node`) around a native binary. The adapter now runs it as a supervised process group and verifies the whole tree is gone. Live test: no `codex app-server` process remained after the run.
- **Environment:** `OPENAI_API_KEY`, `OPENAI_BASE_URL`, `CODEX_API_KEY` etc. are removed from Codex's environment.

### Read-only checks recorded 2026-12-10 (no model call)

- `account/read` → `account.type` = `chatgpt`, with a `planType`. Only the type and plan are used; identifying fields are ignored.
- `account/rateLimits/read` → `rateLimits.credits` = `{hasCredits, unlimited, balance}`. Continuum reports overage as *possible* when credits exist or are unlimited, *not detected* when neither applies, and *unknown* when the field is missing.
- `thread/start` with `ephemeral: true` returns `modelProvider: "openai"` for a ChatGPT sign-in. The adapter checks this field on every run and refuses any other provider.
- OpenAI's app-server documentation states that only `completed` indicates a successful turn (`failed` and `interrupted` do not), which matches the adapter. It also states that apps may be allowed to "use credits after reaching your usage limit", which is why credits count as possible overage.

### Live runs recorded 2026-12-10 (codex-cli 0.175.0, opt-in tests)

These are real provider runs, separate from the simulated scenario tests:
- `live_codex` (adapter only): the turn completed; `hello.txt` was written by a shell command and caught by the snapshot diff; no `codex app-server` process remained.
- `live_codex_orchestrated::codex_full_workflow_through_the_engine`:
  - the request completed in about 19 s;
  - eligibility passed, and no `eligibility_changed` was recorded;
  - 6 confirmed provider usage readings were recorded;
  - the file change was reconciled;
  - the completion checkpoint was valid;
  - `execution_released` was recorded and the recorded process group was confirmed gone.
- `live_codex_orchestrated::codex_cancellation_stops_the_running_command`:
  - Codex was running `sleep 25` when Continuum cancelled the task;
  - the task ended as cancelled about 0.7 s after the request, and the command's process was gone;
  - the Codex process group was confirmed gone, and `execution_released` was recorded;
  - the follow-up step (`done.txt`) never ran.

  This verifies that cancellation stops the running command. It does not prove workspace consistency for every possible interrupted command.
- No Codex or test processes were left after the three runs (process lists compared before and after).

### Operation ledger mapping (2026-12-10)

- **Sandbox evidence:** the sandbox comes from the `thread/start` response's `sandbox` (`SandboxPolicy`: `workspaceWrite` with `networkAccess` and `writableRoots`, `readOnly`, `dangerFullAccess`, `externalSandbox`). This is what Codex reports it applied, not what Continuum asked for.
- **Item mapping:** `item/started` and `item/completed` for `commandExecution`, `fileChange` and `mcpToolCall` map to ledger events, keyed by `threadId` plus item `id`. Status `completed`, `failed` or `declined` and `exitCode` give the outcome; `inProgress` leaves it open.
- **Hints:** `commandActions` (described by OpenAI as best-effort parsing) and an MCP `readOnlyHint` are shown as hints only.
- **Approvals:** approval requests carry `itemId`, so the operation is recorded before it can run.

### Ledger observed live (2026-12-10, codex-cli 0.175.0)

- **Successful command:** `item/started` and `item/completed` for `commandExecution` arrived with the thread id and an `exec-…` item id. The `thread/start` response reported `workspaceWrite` with network off. Ledger: `Started` → `Finished(Completed, 0)`.
- **Interrupted command:** after `turn/interrupt`, Codex sent no `item/completed` for the running `sleep`. Continuum closed it as interrupted with an unknown outcome.
- **App killed with SIGKILL mid-command:** Codex and the command exited with it. On restart the operation was closed and resumption paused at the review.

### Not yet verified

- Workspace consistency after `turn/interrupt` interrupts a command that was mid-write. Cancellation of a running command is verified (above); partial writes are reconciled by the snapshot diff but not by a live test.
- Restart recovery with real Codex: hard-killing Continuum mid-turn is not covered by a live test; restart reaping is verified with real (non-Codex) process trees only.
- A real `usageLimitExceeded` event (mapped to reactive failover; covered only by unit tests with recorded shapes).
- Exact shape of a limit-reached failure during a turn (error notification vs `turn/completed` status).
- Reaping a Codex process tree that survives an app crash. In the observed crash runs, Codex and its command exited together with the app.
- Stability guarantees of an `[experimental]` protocol across CLI updates. The adapter should pin and check the protocol version at `initialize`.

### Integration and billing checks

The capability matrix classifies Codex as permitted based on OpenAI's [app-server integration documentation](https://learn.chatgpt.com/docs/app-server). Runtime checks require a ChatGPT account and reject a thread reporting a model provider other than `openai`. Credit telemetry can indicate possible extra usage; missing credit data remains unknown. Default project requirements warn about possible or unknown overage rather than rejecting it. Subscription sign-in is not a zero-cost guarantee.

## Anthropic Claude Code

### Documented interfaces (adapter not verified end to end)

From *Run Claude Code programmatically* (code.claude.com/docs/en/headless):

- Headless mode: `claude -p "<prompt>"`; `--output-format stream-json` (requires `--verbose`; `--include-partial-messages` for deltas).
- Sessions: `--resume <session_id>` (id from JSON output), `--continue`.
- Permissions: `--allowedTools`; `--permission-mode` takes `default` (alias `manual`), `acceptEdits`, `plan`, `auto`, `dontAsk` or `bypassPermissions`. Since v2.1.302, `-p` without a mode runs in `default`, where calls needing approval are denied unless an allow rule, a `PermissionRequest` hook, `canUseTool` or `--permission-prompt-tool` approves them. `--permission-prompt-tool` / `--permission-prompts host` is how Continuum routes approval requests.
- `acceptEdits` auto-approves file edits and `mkdir`, `touch`, `rm`, `rmdir`, `mv`, `cp` and `sed` for paths inside the working directory. It still asks for paths outside it, protected paths and other Bash commands.
- `claude auth status` (JSON) reports `loggedIn`, `authMethod` (`none`, `claude.ai`, `oauth_token`, `api_key`, `api_key_helper`, `third_party`), `apiProvider` and `subscriptionType`, plus identifying fields that Continuum ignores. Field shape checked with CLI 2.1.337.
- Authentication precedence (documented): cloud-provider flags, then `ANTHROPIC_AUTH_TOKEN`, then `ANTHROPIC_API_KEY` (always used in `-p` when present), then `apiKeyHelper`, then `CLAUDE_CODE_OAUTH_TOKEN`, then profiles, then subscription login. Continuum scrubs the environment variables and detects the rest through `authMethod`.
- Retry/limit signalling: a `system/api_retry` event whose `error` can be `rate_limit`, `billing_error`, `authentication_failed`, `overloaded`, ….
- `--bare` mode never reads OAuth credentials and **does not use the subscription** (API key only). Continuum must never fall back to it silently.

From community sources (not official, **unverified**): a `rate_limit_event` in stream-json carrying status, `resetsAt` and limit type. Whether it carries a utilization percentage is inconsistent across reports and versions. **Until verified against an installed CLI, Claude is treated as `TelemetryCapability::WarningsOnly` at best, otherwise `Unavailable`, and failover is reactive.**

### Local automatic execution (updated 2026-12-11)

The previous blanket integration block has been removed. Anthropic's [subscription help article](https://support.claude.com/en/articles/15036540-use-the-claude-agent-sdk-with-your-claude-plan), checked 2026-12-11, explicitly describes subscription accounting for `claude -p`, Agent SDK and third-party app use. This is not a promise that every product or distribution model meets all provider terms. Continuum hosts an unmodified, locally installed CLI, keeps authentication with the provider, and does not proxy credentials or usage.

The adapter checks `claude auth status` in the project directory before execution. API-key, helper, cloud and unknown authentication modes remain ineligible for subscription-only execution. Child API-key environment variables are removed; provider extra-usage settings are not observable and are reported as unknown.

The invocation uses `-p --input-format stream-json --output-format stream-json --verbose --permission-mode default --permission-prompt-tool stdio`. It initializes the control protocol, sends the prompt as a user message, and answers `can_use_tool` requests through Continuum's approval resolver. Approval returns the original tool input; denial returns a deny response. These decisions are single-use, without remembered permission context. Subsequent subtasks resume the provider session. Cancellation and cleanup use the existing process supervisor and workspace quiescence checks.

Claude's native permissions, including existing user/project rules, determine which calls request approval. Continuum does not claim an OS sandbox for Claude. Tool identities and completion events are recorded for interruption recovery. A successful turn does not prove that every requested outcome was achieved. Rate-limit percentages are unavailable; limit handling remains reactive.

On 2026-12-11, local Claude Code 2.1.341 accepted initialization, submitted a write approval and wrote the requested file after approval. A denied write also returned a refusal. Final shutdown verification failed because the test sandbox denied process enumeration; the live smoke test therefore remains failing in that environment. No live cross-provider failover or rate-limit exhaustion was tested. The adapter remains experimental.

Projects may explicitly allow handoffs between different permission models. By default, moving from Codex's OS confinement to Claude's native permissions is rejected as a weaker handoff. General desktop folder grants are separate: Claude remains unavailable there until equivalent isolation is implemented.

### Additional ACP adapters

`crates/agent-adapters/src/acp.rs` implements ACP v1 over newline-delimited JSON-RPC. Connected agents are saved in the app data directory's `acp-agents.json` and loaded at startup. The desktop validates configuration and launches the absolute executable with argument strings directly, without shell interpolation. No package is downloaded or installed automatically.

Supported: initialize, session/new, session/prompt, session/update, session/request_permission and session/cancel. Client capabilities are empty: filesystem and terminal RPCs are not exposed. Approvals select only `allow_once` / `reject_once`; missing single-use options cancel the request. Sparse tool updates preserve operation details. Unsupported methods receive JSON-RPC errors. Startup requests have timeouts and cancellation; execution shutdown uses the same supervisor as built-in providers.

Custom adapters are trusted local programs. The chosen official provider CLI supplies the sign-in check, but ACP cannot establish that the adapter actually uses the same credentials, subscription, billing settings or permission behavior. This limitation is disclosed in Connected agents and assurance notes. Supported subscription choices are currently Claude Code and Codex. Compatibility with individual third-party adapters, authentication workflows and billing behavior requires separate testing. No third-party adapter was live-certified during this change.

Implementation patterns were compared with [Vibe Kanban](https://github.com/BloopAI/vibe-kanban), [Happy](https://github.com/slopus/happy), and the [ACP protocol](https://agentclientprotocol.com/protocol/overview). These projects demonstrate technical patterns, not blanket provider authorization. Continuum retains its own approval and shutdown checks.

### Guided handoff

Continuum does not automate consumer chat apps. The user copies a handoff message built from shared project memory, works in the external tool, and selects "I worked outside Continuum". Continuum records observed folder changes and the user's note. This workflow does not establish blanket compliance with a provider's terms; the external tool's terms still apply.

## Cursor

No adapter is implemented. Headless execution and telemetry compatibility remain future work.

## Sources

- Claude Code headless docs: https://code.claude.com/docs/en/headless
- Claude Code legal and compliance: https://code.claude.com/docs/en/legal-and-compliance
- Community notes on `rate_limit_event` (unofficial): https://claudeissues.com/issue/77018-expose-rate-limit-utilization-used-percentage-in-headless-contexts-stream-json-o
- Codex: historical locally generated app-server JSON schema (`codex app-server generate-json-schema`); live adapter runs recorded with CLI 0.175.0.

- OpenAI app-server documentation: https://learn.chatgpt.com/docs/app-server
