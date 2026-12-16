---
name: api-client-from-openapi
description: Generates and wires typed API clients from OpenAPI or JSON Schema specs (openapi-typescript, openapi-generator, oapi-codegen), with auth, retries, error types and tests. Use when integrating with an API that publishes a spec.
---

# API client from OpenAPI

## Steps
1. Get the spec (URL or file) and pin its version in the repo (`specs/api.yaml`).
2. Generate types or a client with the project's language tool, for example `npx openapi-typescript specs/api.yaml -o src/api/schema.ts` plus a small typed fetch wrapper (`openapi-fetch`), or `oapi-codegen` for Go.
3. Wrap it: base URL from config, auth header from environment variables, timeouts, retries with backoff for idempotent calls, typed errors.
4. Add a script to regenerate (`npm run gen:api`) and note it in the README.
5. Test with recorded responses or a mock server; never against production with real data.

## Checks
- No secrets in code; keys come from env vars documented in `.env.example`.
