---
name: creative-coding-canvas
description: Makes generative and interactive art for the web with Canvas 2D, p5.js or WebGL: particles, noise fields, flow fields, audio-reactive visuals and pointer interaction. Use for creative heroes, backgrounds and experiments.
---

# Creative coding

## Steps
1. Choose: Canvas 2D for particles and drawings; p5.js for sketches and teaching; WebGL/OGL for thousands of particles or shaders.
2. Structure: `setup()` (size to the container, handle DPR up to 2) and `draw(t)` on requestAnimationFrame with delta time.
3. Classic systems:
   - Flow field: Perlin/simplex noise angle per grid cell; particles follow and leave trails (draw with low-alpha clears).
   - Particle text/logo: sample points from text drawn offscreen, animate particles to them, scatter on pointer.
   - Audio-reactive: Web Audio `AnalyserNode` frequency bins mapped to size or color (only after a user gesture).
4. Seeded randomness for reproducible compositions; expose a few parameters in a small debug panel during development.
5. Pause when hidden or off-screen; fall back to a still frame with reduced motion.

## Checks
- Stable frame rate with the particle count you chose on a mid laptop.
- Pointer and touch both work; nothing blocks page scroll.
