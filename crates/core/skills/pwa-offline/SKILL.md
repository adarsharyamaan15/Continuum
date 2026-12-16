---
name: pwa-offline
description: Turns a web app into an installable Progressive Web App with a web manifest, icons, a service worker caching strategy (Workbox or framework plugins), offline fallbacks and update prompts. Use when users need install or offline support.
---

# PWA and offline

## Steps
1. Add `manifest.webmanifest`: name, short_name, start_url, display `standalone`, theme/background colors, icons (192, 512 and maskable).
2. Service worker via the framework plugin (vite-plugin-pwa, next-pwa equivalents) or Workbox:
   - Precache the app shell.
   - Runtime caching: stale-while-revalidate for static assets, network-first for API data, cache-first for images with limits.
3. Offline page and offline-aware UI (show when offline, queue actions if needed).
4. Update flow: detect a new service worker and offer "Reload to update".
5. Serve over HTTPS (localhost is fine for development).

## Checks
- Lighthouse PWA checks pass; the app opens offline after one visit; no stale data shown as current.
