---
name: email-design
description: Designs and codes HTML emails that render in Gmail, Outlook and Apple Mail: table layouts, inline styles, dark mode, accessible text and plain-text versions. Use for newsletters, receipts and transactional emails.
---

# Email design

## Steps
1. Use a proven framework (MJML or React Email) or table-based HTML with inline CSS; max width 600–640 px.
2. Structure: preheader text, logo, headline, short body, one primary button (bulletproof button: padded link inside a table cell), footer with address and unsubscribe.
3. Typography: system fonts or web fonts with safe fallbacks; 16 px body minimum.
4. Images: hosted, with width/height and alt text; the email must make sense with images off.
5. Dark mode: test colors with `prefers-color-scheme` where supported; avoid transparent PNG logos that disappear on dark backgrounds.
6. Always ship a plain-text version.

## Checks
- Renders in Gmail (web, mobile), Apple Mail and Outlook (Windows) or a testing service.
- Links work, unsubscribe is present, total size under ~100 KB to avoid Gmail clipping.
