---
name: caching-strategy
description: Designs caching that speeds things up without serving wrong data: HTTP cache headers and CDNs, application caches (Redis, in-memory), cache keys, invalidation and stampede protection. Use when endpoints or pages are slow or expensive.
---

# Caching strategy

## Steps
1. Find what's expensive and how fresh it must be (seconds, minutes, until changed).
2. Layers, from cheapest:
   - HTTP: `Cache-Control` (`public, max-age` for static, `s-maxage` + `stale-while-revalidate` for CDN), `ETag` for revalidation.
   - Application: Redis or in-memory LRU for computed results with TTLs.
   - Database: materialized views or summary tables for heavy reports.
3. Keys include everything that changes the result (user, locale, filters, version).
4. Invalidate on write (delete or bump a version key); prefer short TTLs plus invalidation to clever logic.
5. Prevent stampedes: request coalescing or locks; serve stale while refreshing.

## Checks
- Personal data is never cached in shared caches; hit rate and latency measured before/after.
