---
name: codebase-deep-map
description: Builds a map of an unfamiliar or large codebase: entry points, module boundaries, data flow, key types, build and test commands and hotspots, written to CODEMAP.md for every agent to reuse. Use when starting work in a repository you haven't seen.
---

# Codebase map

## Steps
1. Read the manifest files (`package.json`, `Cargo.toml`, `pyproject.toml`, `go.mod`), README and CI config to learn the commands.
2. List top-level folders and what each owns; find entry points (main, routes, handlers, CLI commands).
3. Trace one real request or user action end to end and note each file it passes through.
4. Identify core types/models and where they are persisted.
5. Note conventions: error handling, logging, testing style, naming.
6. Find hotspots: largest files, most-changed files (`git log --format= --name-only | sort | uniq -c | sort -rn | head`), TODO/FIXME clusters.
7. Write `CODEMAP.md` (under ~200 lines): commands, module table, the traced flow, conventions, hotspots, and gotchas.

## Checks
- Every claim has a path; commands were actually run or marked untested.

## Avoid
- Describing every file; guessing behavior from names alone.
