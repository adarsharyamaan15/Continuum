---
name: tailwind-design-craft
description: Builds refined interfaces with Tailwind CSS: theme tokens, consistent spacing, typography plugin, dark mode, container queries, component extraction and avoiding class soup. Use in Tailwind projects to reach a polished, consistent look.
---

# Tailwind design craft

## Steps
1. Put tokens in the theme (Tailwind v4: `@theme { --color-accent: oklch(...); --font-display: ...; }` in CSS; v3: `tailwind.config`). Use semantic names (`bg-surface`, `text-muted`, `bg-accent`).
2. Use one spacing rhythm (`gap-4/6/8`, `py-24`) and the type scale; avoid arbitrary values unless they become tokens.
3. Typography for content: `@tailwindcss/typography` (`prose`) with customized colors.
4. Dark mode with the `dark:` variant tied to a class or the system setting; define both themes in tokens.
5. Responsive: mobile first; use `@container` queries for reusable components.
6. Extract repeated patterns into components (React/Svelte/Vue) instead of `@apply` everywhere; keep class order consistent (prettier-plugin-tailwindcss).
7. States: `hover:`, `focus-visible:ring-2 ring-[--color-focus]`, `disabled:opacity-50`, `aria-[expanded=true]:`, `data-[state=open]:`.

## Checks
- No raw hex colors in markup; every color comes from the theme.
- Focus is visible on every interactive element.
