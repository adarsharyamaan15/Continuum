---
name: forms-and-validation
description: Builds forms that are pleasant and safe: schema validation shared by client and server (zod/valibot), accessible labels and errors, good defaults, async validation, and protection against double submits. Use for any form, from sign-up to multi-step wizards.
---

# Forms and validation

## Steps
1. Define one schema (zod/valibot/pydantic) and use it on client and server; the server always re-validates.
2. Accessible markup: `<label for>` on every field, errors linked with `aria-describedby`, `aria-invalid` on invalid fields, focus the first error on submit.
3. Validate on blur and on submit, not on every keystroke for the first time.
4. Good inputs: correct `type`, `inputmode`, `autocomplete` values; sensible defaults; show password toggle.
5. Submit: disable while pending, show progress, keep input on errors, prevent double submits (idempotency key for payments/orders).
6. Multi-step: save progress, allow going back, show steps.

## Checks
- Works with keyboard and screen reader; server rejects invalid data even if the client is bypassed.
