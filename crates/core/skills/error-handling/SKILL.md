---
name: error-handling
description: Handle failures deliberately: validate input, report clear errors, retry what's safe and never swallow exceptions. Use when writing or reviewing code paths that can fail.
---

# Error handling

## Rules
- Validate input where it enters the system and return errors that say what to fix.
- Catch errors only where you can do something useful: retry, fall back, add context, or show a message.
- Never swallow errors silently; at minimum log them with context.
- Retry only operations that are safe to repeat, with a limit and backoff.
- Show users plain messages ("Couldn't save. Check your connection and try again."), not stack traces.
- Clean up resources (files, connections, timers) on every path.

## Check
Write a test for at least one failure path per changed function.
