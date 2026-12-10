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
- Permissions: `--allowedTools`; `--permission-mode` takes `default` (alias `manual`), `acceptEdits`, `plan`, `auto`, `dontAsk` or `bypassPermissions`. Since v2.1.302, `-p` without a mode runs in `default`, where calls needing approval are denied unless an allow rule, a `PermissionRequest` hook, `canUseTool` or `--permission-prompt-tool` approves them. `--permission-prompt-tool` / `--permission-prompts host` is how Continuum could route approvals.
- `acceptEdits` auto-approves file edits and `mkdir`, `touch`, `rm`, `rmdir`, `mv`, `cp` and `sed` for paths inside the working directory. It still asks for paths outside it, protected paths and other Bash commands.
- `claude auth status` (JSON) reports `loggedIn`, `authMethod` (`none`, `claude.ai`, `oauth_token`, `api_key`, `api_key_helper`, `third_party`), `apiProvider` and `subscriptionType`, plus identifying fields that Continuum ignores. Field shape checked with CLI 2.1.337.
- Authentication precedence (documented): cloud-provider flags, then `ANTHROPIC_AUTH_TOKEN`, then `ANTHROPIC_API_KEY` (always used in `-p` when present), then `apiKeyHelper`, then `CLAUDE_CODE_OAUTH_TOKEN`, then profiles, then subscription login. Continuum scrubs the environment variables and detects the rest through `authMethod`.
- Retry/limit signalling: a `system/api_retry` event whose `error` can be `rate_limit`, `billing_error`, `authentication_failed`, `overloaded`, ….
- `--bare` mode never reads OAuth credentials and **does not use the subscription** (API key only). Continuum must never fall back to it silently.

From community sources (not official, **unverified**): a `rate_limit_event` in stream-json carrying status, `resetsAt` and limit type. Whether it carries a utilization percentage is inconsistent across reports and versions. **Until verified against an installed CLI, Claude is treated as `TelemetryCapability::WarningsOnly` at best, otherwise `Unavailable`, and failover is reactive.**

### Integration-policy status

**Execution remains blocked in the current code.** `ClaudeCodeAdapter::start` rejects an unconfirmed integration even if project requirements are relaxed. The block records an earlier interpretation of provider policy.

The recorded review of the [legal and compliance page](https://code.claude.com/docs/en/legal-and-compliance), reviewed on 2026-12-09, described conditions for running Claude Code in products: it requires applicable commercial terms, an unmodified binary with authentication methods intact, and direct end-user authentication and billing. The earlier claim that this scenario is not addressed does not reflect that recorded review. Continuum's implementation and distribution still need review against those conditions before the block is changed; this documentation update does not enable the adapter or assert compliance.

Authentication is checked through `claude auth status` in the project directory with the execution environment. The parser recognizes subscription sign-in, API keys (including `api_key_helper`), and cloud providers. The recorded status shape was checked with CLI `2.1.337`; this is not end-to-end execution verification. Extra-usage risk remains unknown.

### Adapter status

`ClaudeCodeAdapter` (`crates/agent-adapters/src/claude`) is **implemented but blocked and unverified**. Its execution path is configured to run `claude -p <prompt> --output-format stream-json --verbose --permission-mode acceptEdits`, one invocation per subtask, and later subtasks use `--resume <session_id>`. Shutdown uses the process supervisor with SIGINT → SIGTERM → SIGKILL escalation, termination verification, and workspace quiescence checks. Limits are detected from `rate_limit_event` / `api_retry` / error results. The parser is unit-tested against documented shapes only. It is labelled "experimental" in the app. End-to-end execution and rate-limit shapes still need verification after the integration block is resolved.

### Permission-model audit: `acceptEdits` vs Continuum's guarantees

The blocked Claude execution path is configured with `--permission-mode acceptEdits`. Per Anthropic's documentation, this lets Claude Code **modify files and run certain filesystem commands without asking**. Codex runs with `sandbox: workspace-write` and `approvalPolicy: on-request`, which routes escalations to Continuum. **The two are not equivalent.** An edit that Codex would make silently inside its sandbox is also silent under Claude, but anything Claude Code auto-approves under `acceptEdits` never reaches Continuum's approval prompts. Continuum therefore **does not claim** that its approval prompts cover Claude Code. The provider capability and permission matrix is implemented: agents that cannot meet project requirements are ineligible, and weaker handoffs are rejected by default. Claude is declared as permission-system confinement with escalations denied, rather than routed to Continuum. Candidate mechanisms: Claude's `--permission-prompt-tool` or a `PermissionRequest` hook, to route decisions to Continuum.

The child environment is also scrubbed of `ANTHROPIC_API_KEY` and related variables, because Claude Code prefers an API key over the subscription when one is present.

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
