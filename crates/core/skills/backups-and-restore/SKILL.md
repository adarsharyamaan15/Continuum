---
name: backups-and-restore
description: Sets up backups that actually restore: database dumps or snapshots, retention, encryption, off-site copies and a tested restore runbook. Use for any project with data worth keeping.
---

# Backups and restore

## Steps
1. Decide RPO (how much data loss is acceptable) and RTO (how fast to recover).
2. Databases: scheduled logical dumps (`pg_dump -Fc`, `sqlite3 .backup`) or provider snapshots plus point-in-time recovery where available.
3. Files: object storage versioning or periodic sync to a second location.
4. Retention (daily 7, weekly 4, monthly 12 as a starting point), encryption at rest.
5. Write `docs/runbook-restore.md` and test a restore into a scratch environment; record how long it took.
6. Alert when a backup job fails.

## Checks
- A restore was actually performed and verified, not just a backup created.
