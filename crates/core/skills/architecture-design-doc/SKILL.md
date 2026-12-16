---
name: architecture-design-doc
description: Writes architecture design documents and ADRs: context, goals and non-goals, options with trade-offs, the decision, risks, rollout and how to verify it. Use before building something non-trivial or when choosing between technical approaches.
---

# Architecture design doc

## Steps
1. Read the relevant code and existing docs (`docs/adr/`, README) so the doc matches reality.
2. Write `docs/design/<topic>.md`:
   - **Context:** what exists today and the problem, with numbers if available.
   - **Goals / non-goals.**
   - **Options:** 2–4 realistic approaches; for each: how it works, pros, cons, cost, risks.
   - **Decision** and why it beats the others for these goals.
   - **Design:** components, data model, APIs, sequence of a typical request (a Mermaid diagram helps).
   - **Failure modes and security:** what breaks, how it's detected, how data stays safe.
   - **Rollout:** steps, migrations, feature flags, how to roll back.
   - **Verification:** tests and metrics that prove it works.
3. If the repo uses ADRs, add a short ADR linking the doc.

## Checks
- A new teammate could implement it from the doc.
- Every "should" has a reason; open questions are listed, not hidden.
