# ADR 0003: Quota telemetry carries provenance; only confirmed data triggers proactive handoff

- Status: accepted
- Date: 2026-12-09

## Context

Providers expose very different usage information. Codex exposes confirmed percentages per window (verified locally). Claude Code's headless mode may expose limit status but not reliably a percentage. Some agents expose nothing. A UI that shows "Claude: 80%" when the number was guessed would mislead users and cause bad switching decisions.

## Decision

Every reading has a `Provenance` (`Confirmed`, `Estimated`, `Unavailable`) and a `TelemetrySource` (`Provider`, `Mock`).

- Proactive handoff triggers on a **confirmed** percentage ≥ threshold (default 85%) or a **confirmed** provider warning event.
- Estimated readings are stored and displayable but trigger nothing unless the user opts in.
- No telemetry → assessment `Unknown`. The agent remains eligible, and failover is reactive on a confirmed limit event.
- Each window is tracked separately; the most constrained one wins.
- After a limit event, an agent is ineligible until its provider-reported reset time. If none was given, a cooldown policy applies and is reported as a policy.
- Quota signals are persisted and replayed at startup.

## Consequences

- Covered by `unknown_quota_telemetry_never_triggers_proactive_handoff` and the quota-engine unit tests.
- The UI must render provenance, for example "87% (confirmed)", "unknown" and "estimated".
