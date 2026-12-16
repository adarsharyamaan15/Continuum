---
name: view-transitions
description: Adds smooth page and state transitions with the View Transitions API (same-document and cross-document), shared-element morphs and framework integration (Next.js, Astro, SvelteKit). Use for route changes, gallery-to-detail morphs and theme switches.
---

# View transitions

## Steps
1. Same-document (SPA) state change:
   ```js
   if (!document.startViewTransition) update(); else document.startViewTransition(() => update());
   ```
2. Shared element: give the element the same `view-transition-name` (unique per page) in both states, for example the card image and the detail hero.
3. Customize with CSS: `::view-transition-old(root)`, `::view-transition-new(root)` and per-name pseudo-elements; keep durations 250–400 ms.
4. Cross-document (MPA, Astro, plain sites): add `@view-transition { navigation: auto; }` to both pages' CSS.
5. Frameworks: Astro `<ClientRouter />`; SvelteKit `onNavigate` + `startViewTransition`; Next.js via the React/Next view transition support of the installed version (check the project's version docs) or a router event wrapper.
6. Reduced motion: disable or shorten transitions under `prefers-reduced-motion: reduce`.

## Checks
- Without support, navigation still works instantly.
- Names are unique on the page at transition time.

## Avoid
- Transitions longer than 500 ms on navigation; morphing text blocks of different lengths.
