---
name: terminal-debug-loop
description: Debugs from the terminal with a tight loop: reproduce with one command, read the full error, form a hypothesis, add targeted logging or a failing test, fix, and re-run until green. Use for crashes, failing commands and wrong outputs.
---

# Terminal debug loop

## Steps
1. Reproduce: find the shortest command that shows the problem; save it in your plan.
2. Read the entire error and stack trace; note the first frame in project code.
3. Hypothesize one cause at a time and test it cheaply: print/log the values, run a smaller input, check versions (`node -v`, `python -V`, lockfiles).
4. If it's a logic bug, write a failing test that captures it.
5. Fix the cause, not the symptom; remove temporary logging.
6. Re-run the reproduction command and the related tests; then the full suite.
7. Report: cause, fix, evidence (command output before and after).

## Useful commands
- Search: `rg -n`, `rg -l --type ts "pattern"`.
- History of a line: `git log -L <start>,<end>:<file>`, find the breaking commit with `git bisect`.
- Ports and processes: `lsof -i :3000`, `ps aux | rg name`.

## Avoid
- Changing several things at once; disabling tests to get green.
