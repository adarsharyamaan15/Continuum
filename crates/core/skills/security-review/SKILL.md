---
name: security-review
description: Find and fix security problems: injection, auth, secrets, unsafe input and dependencies. Use for anything that handles user input, files, auth or money.
---

# Security review

## Check
- **Input:** every external input (HTTP, files, CLI args, env) is validated; lengths are bounded.
- **Injection:** SQL uses parameters; shell commands never build strings from input; HTML output is escaped; no `eval` of input.
- **Paths:** user-supplied paths are normalized and confined to the intended folder; `..` and symlinks are handled.
- **Auth:** every sensitive route checks identity and permission on the server, not just in the UI.
- **Secrets:** no keys, tokens or passwords in code, logs, URLs or commits; they come from the environment and `.env` is git-ignored.
- **Sessions/cookies:** `HttpOnly`, `Secure`, `SameSite`; CSRF protection for cookie auth.
- **Dependencies:** no abandoned or typo-squatted packages; lockfile committed.
- **Errors:** responses don't leak stack traces or internal details.

## Rules
- Never use real credentials or real payment details to test.
- Report anything you couldn't verify.

## Output
Findings ranked by risk, each with impact, how to exploit it in one sentence, and the fix.
