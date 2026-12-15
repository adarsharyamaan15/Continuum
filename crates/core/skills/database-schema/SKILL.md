---
name: database-schema
description: Design database tables, keys, indexes and constraints that fit the app's queries. Use when adding data models.
---

# Database schema

## Steps
1. List the entities and how they relate (one-to-many, many-to-many).
2. Give each table a primary key; use foreign keys with clear `ON DELETE` behavior.
3. Add `NOT NULL`, `UNIQUE` and `CHECK` constraints for rules that must always hold.
4. Add `created_at` / `updated_at` timestamps (UTC).
5. Index columns used in frequent filters, joins and sorts; don't index everything.
6. Store money as integer cents (or a decimal type), never floats.
7. Keep personal data minimal and note which columns hold it.
8. Write the schema as migrations (see the migrations skill), plus seed data for development.

## Deliver
A short table-by-table description, the migration files, and example queries for the main screens.
