# ADR 0009: Every chat is a project, started from a stack

- Status: **accepted** (2026-12-14), implemented
- Related: [ADR 0005](0005-process-supervision-and-execution-safety.md), [ADR 0008](0008-general-desktop-access.md), [ADR 0010](0010-restore-points-and-preview.md)

## Problem

Work started in the command center without a project lived in temporary staging folders. Results only reached the user when they had shared a folder with change permission, and then only the final step's top-level files. Users expected the first message of a chat to create a project that the work lands in, to stay in it, and to pick a tech stack the way app builders (Bolt, Lovable, v0, Replit) let them.

## Decision

1. **A new chat creates a project.** The first message with no project open creates `<projects root>/<slug>/`. The root is `~/Continuum Projects` unless the user picks another in the PROJECTS drawer (the `projects_root` app setting, schema v9). The folder is registered as a project, and the message is then sent to it, either to one screen or as a team run working on that project. The app reopens the last project at launch; **＋ NEW** leaves it.
2. **Stacks** (`crates/core/src/stack.rs`, 82 entries in 10 groups) each name:
   - an official non-interactive setup command, when one exists;
   - a small built-in starter;
   - conventions (install, dev, build, test, port);
   - default skills.

   Commands are fixed in code. Only the placeholders `{name}` (a folder-safe slug), `{pkg}` and `{title}` (cleaned of quotes and markup) vary. Nothing from an agent or from free text reaches a command line.
3. **Setup is done by Continuum, not by an agent** (`apps/desktop/src-tauri/src/chat.rs`):
   - **The setup command:**
     - runs only when every tool it needs is on PATH;
     - runs under the process supervisor (process group, termination ladder) with stdin closed, `CI=1`, and the same PATH and billing-variable removal as agents;
     - has a 10-minute limit, and its output streams to the main display.
   - **A command that creates its own folder** runs in a temporary sibling folder; its result is moved into the project.
   - **If the command fails,** the folder (created by Continuum seconds earlier) is emptied and the starter is written instead. When a tool is missing, the starter is written and the user is told what to install.
   - **The command is the only step that uses the network** (package downloads), and only because the user chose that stack.
4. **Every project gets `AGENTS.md`** (read by Codex) **and `CLAUDE.md`** (read by Claude Code), with `CLAUDE.md` importing `AGENTS.md`. These hold the stack, its commands and working rules. Files a setup tool wrote are kept and appended to.
5. **Skills** use the open Agent Skills format. There are 52 built-in `SKILL.md` playbooks in `crates/core/skills/`, plus skills the user writes, stored in the database. A project's skills are written to `.agents/skills/<name>/SKILL.md` (Codex) and `.claude/skills/<name>/SKILL.md` (Claude Code), so both agents load them natively. They come from three places: the stack's defaults, the screen role's defaults, and the user's picks.
6. **Built-in roles grow to 63, each with default skills.** The router matches built-in roles only by their curated keyword lists. Skill names would otherwise match unrelated requests (for example "write-tests" against "write a welcome message").
7. **Files the user picks** are copied into `<project>/inputs/`, because project agents are sandboxed to the project folder. Folder copies use the same rules as saved outputs: no symlinks, no hard-linked files, no `.git` or `node_modules`, at most 2,000 files and 500 MB.
8. **A local git repository** is started in new projects, with a first commit (no hooks, never pushed). If the setup tool already made one, Continuum commits its notes on top.

## Consequences

- Every chat's work lands in a real folder the user can open, run, and continue in project mode.
- Desk-mode history from before projects stays visible under "Earlier work".
- Scaffolding downloads third-party packages for the chosen stack. That is the user's choice, but it is a supply-chain surface like any `npm create`. The command line is shown in the stack picker.
- Version drift in setup flags is handled by the fallback starter, not by failing the chat.
