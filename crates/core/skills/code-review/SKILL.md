---
name: code-review
description: Review a change for correctness, clarity, safety and maintainability, and report findings by severity. Use before merging or handing work on.
---

# Code review

## How to review
1. Read the request or task first, so you judge the change against what was asked.
2. Read the whole diff, then the surrounding code for each change.
3. Look for, in order:
   - **Correctness:** wrong logic, missing cases, off-by-one, null/undefined, races, error paths that swallow failures.
   - **Safety:** injection, unsafe file paths, secrets in code, missing auth checks, unbounded input.
   - **Behavior changes** callers won't expect.
   - **Tests:** is the new behavior tested? Do tests actually fail without the change?
   - **Clarity:** names, dead code, duplication, comments that no longer match.
4. Don't nitpick style a formatter would fix.

## Report
Group findings as **Must fix**, **Should fix**, **Nit**. For each: file and line, what's wrong, a concrete failure scenario, and a suggested fix. End with what you checked and found fine.
