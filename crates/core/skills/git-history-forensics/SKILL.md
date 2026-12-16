---
name: git-history-forensics
description: Answers questions from git history: when and why a line changed (log -L, blame, pickaxe -S/-G), which commit broke something (bisect), who owns an area and what changed between releases. Use for regressions and archaeology in a repository.
---

# Git history forensics

## Steps
1. Why is this line like this: `git log -L <start>,<end>:<file>` or `git blame -w -C <file>` then `git show <sha>`.
2. When did a string appear or disappear: `git log -S "text" --oneline` (or `-G regex`).
3. Find the breaking commit: `git bisect start; git bisect bad; git bisect good <tag>`; automate with `git bisect run <test command>`; finish with `git bisect reset`.
4. What changed between versions: `git log --oneline v1.2..v1.3`, `git diff --stat v1.2 v1.3`.
5. Ownership: `git shortlog -sn -- path/`.

## Avoid
- Rewriting history (rebase, reset --hard, force push) as part of an investigation.
