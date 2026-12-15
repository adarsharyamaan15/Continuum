---
name: ci-setup
description: Set up continuous integration that installs, lints, tests and builds on every push. Use when a project has no CI or a broken one.
---

# CI setup

## Steps
1. Find the project's real commands for install, lint, test and build (package scripts, Makefile, cargo, etc.).
2. Write a workflow (GitHub Actions by default: `.github/workflows/ci.yml`) that runs on push and pull request.
3. Pin action versions, cache dependencies, and use the same runtime versions as the project.
4. Fail on lint and test errors; keep the job under ten minutes if possible.
5. Never put secrets in the workflow file; reference repository secrets by name and document which ones are needed.

## Deliver
The workflow file and a note on what it checks. Don't push or open pull requests unless the user asks.
