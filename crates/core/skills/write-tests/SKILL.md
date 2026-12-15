---
name: write-tests
description: Write focused automated tests for new or changed behavior, using the project's existing test tools. Use whenever code changes.
---

# Write tests

## Steps
1. Find the project's test runner and conventions (look for `test` scripts, `tests/`, `*_test.*`, `*.spec.*`). Use them; don't add a new framework unless there is none.
2. For each behavior that changed, write tests for: the normal case, edge cases (empty, zero, very large, unicode), and the error case.
3. Name tests after the behavior ("rejects an expired token"), not the function.
4. Keep tests independent: no shared mutable state, no order dependence, no real network or real accounts. Use temporary folders for files.
5. Run the tests. If you can't run them here, say so clearly and explain how to run them.
6. When fixing a bug, first write a test that fails because of the bug, then fix it.

## Avoid
- Tests that only restate the implementation.
- Sleeping for timing; wait for a condition instead.
- Snapshot tests for logic that can be asserted directly.
