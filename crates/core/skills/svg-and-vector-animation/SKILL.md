---
name: svg-and-vector-animation
description: Animates SVG and vector graphics: path drawing, morphing, icon animation, Lottie playback and interactive Rive state machines. Use for logos, icons, illustrations and lightweight animated graphics.
---

# SVG and vector animation

## Steps
1. Optimize SVGs with SVGO; keep `viewBox`, remove fixed width/height, give meaningful `title` or mark decorative ones `aria-hidden`.
2. Line drawing: set `stroke-dasharray` and `stroke-dashoffset` to the path length (`path.getTotalLength()`) and animate the offset to 0.
3. Icon state changes (menu ↔ close, play ↔ pause): animate transforms of separate paths, or morph with GSAP MorphSVG (free) when shapes differ.
4. Lottie for designer-made timeline animations exported from After Effects: use `lottie-web` or the dotLottie player, lazy-load, pause off-screen.
5. Rive for interactive animations with state machines (hover, press, progress): load the `.riv` with the Rive runtime and drive inputs from UI state.
6. Prefer CSS animations for simple loops (spinners, pulses).

## Checks
- Files are small (most icons under 2 KB, Lottie under ~100 KB).
- Animations stop or simplify with reduced motion.

## Avoid
- Animated GIFs for UI; huge Lottie files with embedded raster images.
