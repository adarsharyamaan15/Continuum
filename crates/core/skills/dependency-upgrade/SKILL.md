---
name: dependency-upgrade
description: Upgrade dependencies safely: one group at a time, read the changelogs, run the tests. Use for outdated or vulnerable packages.
---

# Dependency upgrade

## Steps
1. List outdated and vulnerable dependencies with the ecosystem's tool (`npm outdated`, `npm audit`, `cargo outdated`, `pip list --outdated`).
2. Upgrade in small groups: patch and minor first, then each major separately.
3. Read the changelog or migration guide for every major upgrade and apply the required code changes.
4. Commit the lockfile with the change.
5. Run build and tests after each group.

## Report
What was upgraded, breaking changes handled, and anything left behind with the reason.
