---
name: type-error-sweep
description: Clears type-checker and compiler errors across a project (TypeScript tsc, mypy/pyright, cargo check, go vet) in a loop, fixing root causes rather than silencing them. Use after upgrades, large refactors or when a build has many type errors.
---

# Type error sweep

## Steps
1. Run the checker and save the output (`npx tsc --noEmit --pretty false > /tmp/tsc.txt`, `mypy .`, `cargo check --message-format short`).
2. Group errors by root cause (one wrong type definition often causes dozens), and fix causes first.
3. Fix in batches by file; re-run the checker after each batch.
4. Prefer real types over escapes: no `any`, `@ts-ignore`, `# type: ignore` or `unwrap()` added just to silence; if unavoidable, add a comment explaining why.
5. Finish with the test suite.

## Checks
- Error count goes to zero; no new suppressions without a comment.
