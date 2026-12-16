---
name: rate-limiting-and-abuse
description: Protects APIs and forms from abuse: rate limits (token bucket, sliding window), per-user and per-IP keys, bot protection, sensible 429 responses and monitoring. Use for public endpoints, auth routes and expensive operations.
---

# Rate limiting and abuse protection

## Steps
1. List endpoints by risk: login, sign-up, password reset, search, AI calls, uploads, webhooks.
2. Choose limits per risk (for example login 5/minute per account and 20/minute per IP).
3. Implement with a shared store (Redis) using token bucket or sliding window; libraries exist for most frameworks.
4. Respond with 429 and `Retry-After`; tell the user what to do.
5. Add bot friction where needed (honeypot fields, email verification, CAPTCHA provider chosen by the user).
6. Log and alert on spikes.

## Checks
- Limits don't block normal use; tests cover the limit boundary.
