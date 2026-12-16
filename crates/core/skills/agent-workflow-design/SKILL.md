---
name: agent-workflow-design
description: Designs LLM and agent workflows: task decomposition, prompts with examples, tool definitions, structured outputs, evaluation sets and guardrails, using the user's chosen models. Use when building features that call language models or multi-agent pipelines.
---

# Agent and LLM workflow design

## Steps
1. Define the job: inputs, outputs (as a JSON schema where possible), quality bar, latency and cost budget.
2. Start with the simplest design: one well-written prompt. Add steps (retrieve → draft → check) only when evals show the need.
3. Prompts: role and goal, the context, explicit rules, 2–3 examples of good output, the output format. Keep stable parts first so prompt caching can apply.
4. Tools: few, well-named, with precise descriptions and typed parameters; return concise results.
5. Guardrails: validate outputs against the schema, retry with the error once, cap loops and spend, never let model output run commands or SQL unchecked.
6. Evals: a set of 20–50 real cases with expected properties; run them on every prompt change and track a score.
7. Log inputs, outputs, tokens and latency (with secrets redacted) to improve the system.

## Checks
- There's a measurable eval, not just eyeballing.
- Failure of the model degrades gracefully (fallback text, human review).
