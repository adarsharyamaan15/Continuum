---
name: threat-modeling
description: Runs a lightweight threat model: data flows and trust boundaries, STRIDE threats per component, likelihood and impact, and concrete mitigations ranked for the team. Use before launching features that handle accounts, payments, files or personal data.
---

# Threat modeling

## Steps
1. Draw the data flow: users, clients, services, databases, third parties; mark trust boundaries.
2. For each component and flow, ask STRIDE: Spoofing, Tampering, Repudiation, Information disclosure, Denial of service, Elevation of privilege.
3. Rate each threat by likelihood and impact (low/medium/high).
4. Mitigations: authn/authz checks, input validation, encryption, rate limits, audit logs, least privilege, safe defaults.
5. Write `docs/threat-model.md` with the diagram, the table and owners for each mitigation.

## Checks
- High-risk items have a mitigation or an explicit acceptance by the user.
