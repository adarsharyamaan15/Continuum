---
name: webgl-shader-effects
description: Creates WebGL and GLSL shader effects for the web: animated gradients, noise, image distortion on hover, displacement transitions and particles, with Three.js or OGL and graceful fallbacks. Use for a site's signature visual moment.
---

# WebGL shader effects

## Steps
1. Choose the lightest tool: a single full-screen plane with a fragment shader (OGL or raw WebGL) for gradients and distortions; Three.js / React Three Fiber for 3D scenes.
2. Common effects:
   - Animated gradient: blend 3–4 brand colors with `snoise(uv * scale + time * speed)`.
   - Image hover distortion: sample the texture with uv offset by `noise * strength * hover`, ease `hover` 0→1 on pointer enter.
   - Displacement transition: mix two textures by a displacement map threshold animated from 0 to 1.
   - Grain: add `fract(sin(dot(uv, vec2(12.9898,78.233))) * 43758.5453)` noise at low opacity.
3. Drive uniforms (`uTime`, `uMouse`, `uProgress`, `uResolution`) from JS; animate them with GSAP for timing control.
4. Cap `devicePixelRatio` at 2, pause rendering when the canvas is off-screen (IntersectionObserver) or the tab is hidden.
5. Fallback: a static image or CSS gradient when WebGL is unavailable or reduced motion is on.

## Checks
- 60 fps on a mid laptop, no frame drops while scrolling.
- The canvas resizes correctly and doesn't block scroll or text selection.

## Avoid
- Multiple WebGL contexts on one page; uncompressed 4K textures; effects that make text unreadable.
