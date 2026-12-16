---
name: nextjs-app-router
description: Builds Next.js apps with the App Router: server and client components, data fetching and caching, server actions, route handlers, metadata, loading and error boundaries, and deployment-ready configuration. Use in Next.js projects.
---

# Next.js App Router

## Steps
1. Check the installed Next.js version (`package.json`) and follow that version's docs for caching defaults; they changed between major versions.
2. Default to server components; add `"use client"` only for interactivity (state, effects, browser APIs) and keep client components small leaves.
3. Fetch data in server components or route handlers; parallelize with `Promise.all`; set caching/revalidation explicitly per fetch or route.
4. Mutations with server actions (validate input with zod, check auth inside the action, `revalidatePath`/`revalidateTag` after).
5. Add `loading.tsx`, `error.tsx` and `not-found.tsx` per route segment; `generateMetadata` for SEO.
6. Images with `next/image` (sizes set), fonts with `next/font`.
7. Environment variables: server-only by default; `NEXT_PUBLIC_` only for values safe in the browser.

## Checks
- `next build` passes with no type errors; no secrets in client bundles.
