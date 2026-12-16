---
name: growth-experiments
description: Plans and runs growth experiments: hypotheses with metrics, ICE prioritization, A/B test design with sample size, guardrail metrics and a results log. Use when trying to improve sign-ups, activation, retention or revenue.
---

# Growth experiments

## Steps
1. Pick the funnel stage with the biggest drop (acquisition, activation, retention, revenue, referral).
2. Write hypotheses: "If we [change], then [metric] will [improve] because [reason]."
3. Prioritize with ICE (impact, confidence, ease, 1–10 each).
4. Design the test: primary metric, guardrails (refunds, churn, performance), minimum detectable effect, sample size and duration (full weeks).
5. Ship behind a flag; don't peek and stop early.
6. Log results in `docs/experiments.md`: hypothesis, setup, result, decision, learning.

## Checks
- Each experiment has one primary metric decided before launch.
