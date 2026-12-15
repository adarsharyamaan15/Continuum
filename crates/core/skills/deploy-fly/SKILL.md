---
name: deploy-fly
description: Prepare and document deploying a server app or container to Fly.io. Use when the user wants a backend online.
---

# Deploy to Fly.io

## Prepare
- The app must listen on `0.0.0.0` and read its port from `PORT`.
- Provide a Dockerfile (see the docker skill) or use Fly's detection.
- Add a health check endpoint.
- List secrets in `.env.example`; they're set with `fly secrets set`, never committed.

## Deploy
- Needs the user's Fly account: install `flyctl`, `fly auth login`, `fly launch` (creates `fly.toml`), then `fly deploy`.
- Never log in, create apps, or deploy without the user's go-ahead.

## After
Check the health endpoint on the deployed URL and write the steps into the README.
