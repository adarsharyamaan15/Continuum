---
name: logging
description: Add useful, structured logs and avoid logging secrets. Use when adding services, background jobs or hard-to-debug flows.
---

# Logging

## Rules
- Log events, not noise: start/finish of jobs, external calls, failures, and decisions that change outcomes.
- Use levels: error (needs action), warn (unexpected but handled), info (milestones), debug (details, off by default).
- Structured logs (key=value or JSON) with a request or job id to follow one flow.
- Never log passwords, tokens, keys, full card numbers or personal data; redact them.
- Keep the logging setup in one place so the format can change.
