---
name: i18n
description: Prepare an app for several languages: extract strings, format dates and numbers, and support right-to-left. Use when adding languages.
---

# Internationalization

## Steps
1. Move user-facing strings out of code into message files keyed by meaning (`checkout.pay_button`), using the framework's i18n library.
2. Use plural and gender-aware messages (ICU format) instead of string concatenation.
3. Format dates, times, numbers and currency with `Intl` (or the platform's equivalent) and the user's locale.
4. Leave room for text that's 30–40% longer than English.
5. Support right-to-left languages with logical CSS properties (`margin-inline-start`).
6. Set `lang` on the page and let the user switch language.

## Check
Switch to a long language (German) and a right-to-left one (Arabic) and look for clipped or mirrored-wrong UI.
