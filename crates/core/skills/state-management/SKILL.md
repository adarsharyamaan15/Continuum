---
name: state-management
description: Chooses and implements state management: local state, URL state, server-cache libraries (TanStack Query, SWR), lightweight stores (Zustand, Jotai) or reducers, keeping each kind of state in its right place. Use when app state gets tangled or props drill deeply.
---

# State management

## Decide where each piece of state lives
- **Server data** (lists, records): a server-cache library (TanStack Query/SWR) or framework loaders, not a global store.
- **URL state** (filters, tabs, pagination): query params, so links and back button work.
- **Form state:** the form library (react-hook-form) until submit.
- **UI state** shared across distant components (theme, sidebar, current workspace): a small store (Zustand/Jotai) or context split by concern.
- **Local state:** `useState`/`useReducer` in the component.

## Steps
1. Inventory the app's state and classify it as above.
2. Move server data out of global stores into the query cache with keys and invalidation.
3. Replace prop drilling with colocated state or a focused store.
4. Keep derived data computed, not stored.

## Checks
- Refreshing the page or sharing a URL restores what the user expects.
