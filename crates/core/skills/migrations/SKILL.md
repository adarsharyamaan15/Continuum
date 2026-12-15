---
name: migrations
description: Change a database schema safely with reversible, ordered migrations. Use whenever tables or columns change.
---

# Migrations

## Rules
- Every schema change is a new migration file; never edit one that has already run elsewhere.
- Each migration does one thing and can be rolled back when the tool supports it.
- Adding a NOT NULL column to a table with data: add it nullable, backfill, then add the constraint.
- Renames: add the new column, copy, switch code, drop the old one later.
- Large tables: avoid long locks; add indexes concurrently where the database supports it.
- Test the migration on a copy of realistic data, then run the app's tests.

## Deliver
The migration files, how to run and roll them back, and any manual steps.
