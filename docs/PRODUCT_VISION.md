# Product vision

## The problem

Developers increasingly hold more than one AI coding subscription. Each has usage windows (for example a 5-hour and a weekly window) and each stops working when its allowance runs out, often mid-task. Today, switching to another agent means:

- opening a different application,
- re-explaining the task, the decisions made so far and the constraints,
- working out what the previous agent changed and what is left,
- re-approving the same commands.

The work survives on disk. The *continuity* is lost.

## Intended experience

This section describes the product goal. The current desktop uses one subtask per request, Claude execution is blocked, and live cross-provider handoff remains unverified. See the [project overview](PROJECT_OVERVIEW.md) for current behavior.

## Continuity workflow

Continuum is a desktop application, macOS first and Windows later, that keeps one continuous conversation per project and runs it on whichever connected agent is able to work. It watches the usage signals each provider officially exposes. Before an agent runs out, Continuum:

1. writes a portable checkpoint of the task from what it observed,
2. lets the current agent finish its current safe unit of work,
3. confirms that agent has stopped touching the workspace,
4. hands the unfinished task, with only the context it needs, to another eligible agent.

When the first agent's allowance resets, it is eligible again. If no warning is available, Continuum fails over when the limit is actually hit. If no agent is available, it pauses with persisted task history and a checkpoint where execution safety permits.

The interface should always be able to see **why** a switch happened, in plain language: "Codex usage reached the configured threshold; paused at a safe boundary."

## Principles

- **Free and open source.** MIT licensed.
- **Local-first.** State lives in a local SQLite database; no Continuum server.
- **Existing subscriptions, supported integrations only.** No credential extraction, no private endpoints, no bypassing limits, no silent switch to paid API usage.
- **Honest telemetry.** Confirmed, estimated and unavailable usage data are distinguished everywhere. Unknown is never displayed as a number.
- **Provider-independent memory.** Checkpoints and project knowledge do not depend on any provider's private conversation history.
- **Reliable continuity.** Persist task history and verify execution safety during recovery.
- **Secure by default.** Verify workspace ownership, avoid shell interpolation, and reject providers that cannot meet project security requirements.
- **Minimal configuration.** Discover what is installed; ask only for what cannot be inferred.

## Non-goals

- Being another chatbot or model wrapper.
- Proxying or pooling subscriptions between users.
- Running agents in the cloud.
- Maximizing usage by evading provider limits.

## Users

Individual developers and small teams who already use two or more coding agents and want them to work as one.
