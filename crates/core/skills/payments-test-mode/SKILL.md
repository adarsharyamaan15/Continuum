---
name: payments-test-mode
description: Integrate payments (for example Stripe Checkout) in test mode only, with webhooks verified. Use when an app needs to take payments.
---

# Payments in test mode

## Rules
- Build and test with the provider's **test mode** and test keys only. Never use or ask for real card numbers or live keys.
- Keys come from environment variables; `.env` stays out of git.

## Build
1. Prefer hosted checkout (for example Stripe Checkout) over handling card fields yourself.
2. Create the checkout session on the server with prices defined server-side.
3. Fulfil orders from a **verified webhook** (check the signature), not from the success redirect.
4. Make fulfilment idempotent (the same event may arrive twice).
5. Show clear success, cancel and failure pages.

## Test
Use the provider's published test cards and its CLI or dashboard to send test webhooks. Document how to switch to live keys, which is the user's step.
