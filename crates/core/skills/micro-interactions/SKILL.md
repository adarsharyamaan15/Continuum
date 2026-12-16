---
name: micro-interactions
description: Designs and builds micro-interactions: hover and press feedback, magnetic buttons, custom cursors, toggles, toasts, loading and success states, with tasteful timing. Use when an interface feels static or unresponsive.
---

# Micro-interactions

## Patterns
- **Press feedback:** `scale(.97)` on active, 100 ms.
- **Hover lift:** cards rise 2–4 px with a softer shadow, 180 ms ease-out.
- **Magnetic button:** the button follows the pointer within ~12 px using `pointermove` and a spring or `gsap.quickTo`, returning on leave.
- **Custom cursor:** a small dot following the pointer that grows over links and shows a label over media; hide it on touch devices (`(pointer: coarse)`) and never hide the system cursor for text inputs.
- **Hover media preview:** an image follows the pointer over a list of projects.
- **Toggle and checkbox:** animate the thumb and color together, 150 ms.
- **Async button:** idle → spinner → check mark; keep the width fixed.
- **Toasts:** slide 8 px + fade, auto-dismiss in 4–6 s, pause on hover.

## Steps
1. List every interactive element and its states (rest, hover, focus-visible, active, disabled, loading, success, error).
2. Implement states with tokens for duration and easing.
3. Make keyboard focus at least as clear as hover.

## Checks
- Feedback appears within 100 ms of input.
- Pointer effects are disabled for touch and reduced motion.
