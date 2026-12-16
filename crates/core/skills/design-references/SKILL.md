---
name: design-references
description: Finds and studies current award-winning and best-in-class websites and apps (Awwwards, CSS Design Awards, The FWA, Godly, Siteinspire, Land-book, Mobbin and more) to set a visual direction before designing. Use when starting a site, landing page or app UI, or when a design looks generic.
---

# Design references

Great interfaces start from a clear reference board, not a blank page. Study patterns; never copy a site's code, images, copy or brand.

## Where to look
| Need | Gallery | What it's good for |
|---|---|---|
| Award-level web craft | awwwards.com (Sites of the Day, Developer Award), cssdesignawards.com, thefwa.com | Motion, WebGL, art direction, the current bar for "wow" |
| Curated modern sites | godly.website, siteinspire.com, httpster.net, bestwebsite.gallery | Clean, current layouts and type |
| Landing pages | land-book.com, lapa.ninja, onepagelove.com, saaslandingpage.com | Section patterns, hero styles, pricing, CTAs |
| Real app screens and flows | mobbin.com, refero.design, collectui.com | Onboarding, settings, tables, empty states |
| Type and color | typewolf.com, fontsinuse.com, coolors.co, realtimecolors.com | Pairings and palettes seen in real work |
| Effects and how they're made | tympanus.net/codrops, codepen.io, shadertoy.com | Demos with source for hover, scroll and shader effects |

## Steps
1. Write the brief in one line: audience, the page's main job, three adjectives for the feel (for example "calm, premium, technical").
2. If you can browse, pick 5–8 references across at least two galleries that match the adjectives. If you can't browse, choose from the patterns in `award-winning-web` and say so.
3. For each reference note only transferable decisions: grid, type scale and pairing, color roles, density, imagery style, motion style, one signature interaction.
4. Write `docs/design-direction.md`: the brief, the reference list with links and the decisions taken from each, and what you will deliberately do differently.
5. Turn the decisions into tokens (see `design-system-tokens`) before building pages.

## Checks
- Every borrowed idea is a pattern (layout, rhythm, motion feel), not an asset.
- The direction fits the audience and content, not just what's trending.
- There is one signature moment, not ten competing effects.

## Avoid
- Copying markup, CSS, images, illustrations, fonts you don't have a license for, or text.
- References from Dribbble/Behance alone: many are concepts that were never shipped.
