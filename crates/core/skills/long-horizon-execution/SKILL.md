---
name: long-horizon-execution
description: Keeps long, multi-step work on track: an explicit task list, small verified steps, a PROGRESS.md log that survives interruptions, and checkpoints before risky changes. Use for features or migrations that take many steps or more than one session.
---

# Long-horizon execution

## Steps
1. Restate the goal and the definition of done (tests pass, page renders, docs updated).
2. Break the work into steps of 5–30 minutes each, in dependency order. Track them with the task-list tool if available (TodoWrite) and mirror them in `PROGRESS.md`.
3. For each step: do it, verify it (run the test, build, or open the page), then mark it done with one line of evidence in `PROGRESS.md`.
4. Before risky steps (schema changes, mass renames), make sure the current state is committed or checkpointed by the user's tooling, and note how to undo.
5. When something fails twice, stop, write what you tried and what you observed, and re-plan instead of guessing.
6. At the end, re-read the goal, run the full checks, and summarize what changed, what's verified and what's left.

## PROGRESS.md format
```
## Goal
## Done (with evidence)
## Next
## Open questions / assumptions
```

## Avoid
- Big-bang changes across many files without intermediate checks; silently skipping a step.
