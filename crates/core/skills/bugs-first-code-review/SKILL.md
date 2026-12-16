---
name: bugs-first-code-review
description: Reviews a diff or pull request with a bugs-first lens: correctness, security, data loss, concurrency and error handling ahead of style, reporting each finding with priority, file:line and a concrete fix. Use when asked to review changes or before merging.
---

# Bugs-first code review

## Steps
1. Get the diff (`git diff main...HEAD` or the PR) and read the description to learn the intent.
2. For each changed file, check in this order:
   - Correctness: logic errors, off-by-one, null/undefined, wrong conditions, unhandled cases.
   - Security: injection, missing auth checks, secrets, unsafe deserialization, path traversal.
   - Data: migrations, data loss, irreversible operations, transactions.
   - Concurrency: races, shared state, missing awaits.
   - Errors: swallowed exceptions, missing retries/timeouts, unclear messages.
   - Tests: are the new paths tested?
   - Then readability and style, only if it matters.
3. Report findings as a list, most severe first:
   `[P0|P1|P2|P3] path:line — problem. Why it matters. Suggested fix.`
4. Say clearly when you found nothing serious, and what you didn't check.

## Avoid
- Style nitpicks drowning real issues; speculative findings without a scenario that triggers them.
