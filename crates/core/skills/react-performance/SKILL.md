---
name: react-performance
description: Speeds up React apps: finds slow renders with the Profiler, fixes unnecessary re-renders, splits bundles, virtualizes long lists, and uses transitions, memoization and server rendering where they actually help. Use when a React UI feels sluggish or bundles are large.
---

# React performance

## Steps
1. Measure with React DevTools Profiler and the browser Performance panel; find components that render often or slowly.
2. Re-renders: lift state down to where it's used, split contexts by update frequency, pass stable props; use `memo`/`useMemo`/`useCallback` only where the profiler shows a win (the React Compiler may handle this if enabled).
3. Long lists: virtualize with TanStack Virtual or react-window.
4. Expensive updates: `useTransition`/`useDeferredValue` to keep input responsive.
5. Bundles: analyze (`vite-bundle-visualizer`, `@next/bundle-analyzer`), lazy-load routes and heavy components with `lazy()`/dynamic import, replace heavy libraries.
6. Data: cache and dedupe requests (TanStack Query, framework loaders), avoid waterfalls by fetching in parallel or on the server.

## Checks
- Before/after numbers (render time, bundle KB, INP).
