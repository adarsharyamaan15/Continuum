---
name: typography-system
description: Chooses and implements typography: font pairing, a fluid modular scale, line length, leading, loading strategy and responsive headings. Use when setting up a site's type or when text looks off.
---

# Typography system

## Steps
1. Pick at most two families: a display face with character and a highly readable text face (or one variable family). Check the license allows web use; prefer self-hosted WOFF2 or system stacks.
2. Set a fluid scale with `clamp()`: body 16–18 px, small 14 px, display up to 8–12vw for heroes.
3. Leading: 1.5–1.7 for body, 1.05–1.2 for large display; letter-spacing slightly negative (-0.01 to -0.03em) on big headings, positive on all-caps labels.
4. Measure: 60–75 characters per line for body (`max-width: 65ch`).
5. Load fonts without layout shift: `font-display: swap`, preload the 1–2 critical files, set `size-adjust`/fallback metrics or use a matched system fallback.
6. Use real typographic details: proper quotes and dashes, `font-variant-numeric: tabular-nums` for tables, `text-wrap: balance` for headings and `text-wrap: pretty` for paragraphs where supported.

## Checks
- Hierarchy is clear with type alone (no color needed).
- Headings never orphan a single word on desktop.
- CLS from fonts is near zero.

## Avoid
- More than three weights per family, centered long paragraphs, light grey body text below contrast.
