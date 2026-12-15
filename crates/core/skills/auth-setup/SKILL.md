---
name: auth-setup
description: Add sign-up, sign-in and sessions safely, preferably with a proven library or provider. Use when an app needs user accounts.
---

# Auth setup

## Choose
- Prefer the framework's established auth library or a hosted provider over hand-rolled auth.
- If passwords are stored: hash with Argon2id or bcrypt, never plain or fast hashes.

## Build
- Server-side checks on every protected route and API.
- Sessions in `HttpOnly`, `Secure`, `SameSite=Lax` cookies, or short-lived tokens with refresh.
- Rate-limit sign-in and password reset; give the same message for unknown email and wrong password.
- Email verification and password reset links expire and are single-use.
- Log sign-ins and failures without logging secrets.

## Test
Sign-up, sign-in, sign-out, wrong password, expired session, and a signed-out user hitting a protected page. Use test accounts only.
