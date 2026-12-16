---
name: spec-driven-development
description: Turns a vague idea into a buildable spec (user stories, acceptance criteria, edge cases, data and API shapes), then into an ordered task plan, before writing code. Use when a request is broad or the user describes a product rather than a change.
---

# Spec-driven development

## Steps
1. Write `docs/spec.md`:
   - Problem and users; what success looks like.
   - User stories ("As a…, I want…, so that…") with acceptance criteria (Given/When/Then).
   - Scope: in, out, later.
   - Edge cases and errors (empty, large, offline, permissions, concurrency).
   - Data model and API sketch.
   - Open questions with the assumption you'll use until answered.
2. Derive a task plan: thin vertical slices that each deliver something usable (UI + API + data for one story).
3. Build slice by slice, checking off acceptance criteria with evidence.

## Checks
- Every acceptance criterion is testable.
- The first slice delivers a working end-to-end path in hours, not days.
