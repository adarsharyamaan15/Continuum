---
name: hero-and-first-screen
description: Designs the first screen people see: headline, proof, call to action and a visual that explains the product in seconds, in several proven hero patterns. Use for landing pages, product pages and portfolios.
---

# Hero and first screen

## Pick a pattern
- **Product shot:** headline left, real product UI or 3D object right, one CTA.
- **Typographic:** giant headline, short subline, minimal visual, strong motion on the text.
- **Video/WebGL backdrop:** muted looping video or a shader with readable overlay text.
- **Demo-first:** an interactive widget (try it now) as the hero.
- **Social proof:** headline with logos, rating or a metric right under it.

## Steps
1. Write the headline as the outcome for the visitor (8 words or fewer), a subline with how, and one primary CTA (plus at most one secondary link).
2. Show the real thing: a product screenshot, the dish, the person, the result. Avoid abstract stock art.
3. Keep the hero to the first viewport on desktop (`min-height: min(100svh, 900px)`) and readable on a 360 px phone without zooming.
4. Load fast: the hero image is preloaded, sized and in AVIF/WebP; video has a poster and is under ~2 MB.
5. Add one entrance animation (text reveal or product rise) under 800 ms total.

## Checks
- In 5 seconds a stranger can say what it is, who it's for and what to click.
- LCP under 2.5 s on a mid phone; the CTA is visible without scrolling.
