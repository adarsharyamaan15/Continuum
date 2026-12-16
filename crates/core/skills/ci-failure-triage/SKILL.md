---
name: ci-failure-triage
description: Triages failing CI runs: reads the logs, classifies the failure (code, test, flaky, environment, dependency), reproduces it locally with the same commands and versions, and fixes or reports it. Use when a pipeline is red.
---

# CI failure triage

## Steps
1. Get the failing job's log (`gh run view <id> --log-failed` if the GitHub CLI is set up, or the log the user shares).
2. Find the first real error (not the last line). Classify it: compile/type error, test failure, lint, flaky test, environment (versions, missing secrets), dependency or network.
3. Reproduce locally with the CI's exact commands and tool versions (read the workflow file).
4. Fix code and test failures; for environment issues, pin versions or update the workflow; for flaky tests see `flaky-test-hunter`.
5. Re-run the same commands locally to confirm.
6. Report the cause and the fix; never claim CI passes until it actually runs green there.

## Avoid
- Retrying until it passes without understanding why; disabling failing jobs.
