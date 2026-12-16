---
name: animation-performance
description: Audits and fixes animation performance: 60 fps rendering, compositor-only properties, layout thrashing, paint costs, will-change, requestAnimationFrame and reduced-motion support. Use when motion janks or pages feel heavy.
---

# Animation performance

## Steps
1. Record a Performance profile in Chrome DevTools while the animation runs; look for long tasks, layout (purple) and paint (green) during frames.
2. Animate only `transform` and `opacity`. Replace `top/left/width/height/margin` animations with transforms; use `clip-path` or masks carefully.
3. Batch DOM reads before writes; never read layout (`offsetHeight`, `getBoundingClientRect`) inside a loop that writes styles.
4. Use `requestAnimationFrame` (or GSAP's ticker) for JS animation; throttle pointer handlers to one update per frame.
5. Add `will-change: transform` only to elements about to animate, and remove it after.
6. Reduce paint: avoid animating large `box-shadow`/`filter: blur()`; fake shadows with pseudo-elements whose opacity animates.
7. Pause off-screen work with IntersectionObserver; pause everything when `document.hidden`.
8. Test on a throttled CPU (4× slowdown) and with reduced motion.

## Checks
- Frames stay under 16 ms; no layout shifts caused by animation (CLS stays near 0).
- Interaction to Next Paint stays under 200 ms while animations run.
