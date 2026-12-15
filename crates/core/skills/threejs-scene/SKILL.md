---
name: threejs-scene
description: Build fast, accessible Three.js scenes: camera, lighting, models, controls, fallbacks and performance. Use for 3D heroes, product viewers and WebGL sites.
---

# Three.js scene

## Build
1. One renderer, one scene, one camera; size from the container, and update on resize.
2. Cap `renderer.setPixelRatio(Math.min(devicePixelRatio, 2))`.
3. Light simply: hemisphere plus one directional light; use `MeshStandardMaterial` with sensible roughness and metalness.
4. Load models as compressed glTF/GLB; keep them small (under a few MB) and reuse geometry and materials.
5. Controls: drag or orbit with limits, plus buttons or keys for people who can't drag.
6. Pause the animation loop when the tab is hidden or the canvas is off-screen.

## Fallbacks
- Show a still image when WebGL isn't available or loading fails.
- With `prefers-reduced-motion`, start still and let people opt in to motion.

## Check
Steady frame rate on a laptop, no console errors, and the still image and the 3D view match.
