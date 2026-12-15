---
name: performance
description: Measure and improve speed: load time, rendering, bundle size, queries and memory. Use when something feels slow or before launch.
---

# Performance

## Measure first
- Web: page weight, number of requests, largest images, JavaScript bundle size, time to first render. Use the browser's performance tools or Lighthouse when available.
- Backend: slow endpoints, query count per request, N+1 queries, missing indexes.
- Record the numbers before you change anything.

## Common fixes
- Images: right size, modern formats (WebP/AVIF), `loading="lazy"` below the fold, explicit width/height.
- JavaScript: remove unused libraries, split large routes, defer non-critical scripts.
- CSS: remove unused rules; avoid layout thrash in animations (animate `transform` and `opacity`).
- Data: add indexes for frequent filters, batch queries, cache what's read often and changes rarely.
- 3D: compress models, limit draw calls, cap pixel ratio at 2, pause rendering when hidden.

## Report
Before and after numbers for each change, and anything left that needs a real device to verify.
