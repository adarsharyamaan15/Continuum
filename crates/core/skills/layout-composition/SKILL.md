---
name: layout-composition
description: Composes page layouts with grids, rhythm and whitespace: 12-column and editorial grids, bento grids, asymmetry, alignment and responsive reflow. Use when a page feels cluttered, flat or template-like.
---

# Layout and composition

## Steps
1. Choose the grid: 12 columns with 24–32 px gutters for apps and marketing; an editorial grid (asymmetric columns, wide margins) for storytelling; a bento grid for feature overviews.
2. Use CSS Grid for page structure (`grid-template-columns: repeat(12, minmax(0,1fr))`) and named areas for complex sections; Flexbox for rows of items.
3. Establish vertical rhythm with the spacing scale: sections 96–160 px apart on desktop, 64–96 px on mobile; related items closer than unrelated ones.
4. Create one focal point per section through size, contrast or isolation. Let images break the grid deliberately (bleed to the edge, overlap a section).
5. Reflow, don't just shrink: reorder with `grid-template-areas`, stack columns, and switch horizontal galleries to swipe on phones.
6. Use container queries (`@container`) for components that live in different widths.

## Checks
- Edges align: text, images and buttons share grid lines.
- Nothing touches the viewport edge on phones unless it's a deliberate bleed.
- Above the fold there is one headline, one supporting line and one action.

## Avoid
- Everything centered, equal-weight cards in endless rows, borders used where spacing would do.
