---
name: feature-flags
description: Implements feature flags and gradual rollouts: flag definitions, targeting rules, safe defaults, kill switches, cleanup of stale flags, using a provider or a simple in-house table. Use to ship incomplete or risky features safely.
---

# Feature flags

## Steps
1. Choose: environment variables for build-time toggles; a database table or a provider (open source or hosted, as the user prefers) for runtime flags.
2. Name flags by intent (`checkout-v2`), with owner, description and expiry date.
3. Evaluate on the server where possible; default to off (safe) if the flag service fails.
4. Roll out: internal users → 5% → 50% → 100%, watching errors and metrics.
5. Keep a kill switch for risky integrations.
6. Remove the flag and dead code once fully rolled out.

## Checks
- Tests cover both flag states.
