---
name: dependency-audit
description: Audits project dependencies for vulnerabilities, outdated and unused packages and license problems (npm audit, pip-audit, cargo audit, govulncheck, depcheck) and proposes safe upgrades. Use before releases or when asked about dependency health.
---

# Dependency audit

## Steps
1. Vulnerabilities: `npm audit --omit=dev` (or pnpm/yarn equivalents), `pip-audit`, `cargo audit`, `govulncheck ./...` where installed.
2. Outdated: `npm outdated`, `pip list --outdated`, `cargo outdated`.
3. Unused: `npx depcheck` or `knip` for JS; check imports for Python.
4. Licenses: list licenses of direct dependencies; flag GPL/AGPL in proprietary apps and unknown licenses.
5. Prioritize: exploitable vulns in runtime deps first, then majors with breaking changes (read changelogs).
6. Upgrade in small groups, running tests after each.

## Report
A table: package, current, recommended, reason (vuln id / outdated / unused / license), risk of upgrade.
