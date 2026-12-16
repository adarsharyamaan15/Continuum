---
name: web-vitals-optimization
description: Improves Core Web Vitals (LCP, INP, CLS) and load performance: image and font strategy, critical CSS, script loading, caching headers and measuring in the field and lab. Use when pages are slow or Lighthouse scores are low.
---

# Web vitals optimization

## Targets
LCP ≤ 2.5 s, INP ≤ 200 ms, CLS ≤ 0.1 at the 75th percentile.

## Steps
1. Measure: Lighthouse (lab), and field data from the `web-vitals` library or the hosting analytics.
2. LCP: preload the hero image, serve AVIF/WebP at the right size (`srcset`/`sizes`), avoid client-side rendering of above-the-fold content, reduce server response time (caching, CDN).
3. CLS: set width/height or aspect-ratio on media, reserve space for ads/embeds, font fallback metrics.
4. INP: break up long tasks (`scheduler.yield()`/`setTimeout` chunking), defer non-critical JS, reduce hydration cost, move work off the main thread.
5. Scripts: `defer`/`async`, load third parties after interaction or idle, remove unused ones.
6. Caching: long `Cache-Control` for hashed assets, compression (brotli).

## Checks
- Re-run Lighthouse on mobile settings; report before/after.
