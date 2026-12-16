---
name: llm-evals
description: Builds evaluation suites for LLM features: test cases from real usage, deterministic checks, rubric-based model grading, regression tracking across prompt and model changes. Use before changing prompts or models in an AI feature.
---

# LLM evals

## Steps
1. Collect 30–100 real inputs covering common, edge and adversarial cases; store as JSONL with expected properties.
2. Prefer deterministic checks: JSON schema validity, contains/excludes, exact fields, numeric tolerance, tool called with the right arguments.
3. For open-ended quality, use a rubric (1–5 on specific criteria) graded by a model, and spot-check the grader against human labels.
4. Run the suite on every prompt/model change; record pass rate, cost, latency.
5. Keep failures as new cases.

## Checks
- A dashboard or table shows score per version; no change ships if the score drops without a reason.
