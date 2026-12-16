---
name: react-three-fiber-scenes
description: Builds 3D scenes in React with React Three Fiber and drei: loading glTF models, lighting, camera rigs, scroll-linked 3D, postprocessing and performance budgets. Use for 3D product showcases, interactive heroes and portfolios.
---

# React Three Fiber scenes

## Steps
1. Install `three @react-three/fiber @react-three/drei` (and `@react-three/postprocessing` if needed).
2. Scene shell: `<Canvas dpr={[1, 2]} camera={{ position: [0, 0, 5], fov: 35 }}>` with `<Suspense fallback={null}>` around models.
3. Models: optimize glTF with `gltf-transform` or `gltfjsx --transform` (Draco/Meshopt, resized textures); load with `useGLTF` and preload.
4. Lighting: `<Environment preset="studio" />` plus one key light; soft `ContactShadows` under products.
5. Interaction: `OrbitControls` with limits for product viewers, or `PresentationControls` for gentle drag; scroll-linked camera with `ScrollControls` + `useScroll`.
6. Motion in `useFrame((state, delta) => ...)` using delta, not fixed steps; never set React state every frame.
7. Performance: `frameloop="demand"` for static scenes, `<AdaptiveDpr />`, instance repeated meshes, keep draw calls low.
8. Provide a poster image fallback and a loading state with progress (`useProgress`).

## Checks
- First frame under 3 s on broadband; model under ~2–5 MB.
- Works with keyboard (focusable controls) and has a text description of what the scene shows.
