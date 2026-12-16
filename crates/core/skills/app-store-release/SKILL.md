---
name: app-store-release
description: Prepares mobile apps for App Store and Google Play: version and build numbers, icons and screenshots, privacy details, review guidelines pitfalls, signing and staged rollouts, without submitting anything on the user's behalf. Use before a mobile release.
---

# App store release preparation

## Steps
1. Versioning: bump version and build numbers consistently on both platforms.
2. Assets: app icons for all sizes, screenshots for required device sizes, short and long descriptions, keywords.
3. Privacy: list data collected and why (App Store privacy labels, Play Data safety); privacy policy URL.
4. Review pitfalls: working demo account for reviewers, no placeholder content, in-app purchases use platform billing where required, permissions requested with clear reasons.
5. Signing and builds: let the user handle certificates and keys; document the steps.
6. Rollout: TestFlight / internal testing first, then staged rollout.
7. Prepare everything; submission is done by the user.

## Checks
- A release checklist in `docs/release-mobile.md` is complete.
