---
name: test-first-bugfix
description: Fixes bugs test-first: writes a minimal failing test that reproduces the report, makes the smallest fix that turns it green, and keeps the test as a regression guard. Use for any reported bug in code that has a test suite.
---

# Test-first bug fix

## Steps
1. Find the existing test file for the module and mirror its style and helpers.
2. Write one test named after the behavior ("returns empty list when cart is empty") that fails for the reported reason. Run it and confirm the failure message matches the bug.
3. Make the smallest code change that passes it.
4. Run the module's tests, then the whole suite.
5. If the bug came from a missing edge case, add one or two neighboring cases (empty, boundary, unicode, large).

## Checks
- The test fails without the fix (revert the fix mentally or actually to confirm).
- No unrelated snapshots were updated.
