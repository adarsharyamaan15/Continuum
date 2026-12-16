---
name: figma-to-code
description: Turns Figma designs or screenshots into faithful, responsive code: extracting tokens, measuring spacing, building components and checking pixel parity. Use when the user provides a design file, export or screenshot to implement.
---

# Figma or screenshot to code

## Steps
1. Gather inputs: exported frames (PNG) at 1× and 2×, any Figma variables/styles export, fonts and assets in `inputs/`.
2. Extract tokens first: colors, type styles, spacing, radii, shadows. Put them in the token file.
3. Identify components (buttons, cards, nav) and their variants before building pages.
4. Build each component, then compose the page with the grid from the design.
5. Make it responsive where the design only shows one width: decide breakpoints and document the choices.
6. Compare side by side (screenshot your build at the design's width) and fix differences in spacing, type and alignment.

## Checks
- Spacing and font sizes match within 1–2 px at the design width.
- Interactive states exist even if the design didn't show them.
- Assets are exported at the right resolution and format (SVG for icons, AVIF/WebP for photos).
