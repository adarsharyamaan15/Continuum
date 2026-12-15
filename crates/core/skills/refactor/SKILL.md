---
name: refactor
description: Improve code structure without changing behavior, in small verified steps. Use when code is hard to change or understand.
---

# Refactor

## Steps
1. Make sure tests cover the behavior you're about to touch; add characterization tests if they don't.
2. Change one thing at a time: rename, extract a function, remove duplication, simplify a condition.
3. Run the tests after each step.
4. Don't mix refactoring with new features or bug fixes in the same change.
5. Delete dead code instead of commenting it out.

## Report
What changed structurally, why it's easier to work with now, and confirmation that behavior is unchanged (tests run, or how to check).
