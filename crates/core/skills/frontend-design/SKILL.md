---
name: frontend-design
description: Design and build polished, distinctive web interfaces: layout, type, color, spacing and states. Use when creating or restyling pages and components.
---

# Frontend design

## Before you start
- Read the request and any brand notes, copy or design files in the project (`inputs/`, `docs/`).
- Decide the page's single main job and the one action you want people to take.

## Steps
1. Pick a type scale (for example 14/16/20/28/40 px) and at most two typefaces. Use system fonts unless the project ships its own.
2. Pick a palette: one background, one surface, one text color, one accent, and states (hover, focus, error, success). Check contrast is at least 4.5:1 for body text.
3. Lay out on a spacing scale (4/8/12/16/24/32/48/64). Align to a grid; keep line length around 60–75 characters.
4. Build mobile first, then add breakpoints where the layout actually breaks.
5. Give every interactive element hover, focus-visible, active and disabled states.
6. Add motion only where it explains a change; respect `prefers-reduced-motion`.
7. Use real copy (or the copywriter's) instead of lorem ipsum wherever possible.

## Checks
- The page reads well at 360 px, 768 px and 1440 px wide.
- Keyboard-only use works and focus is always visible.
- Images have useful `alt` text and explicit sizes, so the layout doesn't jump.
- Nothing overflows its container; long words and URLs wrap.

## Avoid
- Generic template looks: center-everything layouts, stock gradients, emoji as icons.
- More than one primary button per view.
- Fixed pixel heights on text containers.
