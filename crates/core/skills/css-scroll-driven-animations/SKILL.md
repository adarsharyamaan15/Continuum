---
name: css-scroll-driven-animations
description: Builds scroll-linked effects in pure CSS with scroll-driven animations (animation-timeline: scroll() and view()), with progressive enhancement and fallbacks. Use for reveals, progress bars and parallax without JavaScript.
---

# CSS scroll-driven animations

## Steps
1. Reading progress bar:
   ```css
   @keyframes grow { from { transform: scaleX(0) } to { transform: scaleX(1) } }
   .progress { transform-origin: 0 50%; animation: grow linear both; animation-timeline: scroll(root); }
   ```
2. Reveal as an element enters the viewport:
   ```css
   @keyframes reveal { from { opacity: 0; transform: translateY(24px) } to { opacity: 1; transform: none } }
   .reveal { animation: reveal linear both; animation-timeline: view(); animation-range: entry 10% cover 30%; }
   ```
3. Parallax: animate `translate` on an image with `animation-timeline: view()` over `cover 0% cover 100%`.
4. Progressive enhancement: wrap in `@supports (animation-timeline: view())` and keep content fully visible without it; add a JS (IntersectionObserver) fallback only if the effect matters.
5. Respect `prefers-reduced-motion`.

## Checks
- Works in current Chromium-based browsers; degrades to static content elsewhere.
- Only `transform`/`opacity` animate.

## Avoid
- Hiding content (`opacity: 0`) by default outside the `@supports` block.
