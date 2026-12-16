---
name: flaky-test-hunter
description: Finds and fixes flaky tests: reruns to measure flake rate, isolates order, timing, randomness and shared-state causes, and replaces sleeps with proper waits. Use when tests pass and fail intermittently.
---

# Flaky test hunter

## Steps
1. Measure: run the test 20–50 times (`for i in $(seq 30); do npx vitest run path -t "name" || echo FAIL; done`), note the failure rate.
2. Check order dependence: run alone vs with the suite; randomize order if the runner supports it.
3. Common causes and fixes:
   - Timing: replace `sleep`/fixed timeouts with waiting for a condition (Playwright auto-waits, `waitFor`).
   - Shared state: reset databases, mocks, globals and temp dirs per test.
   - Randomness and time: seed RNGs; freeze the clock.
   - Network: mock external calls.
   - Concurrency: await all promises; avoid parallel writes to the same file.
4. Fix and re-run the loop until 0 failures in 50 runs.

## Avoid
- Adding retries to hide the flake; increasing timeouts as the only fix.
