---
name: ab-test-analysis
description: Analyzes A/B test results correctly: sample ratio checks, conversion and revenue metrics, confidence intervals, significance and power, segment pitfalls and a plain-language recommendation. Use when an experiment has finished or someone asks if a change worked.
---

# A/B test analysis

## Steps
1. Check data quality: sample ratio mismatch (chi-square on assignment counts), duplicates, bots, test duration covers full weeks.
2. Primary metric: compute rates per variant, absolute and relative difference, 95% confidence interval (two-proportion z-test or bootstrap for revenue).
3. Guardrails: confirm no harm.
4. Segments only if planned; treat unplanned segment wins as hypotheses.
5. Recommendation in plain language: ship, don't ship, or rerun with more traffic, with the expected impact range.

## Checks
- State the uncertainty; never report only a p-value.
