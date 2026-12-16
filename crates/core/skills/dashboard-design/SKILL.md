---
name: dashboard-design
description: Designs data-dense dashboards and admin UIs: information hierarchy, KPI tiles, tables, filters, charts, density modes and empty and loading states. Use for internal tools, analytics and SaaS admin screens.
---

# Dashboard design

## Steps
1. List the 3–5 questions the dashboard must answer; each gets a place on the first screen.
2. Layout: top bar with filters and date range; KPI row (value, change, sparkline); main chart; detailed table below.
3. KPI tiles: big number with units, delta with direction and period, tabular figures.
4. Charts: one message per chart; line for trends, bar for comparison, avoid pie charts with more than 3 slices; label axes and units.
5. Tables: sticky header, right-aligned numbers, sortable columns, row actions on hover, pagination or virtualization for large data.
6. States: skeletons while loading, helpful empty states with an action, clear errors with retry.
7. Density: comfortable by default, compact option for power users.

## Checks
- The most important number is readable from across a room.
- Filters show what's applied and can be cleared in one click.
