---
name: hooks-and-automation
description: Sets up Claude Code hooks and project settings that automate routine checks (format after edits, run tests before stopping, block edits to protected files) so quality doesn't depend on remembering. Use when a project wants consistent automatic checks during agent work.
---

# Hooks and automation

Claude Code runs hooks configured in `.claude/settings.json` at events such as `PreToolUse`, `PostToolUse`, `UserPromptSubmit` and `Stop`.

## Steps
1. Propose the hooks to the user first; they change how every future session behaves.
2. Common, safe hooks:
   - `PostToolUse` matching `Edit|Write`: run the formatter on the edited file (prettier, ruff format, rustfmt).
   - `PreToolUse` matching `Edit|Write`: block edits to protected paths (lockfiles, generated code, `.env*`) by exiting with the blocking status and a message.
   - `Stop`: run the fast test or lint command and report failures.
3. Keep hook commands fast (under a few seconds) and deterministic; scripts live in `.claude/hooks/`.
4. Document them in the README so humans know they exist.

## Checks
- Hooks never print or store secrets, and never make network calls without the user's agreement.
- Each hook was tested once by triggering its event.
