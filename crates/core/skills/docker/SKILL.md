---
name: docker
description: Containerize an app with a small, secure Dockerfile and a compose file for local development. Use when the app needs to run the same everywhere.
---

# Docker

## Dockerfile
- Start from an official slim base image pinned to a version.
- Use multi-stage builds: build in one stage, copy only what runs into the final one.
- Copy dependency manifests first and install, then copy the source (better caching).
- Run as a non-root user.
- Add a `.dockerignore` (node_modules, .git, build output, .env).
- Expose the port and set a `HEALTHCHECK` when there's an endpoint for it.

## Compose (local development)
- One service per process (app, database, cache), named volumes for data, env from `.env` (never committed).

## Check
`docker build` succeeds and `docker compose up` starts the app; say so if Docker isn't available here.
