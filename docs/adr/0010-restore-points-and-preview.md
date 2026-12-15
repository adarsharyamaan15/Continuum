# ADR 0010: Restore points, change review and live preview

- Status: **accepted** (2026-12-14), implemented
- Related: [ADR 0006](0006-per-execution-worktrees.md), [ADR 0009](0009-every-chat-is-a-project.md)

## Restore points

After every agent turn in a project (a solo task finishing, a team run finishing), and when a project is created, Continuum records a restore point (`crates/workspace-manager/src/restore.rs`, `apps/desktop/src-tauri/src/points.rs`).

- **Where they're kept:** in a Git repository Continuum owns, `<app-data>/restore/<project-id>.git`, with the project folder as the work tree. Recording never writes to the project and never reads or changes the user's own `.git`.
- **How commits are built:** from a temporary index (`GIT_INDEX_FILE`, `add`, `write-tree`, `commit-tree`).
- **How Git runs:**
  - `GIT_CONFIG_NOSYSTEM=1` and `GIT_CONFIG_GLOBAL=/dev/null`;
  - a hooks path pointing at an empty folder, no signing, a fixed author;
  - point ids checked as hex before they reach a command line.
- **What a point holds:** what Git would add. The project's `.gitignore` is honored; `node_modules`, `target`, `.venv`, `dist`, `build`, `.next` and similar are always left out, as are files over 20 MB.
- **UNDO TO HERE:**
  1. shows the plan first: the files to put back and the files to remove;
  2. records a "Before undo" point, so the undo can be undone;
  3. writes the point's files back, keeping folders, executable bits and symlinks;
  4. removes only files that the point lacks and that some point recorded. A file Continuum never saw is never deleted.

  It's refused while a solo task or a team run works in the project.
- **No Git:** if Git is missing (on macOS, the `/usr/bin/git` stub is not used unless the developer tools are installed), undo is off and the reason is shown.

## Change review

**CHANGES** on a checkpoint lists the files that changed since the previous point (additions and deletions) and shows each file's unified diff. Clicking a line adds a comment. **SEND COMMENTS TO …** sends one follow-up message to the project's agent with each comment and its file. There is nothing to merge: agents work in the project folder. Reverting is UNDO TO HERE.

## Live preview

**▶ PREVIEW** chooses how to run the project:
- the stack's `dev` command and port when it has both;
- otherwise the project's `package.json` `dev`/`start`/`serve` script (with `npm install` first when `node_modules` is missing);
- otherwise `manage.py`;
- otherwise a built-in static server for an `index.html`.

How it runs:
- **Dev commands** run through `/bin/sh -c` under the process supervisor. They come from the stack catalog or from the project's own scripts, which are the user's code that they asked to run. The URL is the first local address the server prints, or its known port once something answers there.
- **The static server** binds `127.0.0.1` only. It serves files inside the project only: no `..`, no hidden files, nothing reached through links, at most 50 MB per file, `no-store`, `nosniff`.
- **The Preview window** (label `preview`) loads only `http://localhost` URLs and has **no capabilities** (`capabilities/default.json` lists only `main`), so the previewed app can't call Continuum.
- **While a preview runs,** agents working in the project are told its URL.
- **Every dev server stops** with the app (on `RunEvent::Exit`) or with ■.
