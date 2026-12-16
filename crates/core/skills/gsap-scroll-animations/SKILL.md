---
name: gsap-scroll-animations
description: Builds scroll-driven and timeline animations with GSAP and ScrollTrigger (pinning, scrubbing, horizontal sections, staggered reveals), optionally with Lenis smooth scrolling, the way award-winning sites do. Use for scroll storytelling and complex timelines.
---

# GSAP scroll animations

GSAP (with all plugins, including ScrollTrigger and SplitText) is free to use. Install with `npm i gsap` and, for smooth scrolling, `npm i lenis`.

## Steps
1. Register plugins once: `gsap.registerPlugin(ScrollTrigger)`.
2. Reveal on scroll:
   ```js
   gsap.from(".reveal", { y: 24, opacity: 0, duration: .8, ease: "power3.out", stagger: .06,
     scrollTrigger: { trigger: ".section", start: "top 75%" } });
   ```
3. Pin and scrub a story section:
   ```js
   const tl = gsap.timeline({ scrollTrigger: { trigger: ".story", start: "top top", end: "+=200%", scrub: 1, pin: true } });
   tl.to(".step-1", { opacity: 0 }).from(".step-2", { opacity: 0, y: 40 });
   ```
4. Horizontal section: pin the wrapper and tween the track's `x` to `-(track.scrollWidth - innerWidth)` with `scrub: 1` and `invalidateOnRefresh: true`.
5. Smooth scroll with Lenis, driven by GSAP's ticker:
   ```js
   const lenis = new Lenis(); lenis.on("scroll", ScrollTrigger.update);
   gsap.ticker.add((t) => lenis.raf(t * 1000)); gsap.ticker.lagSmoothing(0);
   ```
6. In React use `useGSAP()` from `@gsap/react` (or a `gsap.context()` you revert on unmount) so animations clean up.
7. Respect reduced motion with `gsap.matchMedia()`: full animations under `(prefers-reduced-motion: no-preference)`, simple fades otherwise.

## Checks
- `ScrollTrigger.refresh()` runs after fonts and images load; markers off in production.
- No layout shift when pins start; content is readable if JavaScript fails.
- 60 fps on a mid laptop (see `animation-performance`).

## Avoid
- Scrubbing dozens of separate triggers; nesting ScrollTriggers inside timelines; hijacking the scroll wheel.
