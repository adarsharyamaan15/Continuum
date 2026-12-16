---
name: motion-design-principles
description: Applies motion design principles to UI: purpose, timing, easing curves, choreography, physics and reduced-motion fallbacks. Use before adding any animation, or when motion feels cheap, slow or distracting.
---

# Motion design principles

## Rules
- **Purpose:** every animation explains a change (where something came from, what changed, what to look at). Decoration is the exception, used once.
- **Timing:** micro-interactions 100–200 ms; panels and modals 200–300 ms; page and hero choreography 400–900 ms total. Exits faster than entrances.
- **Easing:** ease-out for things entering (`cubic-bezier(.2,.8,.2,1)`), ease-in for leaving, ease-in-out for moving between states. Springs (stiffness ~300, damping ~30) for drag and direct manipulation. Never linear except for continuous loops and progress.
- **Choreography:** stagger related items 30–60 ms apart; animate in reading order; move along one axis at a time.
- **Distance:** small translations (8–24 px) plus opacity read as polish; large flying movements read as gimmicks.
- **Performance:** animate only `transform` and `opacity` (and `filter` sparingly).
- **Accessibility:** wrap non-essential motion in `@media (prefers-reduced-motion: no-preference)`; offer fades instead of movement when reduced.

## Steps
1. List the states that change and decide which ones deserve motion.
2. Put durations and easings in tokens (see `design-system-tokens`).
3. Prototype the key sequence and watch it at 0.25× speed to fix jank and order.
4. Test with reduced motion turned on.

## Avoid
- Animating layout properties (`top`, `width`, `height`), bounce on everything, motion that blocks input.
