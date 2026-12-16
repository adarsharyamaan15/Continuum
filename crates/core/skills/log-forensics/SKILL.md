---
name: log-forensics
description: Investigates incidents from logs with shell tools (rg, jq, awk, sort, uniq) to build timelines, find the first error, correlate request ids and quantify impact. Use when debugging production issues from log files.
---

# Log forensics

## Steps
1. Find the time window and identifiers (request id, user id, error message).
2. Narrow fast: `rg -n "ERROR|panic|Exception" app.log | head`, JSON logs with `jq -c 'select(.level=="error")'`.
3. Build a timeline: `rg "req=abc123" *.log | sort` across services.
4. Quantify: `jq -r '.status' access.log | sort | uniq -c | sort -rn`, errors per minute with `awk` bucketing.
5. Find the first occurrence and what changed just before (deploy, config, traffic).
6. Write a short incident note: timeline, cause, impact, fix, follow-ups.

## Checks
- Personal data from logs isn't copied into reports.
