---
name: responsive-check
description: Check and fix how a page behaves across phone, tablet and desktop widths. Use after building or changing a layout.
---

# Responsive check

## Steps
1. List the pages and components that changed.
2. Check each at 360, 390, 768, 1024, 1280 and 1920 px wide, and in landscape on phones.
3. Look for: horizontal scrolling, text overflowing boxes, tap targets under 44 px, images stretching, fixed elements covering content, menus that can't be reached.
4. Fix with fluid units (`%`, `rem`, `clamp()`), `min-width: 0` on flex children, `flex-wrap`, `overflow-wrap: anywhere` for long strings, and `max-width: 100%` on media.
5. Make the navigation usable on small screens (a menu button that opens and closes, with focus handled).
6. Re-check every width after fixing.

## Report
List each width checked, what broke, and what you changed. Say plainly if you couldn't view it in a browser.
