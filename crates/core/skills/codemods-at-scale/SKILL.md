---
name: codemods-at-scale
description: Performs large mechanical code changes safely with codemods: ast-grep or jscodeshift rules, ripgrep-guided sed for simple cases, dry runs, and verification by build and tests. Use for API migrations, renames and pattern replacements across many files.
---

# Codemods at scale

## Steps
1. Count the occurrences first (`rg -c "pattern" | wc -l`) and sample a few to understand variants.
2. Choose the tool:
   - Structural changes: `ast-grep` rules (`sg run -p 'oldFn($A)' -r 'newFn($A)' --lang ts`), or jscodeshift for JS/TS transforms.
   - Simple literal renames: `rg -l "old" | xargs sed -i '' 's/old/new/g'` (macOS sed) only when the token is unambiguous.
3. Dry run and review the diff on a sample before applying everywhere.
4. Apply, then run formatter, type checker and tests.
5. Handle the leftovers that the rule didn't match by hand and list them.

## Checks
- `git diff --stat` matches the expected file count; no changes in generated or vendored files.
