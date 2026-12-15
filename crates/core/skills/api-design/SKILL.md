---
name: api-design
description: Design clear, consistent HTTP APIs: resources, methods, status codes, errors, pagination and versioning. Use when adding or changing endpoints.
---

# API design

## Principles
- Resources are nouns (`/orders/{id}`), methods are verbs (GET read, POST create, PUT/PATCH update, DELETE remove).
- Use standard status codes: 200, 201 (with `Location`), 204, 400 (bad input), 401 (not signed in), 403 (not allowed), 404, 409 (conflict), 422 (validation), 429, 500.
- One error shape everywhere, for example `{ "error": { "code": "invalid_email", "message": "…", "field": "email" } }`.
- Validate input at the edge; reject unknown fields if the framework allows.
- Paginate lists (`limit` + `cursor`), and cap `limit`.
- Use ISO 8601 times in UTC and string IDs.
- Make retried POSTs safe with idempotency keys when they create things.

## Deliver
- The endpoint list with request and response examples.
- An OpenAPI description when the stack supports it.
- Tests for success, validation errors and permission errors.
