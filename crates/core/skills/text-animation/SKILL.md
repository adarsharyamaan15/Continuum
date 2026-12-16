---
name: text-animation
description: Animates typography: split-text line, word and character reveals, kinetic type, marquees, scramble and counter effects, accessible and performant. Use for hero headlines, section titles and tickers.
---

# Text animation

## Steps
1. Split text for animation with GSAP SplitText (free) or a small splitter that wraps words in spans; keep the original text in an `aria-label` on the parent and mark spans `aria-hidden="true"`.
2. Line reveal: wrap each line in an `overflow: hidden` mask and animate the inner line from `yPercent: 100` to 0, stagger 0.08 s, `power4.out`, 0.9 s.
3. Word fade-up for sublines: `y: 12, opacity: 0`, stagger 0.03 s.
4. Marquee: duplicate the content, animate `translateX(-50%)` linearly in an infinite loop; pause on hover; use CSS only where possible.
5. Number counters: animate from 0 to the value once in view, using `tabular-nums` so width doesn't jump.
6. Scramble/decode effects only for short labels, under 600 ms.
7. Re-split on resize (debounced) when splitting by lines.

## Checks
- Screen readers read the sentence once, normally.
- Text is visible if JavaScript fails or reduced motion is on.

## Avoid
- Character-by-character animation on long paragraphs; animating `letter-spacing` continuously.
