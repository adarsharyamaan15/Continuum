---
name: webhooks-integration
description: Sends and receives webhooks reliably: signature verification, idempotency keys, retries with backoff, ordering, replay protection and local testing with tunnels or CLIs. Use for payments, Git hosts, Slack and any service-to-service events.
---

# Webhooks

## Receiving
1. Verify signatures with the provider's secret and the raw request body; reject old timestamps (replay protection).
2. Respond 2xx quickly; process in a background job.
3. Store event ids and ignore duplicates (idempotency).
4. Don't rely on order; fetch the current object state from the API when it matters.
5. Test locally with the provider's CLI (for example `stripe listen` in test mode) or a tunnel the user sets up.

## Sending
1. Sign payloads (HMAC with a per-subscriber secret, timestamp included).
2. Retry with exponential backoff for hours; disable endpoints that keep failing and notify their owner.
3. Version event schemas; include an event id and type.

## Checks
- Secrets come from environment variables; test mode only during development.
