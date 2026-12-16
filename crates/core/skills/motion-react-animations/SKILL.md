---
name: motion-react-animations
description: Animates React interfaces with the Motion library (formerly Framer Motion): enter/exit with AnimatePresence, layout animations, shared elements, gestures, springs and scroll-linked values. Use for React and Next.js UI motion.
---

# Motion for React

Install `npm i motion` and import from `motion/react`.

## Steps
1. Entrances: `<motion.div initial={{ opacity: 0, y: 12 }} animate={{ opacity: 1, y: 0 }} transition={{ duration: .3, ease: [.2,.8,.2,1] }} />`.
2. Exits: wrap conditionally rendered items in `<AnimatePresence>` and give each a stable `key` and an `exit` state.
3. Layout changes: add `layout` to elements whose size or position changes (lists reordering, expanding cards); use `layoutId` for shared-element transitions between views.
4. Lists: stagger children with `variants` (`transition: { staggerChildren: .05 }`).
5. Gestures: `whileHover`, `whileTap={{ scale: .97 }}`, `drag` with `dragConstraints`; prefer springs (`type: "spring", stiffness: 400, damping: 30`) for direct manipulation.
6. Scroll: `useScroll()` + `useTransform()` for progress bars and parallax; `whileInView` with `viewport={{ once: true, amount: .3 }}` for reveals.
7. Wrap the app in `<MotionConfig reducedMotion="user">` so reduced-motion settings are respected.

## Checks
- No layout thrash: animated elements don't change document flow unexpectedly.
- Server components: animated parts are client components (`"use client"`).

## Avoid
- Animating every list item on every render; long springs on small UI; `layout` on large DOM trees.
