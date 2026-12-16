---
name: design-system-tokens
description: Defines a design token system (color roles, type scale, spacing, radii, shadows, motion) and wires it into CSS variables or Tailwind so every page stays consistent. Use at the start of any UI project or when styles drift.
---

# Design system tokens

## Steps
1. Create `src/styles/tokens.css` (or the Tailwind theme) with **roles**, not raw values:
   - Color: `--bg`, `--surface`, `--surface-2`, `--text`, `--text-muted`, `--border`, `--accent`, `--accent-contrast`, `--danger`, `--success`, `--focus`.
   - Type: a modular scale (for example 1.25 ratio: 12, 14, 16, 20, 25, 31, 39, 49 px) as `--step--1 … --step-5`, with fluid `clamp()` for display sizes.
   - Space: 4-based scale `--space-1 … --space-10` (4, 8, 12, 16, 24, 32, 48, 64, 96, 128).
   - Radius, shadow (2–3 elevations), border widths, z-index layers.
   - Motion: `--dur-fast: 120ms`, `--dur: 220ms`, `--dur-slow: 420ms`, and easing curves `--ease-out: cubic-bezier(.2,.8,.2,1)`, `--ease-in-out: cubic-bezier(.65,0,.35,1)`.
2. Define dark (and other) themes by swapping role values under `[data-theme="dark"]` or `prefers-color-scheme`.
3. Use only tokens in components. Lint for raw hex values and pixel font sizes outside the tokens file.
4. Document the tokens in `docs/design-system.md` with a swatch/type specimen page if the app has a dev route.

## Checks
- Text/background pairs meet WCAG contrast (4.5:1 body, 3:1 large text and UI).
- Changing `--accent` restyles the whole product.
- No component defines its own grey.

## Avoid
- Naming tokens by value (`--blue-500` used directly in components); keep palettes behind roles.
