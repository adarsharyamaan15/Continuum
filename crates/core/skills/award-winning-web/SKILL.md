---
name: award-winning-web
description: Applies the craft patterns behind award-winning websites (bold typography, scroll storytelling, page transitions, WebGL moments, micro-interactions) and checks a build against what award juries score: design, usability, creativity and content. Use when a site should feel premium, editorial or experimental.
---

# Award-winning web craft

Awards juries (Awwwards, CSSDA, FWA) score **design, usability, creativity and content**, with design weighing most, and give separate developer awards for clean, fast, accessible builds. A site wins by doing a few things exceptionally, not by stacking effects.

## The pattern library
Pick 2–4 that serve the content:
- **Typographic hero:** oversized display type (8–20vw), tight leading, a line that reveals word by word.
- **Scroll storytelling:** pinned sections where content changes as you scroll; progress shown.
- **Horizontal sections:** a gallery or timeline that scrolls sideways inside a vertical page.
- **Smooth scroll:** inertia scrolling (Lenis) tied to scroll-linked animation.
- **Page transitions:** a shared element or a wipe between routes (View Transitions or a transition layer).
- **WebGL moment:** one shader or 3D scene (image distortion on hover, a hero object, particles).
- **Micro-interactions:** magnetic buttons, a custom cursor that reacts to links, hover image previews.
- **Texture and depth:** film grain, subtle noise, layered parallax, soft shadows.
- **Marquee and kinetic type:** a looping ticker of words or logos.
- **Preloader:** a short, branded intro only when assets really need loading.
- **Bento or editorial grids:** asymmetric layouts with deliberate whitespace.

## Steps
1. Start from `design-references` and the content: what is the one story the page tells?
2. Choose the signature moment and design everything else to support it.
3. Build the static layout first and make it beautiful without motion.
4. Add motion in layers: entrances, then scroll-linked effects, then hover details (see `motion-design-principles`, `gsap-scroll-animations`).
5. Run `animation-performance` and `accessibility-audit` before calling it done.

## Jury-style self-check (score 1–10 each)
- Design: hierarchy, type, color, consistency, polish at every width.
- Usability: navigation is obvious, content readable, works on phones, fast.
- Creativity: one idea you haven't seen ten times this month.
- Content: real copy and imagery that earns the design.
- Developer: semantic HTML, 60 fps, Lighthouse performance and accessibility at 90+, works with `prefers-reduced-motion`.

## Avoid
- Scroll-jacking that fights the trackpad or hides content until animations finish.
- Effects on every element; long preloaders; motion without a reduced-motion fallback.
