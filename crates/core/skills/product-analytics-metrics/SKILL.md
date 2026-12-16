---
name: product-analytics-metrics
description: Defines and instruments product metrics: north-star metric, funnels, activation and retention cohorts, event naming, tracking plans and dashboards that answer real questions. Use when setting up analytics or deciding what to measure.
---

# Product analytics metrics

## Steps
1. Choose a north-star metric that reflects delivered value, plus 3–5 input metrics.
2. Tracking plan (`docs/tracking-plan.md`): event names in `object_action` form (`project_created`), properties, where fired, owner.
3. Instrument server-side for important events; client-side for UI interactions; respect consent and privacy rules.
4. Funnels for key flows; retention cohorts by sign-up week; activation rate.
5. Dashboards answer named questions ("Are new users activating?"), not every event.

## Checks
- Events fire once (no duplicates on re-render); no personal data in event properties.
