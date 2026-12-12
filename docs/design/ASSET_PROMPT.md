# Prompt for the full-screen command-center design

Paste everything between the lines into the image model. Save results into `apps/desktop/src/assets/command-center/` at exactly the listed paths and rebuild Continuum. The one exception is the review mockup (item 0): save it as `docs/design/mockup.webp`, outside the app, so it isn't bundled. Any file you skip falls back to a CSS placeholder, so you can deliver in batches (suggested order: the mockup, then batches A–E). Layout reference: [COMMAND_CENTER.md](COMMAND_CENTER.md).

---

You are the art director and pixel artist for "Continuum", a macOS app where one person directs several AI agents at once. Design its main screen as ONE continuous full-screen scene, not a dashboard of separate panels: a cozy command center on a wooden desk at dusk, under a huge synthwave sky, with glowing retro computer screens. Every interface element must look like a physical object in this world (a CRT screen, a console on the desk, a bookshelf, a filing cabinet, a sign at the top) and share one light source: the setting sun behind the desk, plus soft neon glow from the screens.

THE APP DRAWS SOME THINGS, YOU DRAW THE REST
The app renders the live parts (agent screens, the big main display, the console, text, buttons) on top of your art, using the frame and button skins you design. So:
- Draw the world (sky, skyline, circuits, desk, props) as full-canvas layers WITHOUT any monitors, screens, keyboards or consoles in them.
- Draw the screen bezels, console body, panels and buttons as separate skins.
- Keep every zone below free of busy detail so text on top stays readable.

CANVAS AND ZONES
All full-canvas layers are 3840×2160 (16:9). The app places its elements at these exact pixel rectangles (x, y, width, height); your scene must be composed around them:
- Top bar (HUD): 0, 0, 3840×151. Keep the sky calm here; leave the left 84 px clear (window buttons).
- Left agent screens: 96, 227, 922×1145 (one to six small monitors stack here).
- Main display: 1094, 194, 1651×1210 (the big central screen).
- Right agent screens: 2822, 227, 922×1145.
- Console on the desk: 1190, 1469, 1459×626.
- Bookshelf prop (opens Projects): 0, 1253, 346×691. Must be drawn exactly here.
- Filing cabinet prop (opens Access): 3494, 1253, 346×691. Must be drawn exactly here.
- Desk lamp (glow loop sits on it): 384, 1166, 192×194.
- Mug (steam loop sits on it): 3245, 1361, 77×130.
- The desk's top edge runs across the whole width at y = 1426; the desk fills everything below it.
- Drawers slide over 0, 151, 1152×2009 (left) and 2688, 151, 1152×2009 (right).

STYLE
- Crisp pixel art with a 1990s game feel: hard edges, limited palette, no blur, no photographic noise, no gradients that turn to mush when scaled. Visible pixels at roughly 4 px per art pixel on the 3840×2160 canvas.
- Synthwave dusk palette: indigo #120a26, violet #2d1650, magenta #8c2f7a, coral #ff7a59, gold #ffb36b / #ffd36b; neon pink #ff6bd6, purple #b56bff, cyan #5ad6d0; desk wood #2a1810, #3b2419, #5a3a2a, #7a5038; screen bezels charcoal #1c1f25 / #2e323a; screen glass #0b0f14.
- Agent colours: Codex is blue #5aa9e6, Claude is warm orange #e0895a. Interface accent (labels, highlights) is warm cream #ded3af and amber #ffd27a.
- Entirely original. No real logos, brand marks, trademarks, people or existing game characters. No readable words or letters anywhere in the art; use abstract glyphs.
- Mood: calm, focused, a little playful. Small, gentle motion; nothing flashes.

DELIVERABLES (exact paths and sizes)

0. mockup.webp: 3840×2160. A single composed preview of the whole screen with everything in place (layers, skins, two agent screens on each side, the main display, the console), for review only.

Batch A, world layers (full canvas 3840×2160 unless stated):
1. stage/backdrop.webp: opaque sky only. Indigo at the top through violet and magenta to coral and gold near the horizon (around y = 1300); a large striped setting sun centred behind the main display (its top half visible above the desk line); a small moon upper left; tiny stars in the top third. Below y = 1426 just a dark warm tone.
2. stage/clouds.webp: 3840×640, transparent, tileable left-to-right (edges join seamlessly). Sparse violet and dusty-pink pixel clouds.
3. stage/skyline.webp: transparent. Distant mountains and a few blocky towers between y ≈ 900 and y = 1426, dark violet with thin sunset rims; lowest behind the main display.
4. stage/circuits.webp: transparent. Thin neon circuit traces (1–2 art pixels, right-angle turns, node dots) in pink, purple and a little cyan, mostly on the left and right thirds above the desk, almost nothing behind the main display.
5. stage/desk.webp: transparent above y = 1426. The long wooden desk seen slightly from above, edge highlight on top. Props only at the sides: the bookshelf exactly in its zone (two shelves of colourful book spines, a plant on top), the filing cabinet exactly in its zone (two drawers with brass handles), the desk lamp in its zone, the mug in its zone, a few cables and small gadgets near the far edges. The area under the console and screens stays plain wood.

Batch B, interface skins (PNG, transparent outside the shape). Each is a 9-slice: the border of the stated thickness stays sharp, the centre stretches, so draw corners and edges with no detail that must stretch, and keep the centre a flat fill.
6. ui/hud.png: 600×96, border 24. A slim dark-glass sign bar with a thin neon underline.
7. ui/main-display.png: 800×560, border 48. A big CRT monitor bezel in charcoal with rounded corners, a subtle top highlight, a tiny power LED bottom-right; centre filled with screen glass #0b0f14 at 95% opacity.
8. ui/console.png: 800×360, border 48. A retro terminal/console body sitting on the desk, charcoal with small vents and screws in the corners; centre a slightly darker plate.
9. ui/drawer.png: 480×800, border 32. A dark-violet panel like a sliding hardware drawer, with a metal edge and small rivets.
10. ui/card.png: 240×160, border 16. A small inset glass card for messages and list items.
11. ui/button.png: 96×48, border 12. A chunky pixel key/button, dark violet with a lighter top edge.
12. ui/button-primary.png: 96×48, border 12. The same button in warm cream #ded3af with amber edge (START).
13. ui/input.png: 240×96, border 12. A recessed screen-glass input well.
14. monitor/frame.png: 360×260, border 24. A smaller charcoal monitor bezel for agent screens; fully transparent centre.
15. monitor/stand.png: 120×60. Monitor neck and foot.
16. monitor/add-slot.webp: 160×100. A dim empty screen with a glowing pixel "+".

Batch C, icons (32×32 PNG, transparent, 2-colour pixel style with a cream highlight):
17. icons/projects.png (books), icons/access.png (key), icons/roles.png (badge or star), icons/files.png (paper), icons/folder.png (folder), icons/start.png (play triangle), icons/close.png (x), icons/add.png (plus), icons/agents.png (two small robot heads).

Batch D, agents and screen animations. Every animation is ONE horizontal strip of equal-width frames, left to right, no gaps; frames are 160×100 unless stated; loops are seamless; content sits on dark screen glass #0b0f14:
18. agents/codex.webp: 96×96, transparent. "Codex": a friendly compact robot, square visor face, blue lights, small antenna.
19. agents/claude.webp: 96×96, transparent. "Claude": a warm orange sparkle/star-burst spirit with a calm two-dot face.
20. agents/codex-idle.webp (8 frames): the robot bobs 2 px and blinks once; faint blue stars drift.
21. agents/claude-idle.webp (8 frames): the sparkle turns its rays one step per frame and pulses softly; faint orange motes.
22. activity/build.webp (8): abstract code bars typing in line by line, a block caret, a glowing bracket glyph.
23. activity/operate.webp (8): a server rack with blinking green and amber LEDs and a gauge needle sweeping.
24. activity/review.webp (8): a magnifier slides down a list; rows get green ticks, one gets a red cross.
25. activity/research.webp (8): a radar sweep lighting up dots.
26. activity/plan.webp (8): cards slide across a three-column board.
27. activity/write.webp (8): a pixel pen writes wavy lines across a page.
28. activity/data.webp (8): six bars rise and settle; a trend line draws across.
29. activity/design.webp (8): colour swatches; a cursor drags a shape that changes colour.
30. activity/general.webp (8): three dots hop over a progress bar that fills and resets.
31. status/waiting.webp (2 frames, 320×100): an amber hourglass, second frame dimmer.
32. status/done.webp (6 frames, 960×100): a green tick draws itself with a few sparkles; last frame holds.
33. status/failed.webp (6 frames, 960×100): a brief glitch (sliced rows, red/cyan fringes) ending on a calm red X glyph.

Batch E, ambient loops (tiny, transparent, seamless):
34. ambient/stars.webp: 4 frames × 960×270 (3840×270 strip). A few stars twinkle (brightness changes only) for the top of the sky.
35. ambient/circuit-pulse.webp: 6 frames × 320×180. A small bright pulse travels along a short trace segment.
36. ambient/lamp.webp: 4 frames × 160×160. The lamp's warm glow breathing slightly.
37. ambient/steam.webp: 6 frames × 64×96. Two thin wisps of steam rising from the mug.

Rules for the whole set: consistent light direction (sun behind, from the centre), consistent pixel scale, consistent palette, no text, nothing copied. Sprite sheets under 120 KB each, full-canvas layers under 600 KB each (WebP). If you can't hit an exact size, keep the exact aspect ratio at a whole-number multiple and keep frames equal width.

---

Fonts aren't part of this prompt: pick pixel fonts you may bundle (for example under the SIL Open Font License) and save them as `fonts/display.woff2` and `fonts/body.woff2` in the same folder.
