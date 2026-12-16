---
name: component-library-shadcn
description: Builds accessible app UIs with shadcn/ui and Radix primitives: installing components, theming with CSS variables, composing dialogs, menus, forms and data tables. Use for React and Next.js dashboards and apps.
---

# Component library (shadcn/ui)

## Steps
1. Initialize with the shadcn CLI in the project (`npx shadcn@latest init`) and add components as needed (`npx shadcn@latest add button dialog dropdown-menu form table`). Components are copied into the project, so you own and can edit them.
2. Theme through the CSS variables it creates (`--background`, `--foreground`, `--primary`, `--radius`, …); align them with the project's tokens.
3. Forms: `react-hook-form` + `zod` schemas with the Form components; show field errors under inputs.
4. Data tables: TanStack Table with sorting, filtering, pagination and empty states.
5. Overlays: Dialog for decisions, Sheet for side panels, Popover for small forms, Toast/Sonner for feedback.
6. Keep Radix accessibility: don't remove focus traps, labels or `aria-*` the primitives provide.

## Checks
- Keyboard: every menu, dialog and combobox works without a mouse.
- The app doesn't look like the default demo: custom radius, colors, type and density.
