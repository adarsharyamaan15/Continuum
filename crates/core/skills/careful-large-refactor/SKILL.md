---
name: careful-large-refactor
description: Refactors large or risky code safely: characterization tests first, small behavior-preserving steps, deprecation paths, and verification after every step. Use for restructuring modules, renaming across a codebase or replacing a core dependency.
---

# Careful large refactor

## Steps
1. State the goal (what gets better) and the invariant (what must not change).
2. Pin behavior: if tests are thin, add characterization tests that capture current outputs for the code you'll touch.
3. Plan small steps that each keep the build green, for example: add the new module → route one caller → route the rest → delete the old path.
4. For public APIs, keep the old name as a deprecated wrapper until callers move.
5. After each step run the build, type checker and tests; fix before moving on.
6. Use the language's tooling for mechanical renames (IDE refactors, `cargo fix`, codemods) and review the diff for accidental changes.
7. Finish by deleting dead code and updating docs.

## Checks
- The diff contains no behavior changes you didn't intend (review it file by file).
- Performance-sensitive paths were benchmarked before and after if touched.
