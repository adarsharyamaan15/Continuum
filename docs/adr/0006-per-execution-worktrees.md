# ADR 0006: Per-execution Git worktrees (proposed)

- Status: **proposed**, not implemented
- Date: 2026-12-10
- Related: [ADR 0005](0005-process-supervision-and-execution-safety.md) (execution safety), [ADR 0002](0002-fenced-workspace-leases.md)

## Problem

All agents work in the user's own project folder. ADR 0005 verifies that an outgoing agent's processes are gone and that the folder is quiet before anyone else starts. One case remains undetectable: a descendant that escapes the process group before it is observed and **stays silent**, then writes later, while the next agent is working. Concurrent edits by the user, and a second task in the same project, have the same "shared folder" problem.

## Decision (proposed)

Run every agent execution in its own Git worktree. Integrate its result into the user's checkout only when the task is verified and the user agrees.

**Worktrees isolate working copies. They are not an operating-system sandbox.** A process that escapes supervision can still write anywhere the user can write, including the user's checkout. What worktrees change is that such a process no longer writes into the copy the *next* agent is using. Late writes land in a copy that is no longer trusted, and can be detected there.

## Design

### Layout
- Worktrees live **outside the project folder**, in Continuum's data directory: `<app-data>/worktrees/<project-id>/<execution-id>/`. The project folder itself is never polluted.
- Each worktree is on a local branch `continuum/<task-id>/<n>`. Continuum never pushes, and never runs the user's Git hooks for its own commits (`--no-verify`, `core.hooksPath` set to an empty directory).

### Task start: capturing the starting state without touching the user's files
1. Build a commit from the user's **current** files, including uncommitted and untracked (not ignored) files, using a temporary index (`GIT_INDEX_FILE=<tmp> git add -A`, then `git write-tree` and `git commit-tree`). The user's index, working tree and branches are unchanged.
2. This *base commit* is recorded in the task.

### Each execution
1. `git worktree add <path> -b continuum/<task>/<n> <parent>`. The parent is the base commit for the first execution, otherwise the previous execution's result commit.
2. The adapter runs with `cwd = <worktree>`. Codex's `workspace-write` sandbox and Claude's permission scope then confine writes to the worktree rather than the user's folder.
3. Snapshots, change tracking, checkpoints and quiescence checks run against the worktree.
4. After a **Safe** verdict (the ADR 0005 invariant is unchanged), commit the worktree's changes as the execution's *result commit*. Record its hash and the worktree's final snapshot.

### Handoff
The next agent gets a **new** worktree created from the previous result commit. The old worktree is kept, read-only from Continuum's side, until the task ends. At that point, if its contents differ from its recorded final snapshot, something wrote after release: the task is flagged, and the late changes are shown to the user rather than merged.

### Integration into the user's checkout
When the task is verified:
- **If the user's checkout hasn't changed since the base commit,** apply the base→final diff (fast path).
- **If the user has edited the same files meanwhile,** show a three-way comparison and let the user choose; nothing is applied automatically.
- The user can also simply check out the `continuum/…` branch.

### Non-Git projects
Projects without Git keep today's in-place mode. The UI labels it as weaker isolation, and offers to initialise Git (only with the user's consent).

### Crash recovery
- Worktrees are recorded in a new `worktrees` table (task, execution, path, branch, base, result, state).
- On startup, ADR 0005 reaping runs first, then unfinished worktrees are checked against their last snapshot, and `git worktree prune` removes stale registrations.

## Trade-offs

| Benefit | Cost |
|---|---|
| A silent escaped writer can't corrupt the next agent's copy | Each execution starts from a clean copy: build caches (`node_modules`, `target`) are not shared, so first builds are slower |
| The user can keep editing their own checkout during a task | Integration needs a review/merge step, and conflict UI |
| Every execution is a commit: easy to inspect, diff or discard | Git-only; submodules and LFS need extra handling |
| Late writes become detectable evidence instead of silent corruption | More disk (objects are shared, working files are not) |

Open questions:
- Should ignored build directories be copied or symlinked into new worktrees for speed? Symlinking would reintroduce sharing.
- Should integration be a merge commit or a working-tree apply?

## Tests required before shipping
- The temporary-index capture must not change the user's index or files, including untracked files.
- A late writer in the old worktree must not affect the new worktree, and must be detected at task end.
- Integration fast path, and the conflict path.
- Crash mid-execution followed by restart and pruning.
- Non-Git fallback.
