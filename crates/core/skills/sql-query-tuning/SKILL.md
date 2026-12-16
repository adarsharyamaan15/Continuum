---
name: sql-query-tuning
description: Diagnoses and speeds up slow SQL: reads EXPLAIN (ANALYZE) plans, adds or fixes indexes, rewrites queries, removes N+1 patterns and verifies with timings on realistic data. Use for slow endpoints or reports backed by Postgres, MySQL or SQLite.
---

# SQL query tuning

## Steps
1. Capture the slow query with real parameters (ORM logging or `pg_stat_statements`).
2. Run `EXPLAIN (ANALYZE, BUFFERS)` (Postgres), `EXPLAIN ANALYZE` (MySQL 8) or `EXPLAIN QUERY PLAN` (SQLite).
3. Look for sequential scans on large tables, row estimate mismatches, sorts spilling to disk and nested loops over many rows.
4. Fix in order: add a matching index (column order = equality columns, then range, then sort), rewrite the query (avoid functions on indexed columns, `SELECT *`, OR chains), batch N+1 queries into one, paginate with keyset instead of large OFFSET.
5. Re-run EXPLAIN and time it; check write overhead of new indexes.
6. Put index changes in a migration.

## Avoid
- Indexes on every column; testing on tiny local data only.
