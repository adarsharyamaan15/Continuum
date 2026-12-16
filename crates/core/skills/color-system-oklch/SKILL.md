---
name: color-system-oklch
description: Builds accessible color palettes in OKLCH with consistent lightness steps, semantic roles, dark mode and contrast checks. Use when picking brand colors, building themes or fixing low-contrast UI.
---

# Color system (OKLCH)

OKLCH keeps perceived lightness consistent across hues, so palettes look even and contrast is predictable.

## Steps
1. Start from the brand hue (or pick one that fits the brief). Generate a 10–12 step ramp by varying L (0.98 → 0.15) with chroma highest in the middle steps.
2. Build neutrals with very low chroma tinted toward the brand hue (C 0.005–0.02) instead of pure grey.
3. Map ramps to roles (`--bg`, `--surface`, `--text`, `--accent`, states) for light and dark themes. In dark mode, lower chroma and avoid pure black backgrounds.
4. Write colors as `oklch(L C H)` with a hex fallback where older browsers matter.
5. Check every text/background pair: 4.5:1 for body, 3:1 for large text and UI. Fix by moving L, not by guessing.
6. Add one accent for actions and up to two supporting colors; status colors (danger, warning, success, info) get their own ramps.

## Checks
- Focus rings are visible on every surface.
- Charts use a palette that stays distinguishable for color-blind users (vary lightness too).
- The same role looks right in both themes.

## Avoid
- Saturated colors on large areas, accent color for body text, meaning carried by color alone.
