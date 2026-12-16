---
name: final-self-review
description: Reviews its own work before declaring a task done: re-reads the request, inspects the full diff, runs checks, looks for missed edge cases and reports honestly what is and isn't verified. Use at the end of every coding task.
---

# Final self-review

## Steps
1. Re-read the original request; list each thing that was asked.
2. Read the whole diff (`git diff` or the changed files) as a reviewer would: unintended changes, debug code, commented-out blocks, TODOs, secrets.
3. Run the project's checks (format, lint, type check, tests, build). Fix what fails.
4. Probe edge cases for what you built: empty input, huge input, errors, slow network, permissions, concurrency.
5. Check user-facing text for typos and clarity.
6. Report: what changed (by file), how it was verified (commands and results), what wasn't verified and why, follow-ups.

## Avoid
- "Should work" without running it; hiding a failing test; claiming more than the evidence shows.
