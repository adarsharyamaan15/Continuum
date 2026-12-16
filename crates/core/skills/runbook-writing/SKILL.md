---
name: runbook-writing
description: Writes operational runbooks: when to use it, symptoms, diagnosis commands, step-by-step remediation, rollback, escalation and verification, usable at 3 a.m. Use for deploys, incidents, restores and recurring maintenance.
---

# Runbook writing

## Template
```
# <Runbook name>
When to use: symptoms / alert names
Impact: who is affected
Diagnose: exact commands and what normal vs bad output looks like
Fix: numbered steps with commands
Rollback: how to undo
Verify: how to confirm recovery
Escalate: who and when
Last tested: date
```

## Steps
1. Write from a real incident or procedure; copy commands from actual use.
2. Make every step copy-pasteable and safe to re-run.
3. Test it with someone else following it.

## Avoid
- Steps that depend on tribal knowledge; secrets inside the runbook.
