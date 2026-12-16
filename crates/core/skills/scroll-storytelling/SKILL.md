---
name: scroll-storytelling
description: Plans and builds scroll-driven narratives: chaptered sections, pinned scenes, progress indicators, horizontal galleries and data reveals that keep users oriented. Use for product stories, case studies, reports and editorial pages.
---

# Scroll storytelling

## Steps
1. Write the story as 4–8 chapters, each with one message and one visual change. Sketch it as a storyboard in `docs/storyboard.md`.
2. Pick a technique per chapter: reveal, pinned scene with scrubbed steps, horizontal gallery, sticky media with changing text (scrollytelling), or a data chart that draws in.
3. Build sections with semantic headings so the page reads top to bottom without motion.
4. Implement with CSS scroll-driven animations for simple effects and GSAP ScrollTrigger for pinning and scrubbing.
5. Show orientation: chapter progress, a mini table of contents, or a progress bar.
6. Make pinned sections short (100–250% of viewport height each) and allow skipping.

## Checks
- A keyboard user can tab through every chapter's content.
- Total scroll length isn't padded: every screen of scrolling shows something new.
- Mobile gets a simplified, non-pinned version if pinning feels heavy.

## Avoid
- Text that only appears mid-animation; hijacked scroll speed.
