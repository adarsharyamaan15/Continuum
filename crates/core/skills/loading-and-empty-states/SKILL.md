---
name: loading-and-empty-states
description: Designs loading, empty, error and success states: skeletons, optimistic updates, progress, first-run empty states and recoverable errors. Use for any app screen that loads data or can be empty.
---

# Loading, empty and error states

## Steps
1. For each screen list: first run (no data yet), loading, partial, error, success, and offline.
2. Loading: skeletons that match the final layout for waits under ~2 s; progress with steps for longer operations; never a blank screen.
3. Optimistic updates for quick actions (likes, toggles) with rollback and a toast on failure.
4. Empty states: explain what will appear here, offer the first action, optionally show an example.
5. Errors: say what happened in plain words, what the user can do, and offer retry; keep the user's input.
6. Success: confirm briefly and show the result in place.

## Checks
- No layout jump when content replaces skeletons.
- Errors never show stack traces or raw codes to end users.
