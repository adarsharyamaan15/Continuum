---
name: precise-patch-edits
description: Makes minimal, surgical code changes: reads the surrounding code first, edits with small patches that match local style, avoids unrelated churn and verifies each change compiles and passes tests. Use for bug fixes and focused changes in existing code.
---

# Precise patch edits

## Steps
1. Locate the code with search (`rg -n "symbol"`), then read the whole function and its callers before editing.
2. Decide the smallest change that fixes the problem; note any related change you're deliberately not making.
3. Edit with a patch (apply_patch) that touches only the needed lines; keep the file's formatting, naming and import style.
4. Run the narrowest check first (the one test, `cargo check`, `tsc --noEmit`), then the broader suite.
5. Show the final diff and explain each hunk in one line.

## Checks
- No whitespace-only or reordering changes in unrelated lines.
- No new dependencies unless the task needs them.
- Behavior outside the fix is unchanged (callers still compile, tests still pass).

## Avoid
- Rewriting a file to change three lines; "while I'm here" refactors.
