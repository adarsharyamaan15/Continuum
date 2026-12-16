---
name: parallel-subagent-research
description: Splits a large investigation across parallel subagents (each with a narrow question and a clear return format), then merges their findings into one answer. Use for exploring big codebases, comparing libraries or researching several topics at once when subagents are available.
---

# Parallel subagent research

## When it helps
Several independent questions (where is X implemented, how do A, B and C differ, which files touch Y) that would each need many reads. One question with one obvious place to look does not need subagents.

## Steps
1. Write the questions down first, each answerable on its own. Merge overlapping ones.
2. If the Task/Agent tool is available, start one subagent per question in the same turn. Give each:
   - the exact question and the folders or sources to search,
   - what to return (file:line references, a table, under 300 words),
   - what not to do (no edits, no installs).
3. While they run, do any work that doesn't depend on them.
4. Merge: resolve contradictions by checking the cited lines yourself; drop claims without evidence.
5. Report one answer with the evidence, and note what stayed unknown.

## If subagents aren't available
Run the same questions one after another, keeping notes in a scratch file so earlier findings aren't lost.

## Avoid
- Vague prompts ("look into the auth system"); subagents editing the same files; trusting a summary over the code.
