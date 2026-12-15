---
name: bug-triage
description: Reproduce, isolate and fix a bug, with a test that proves it. Use when something is broken.
---

# Bug triage

## Steps
1. Restate the bug: expected versus actual behavior, and how to reproduce it.
2. Reproduce it (a failing test is best). If you can't, say what you tried.
3. Isolate: find the smallest input and the exact code path; read logs and recent changes.
4. Fix the cause, not the symptom. Keep the fix small.
5. Prove it: the failing test now passes, and other tests still pass.
6. Look for the same mistake elsewhere.

## Report
Cause, fix, test, and anything left uncertain.
