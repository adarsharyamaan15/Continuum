---
name: secrets-management
description: Handles secrets correctly: environment variables and .env.example, secret managers, rotation, scanning for leaked keys, and keeping secrets out of code, logs, prompts and client bundles. Use whenever a project needs API keys, tokens or passwords.
---

# Secrets management

## Steps
1. Inventory secrets the app needs; document them in `.env.example` with placeholder values and where to get them.
2. Load from environment variables (or the platform's secret manager); never hard-code.
3. Make sure `.env*` (except the example) is in `.gitignore`.
4. Scan for leaks: `git log -p | rg -i "api[_-]?key|secret|token"` or gitleaks if installed; if something leaked, tell the user to rotate it (rotation is theirs to do).
5. Keep secrets out of logs, error messages, analytics, client bundles and AI prompts.
6. Use least-privilege, test-mode keys during development.

## Never
- Print, copy or upload a real secret; ask the user to enter secrets themselves.
