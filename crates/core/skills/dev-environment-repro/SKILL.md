---
name: dev-environment-repro
description: Makes a project's development environment reproducible: pinned tool versions (.nvmrc, .python-version, rust-toolchain, mise), lockfiles, setup scripts, .env.example and a one-command bootstrap. Use when setup is fragile or 'works on my machine'.
---

# Reproducible dev environment

## Steps
1. Detect required tools and versions from manifests and CI.
2. Pin them: `.nvmrc`/`.node-version`, `.python-version`, `rust-toolchain.toml`, or a `mise.toml`/`.tool-versions`.
3. Commit lockfiles; use `npm ci`/`pnpm i --frozen-lockfile`/`uv sync` in scripts.
4. Add `scripts/setup.sh` (idempotent) and a `make dev` or `npm run dev` that starts everything.
5. Add `.env.example` with every variable and safe defaults; never commit real secrets.
6. Optional: a devcontainer or Docker Compose for services (database, cache).
7. Document the steps in the README and test them from a clean clone.

## Checks
- A fresh clone to running app takes one documented command plus installing the pinned tools.
