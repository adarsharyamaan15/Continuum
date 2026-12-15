# Prompt for the office design (agents as people at desks)

How to use it:
- Paste the **style brief** (between the first pair of lines) into the image model together with the reference image.
- Ask for **one batch at a time** (0, then A to F), pasting the style brief again each time, so the style stays consistent.
- Save the results into `apps/desktop/src/assets/office/` at the listed paths.
- Exact pixel sizes matter less than a clean grid: if the model is off by a few pixels, keep the file and Continuum's import step will slice and snap it.

The reference image shows the *feel* wanted (top-down cozy pixel office, people working at desks). Nothing in it should be copied: not its layout, characters or furniture.

---

STYLE BRIEF (paste with every batch)

You are the pixel artist for "Continuum", a Mac app where one person directs a team of AI agents. Each agent is shown as a person working in a cozy top-down pixel-art office. When the user adds an agent, a new desk is delivered and the new person walks in, sits down and starts working. Use the attached image only as a reference for the general mood: top-down cozy office, chunky pixels, warm wood floors, bookshelves, plants. Do not copy its layout, characters or furniture. Everything must be original.

Camera and scale
- Top-down 3/4 view (looking down at about 45°): floors seen from above, the front faces of walls, furniture and people visible, as in classic top-down pixel RPGs.
- Base grid: 1 tile = 16×16 art pixels. People are about 1 tile wide and 1.5 tiles tall.
- Deliver everything upscaled 8× with nearest-neighbour (1 art pixel = an 8×8 block, so 1 tile = 128×128 px). No smoothing, no anti-aliasing, no blur.

Look
- Crisp pixel art with a dark 1-pixel outline on people and furniture, two to three shades per colour, one light direction (warm daylight from windows at the top-left). Each object has a small soft pixel shadow (one flat dark tone) baked under it.
- Palette:
  - honey wood floor #8a5a3b / #a8714a / #c48a58;
  - cream walls #efe6d2 / #d9ccb0 with walnut trim #5a3a2a;
  - navy-blue carpet #2e3f63 / #3d5280 for the lounge;
  - plant greens #3f8a4a / #63b25f;
  - accents: brass #d9a441, warm amber #ffd27a.
- Agent colours, used only on badges and screen glow: Codex blue #5aa9e6, Claude orange #e0895a.
- Mood: calm, focused, friendly. Small, gentle motion; nothing flashes.

Rules
- Transparent background (PNG with alpha) on every sprite and prop. Only the review mockup has a background.
- Sprite sheets are exact grids of equal cells with no gaps, read left to right, top to bottom. Every frame of an animation is aligned on the same baseline: feet or object bottom at the same y in every frame.
- No text, letters, numbers, logos, brands or real people anywhere. Screens show abstract glyphs and lines only. The app draws all names and labels itself.
- People are diverse and clearly distinct at a glance: skin tone, hair, clothes, one accessory each. They are not "Codex" or "Claude"; any person can be either. The app adds a small coloured badge.

---

BATCHES

**0. Review mockup** (do this first, then iterate on it)
`mockup.png`, 1536×864: one composed view of the whole office at the scale above, with this layout (the app keeps these areas):
- **Top strip:** the back wall with windows, a wall clock and a framed painting, running across the full width (about the top 8% of the height).
- **Left third:** an open-plan work area with 6 desk spots (2 columns × 3 rows), 4 of them with desks and people working at computers.
- **Middle:** a large wall-mounted screen (the app's main display) taking roughly the middle 45% of the width and the top 60% of the height. Its glass is dark and empty; the app draws on it.
- **Right third:** a second work area like the left, with 3 desks in use and 3 empty spots marked by a faint dashed "+" floor decal.
- **Bottom strip** (about the lowest 30%), a walkway across the whole width:
  - on the far left, a tall bookshelf;
  - a small kitchen corner with a coffee machine, water cooler and fridge;
  - in the centre, a reception desk with a computer terminal (the app's input console; keep its top surface plain);
  - a lounge with a navy rug, sofa and plants;
  - on the far right, a filing cabinet;
  - an entrance door in the bottom wall, left of centre.
- Two people walking: one carrying a folder towards another desk, one heading to the coffee machine.

**A. Floors and walls** (tiles 16×16 art, 128×128 px each)
1. `tiles/floors.png`, 8 tiles in one row (1024×128): wood planks A, wood planks B, navy carpet, carpet edge, kitchen checker tile, kitchen tile edge, doormat, plain rug centre.
2. `tiles/walls.png`, 8 columns × 2 rows (1024×256):
   - row 1: back wall plain, back wall with baseboard, wall with window (left half), wall with window (right half), inner corner left, inner corner right, wall top cap, doorway;
   - row 2: side wall left, side wall right, pillar, wall with light switch, wall with poster frame (blank art), wall vent, wall cable tray, blank.

**B. Desks** (each desk spot is 2 tiles wide × 2 tiles tall: 32×32 art, 256×256 px)
3. `desks/desk-facing-up.png`: a wooden desk with a computer monitor facing the camera, a keyboard, a mug and a small plant. An office chair stands in front of it, so the person sits with their back to us.
4. `desks/desk-facing-down.png`: a desk seen from the other side (the monitor's back faces us), with the chair behind it, so the person sits facing us.
5. `desks/screens.png`: the monitor glass for the facing-up desk, 9 frames in a row (cell 16×12 art, 128×96 px, sheet 1152×96):
   - off;
   - idle (dim);
   - working, blue, frames A, B and C (scrolling code lines);
   - working, orange;
   - waiting (amber dot);
   - done (green tick shape);
   - failed (red cross shape).
6. `desks/glow.png`: soft screen-light spill on the face and desk of someone at a facing-down desk, 4 frames (32×32 art cells): blue, blue brighter, orange, orange brighter.
7. `desks/desk-arrives.png`: 6 frames (32×32 art cells, 1536×256). A neat stack of boxes drops in with a little dust puff, the boxes unfold, and the finished desk and chair stand there; the last frame matches item 3.
8. `desks/empty-spot.png`: 2 frames (32×32 art cells). A faint dashed outline on the floor with a "+" made of floor tape, gently pulsing. This is where ADD AGENT puts the next desk.
9. `desks/highlight.png`: 4 frames (32×32 art cells). A warm amber outline around a desk spot, pulsing. It marks the desk that work is being handed to.

**C. People** (12 agents and 1 coordinator; one sheet per person)
Each sheet is 4 columns × 8 rows of 16×24-art cells (cell 128×192 px, sheet 512×1536):
- row 1: walk down, 4 frames;
- row 2: walk left, 4 frames;
- row 3: walk right, 4 frames;
- row 4: walk up, 4 frames;
- row 5: sitting at a desk, typing, back to the camera, 4 frames (no chair or desk drawn; the app layers them);
- row 6: sitting, typing, facing the camera, 4 frames;
- row 7: standing idle with a gentle breathing bob (2 frames) + waving (2 frames);
- row 8: celebrating, arms up (2 frames) + thinking, hand on chin (2 frames).

Files `people/agent-01.png` … `people/agent-12.png`, each a distinct original person:
1. Woman, deep brown skin, curly afro puff, mustard cardigan, round glasses.
2. Man, fair skin, ginger beard, green hoodie, headphones round the neck.
3. Woman, short black bob, navy blazer over a white tee.
4. Man, brown skin, neat side parting, light-blue shirt and sweater vest.
5. Non-binary person, pink undercut, denim jacket.
6. Older man, grey hair and moustache, brown knit cardigan.
7. Woman in a teal hijab, cream blouse, wristwatch.
8. Man, dark skin, short locs, orange bomber jacket.
9. Woman, freckles, long red braid, striped sweater.
10. Man, tan skin, wavy dark hair, beanie and flannel shirt.
11. Woman, silver bob, red turtleneck, small earrings.
12. Young man, light-brown skin, cap worn backwards, beige hoodie.

13. `people/coordinator.png`: a friendly coordinator with a clipboard and lanyard. Same layout, except row 8 is: pointing at a whiteboard (2 frames) + handing over a folder (2 frames).

**D. Little overlays** (16×16 art, 128×128 px, unless stated)
14. `ui/bubbles.png`, 10 small speech bubbles in a row (1280×128):
    - typing dots, 3 frames;
    - thought cloud;
    - tick;
    - exclamation mark (needs you);
    - question mark (handoff?);
    - "zz" (waiting);
    - coffee cup (break);
    - arrow handing to the right.
15. `ui/badges.png`, 2 tiny lanyard ID cards (8×8 art each, 64×64 px): blue (#5aa9e6) and orange (#e0895a). Abstract marks only, no letters.
16. `ui/folder.png`: a small manila folder a person carries during a handoff, 2 frames (gentle swing).
17. `ui/ring.png`, 4 frames (16×8 art cells): an amber selection ring under someone's feet, pulsing.
18. `ui/nameplate.png`: a small dark tag the app writes names on, 24×10 art. It's a 9-slice: keep a 3-pixel border, flat centre.

**E. Props** (transparent; size given in tiles; animated ones as a row of frames)
19. `props/bookshelf.png` 2×3 tiles; `props/bookshelf-small.png` 1×2.
20. `props/plants.png`, 4 plants in a row (1×2 tiles each): tall leafy, snake plant, small round, hanging pot.
21. `props/water-cooler.png` 1×2, 3 frames (bubble rising).
22. `props/coffee-machine.png` 1×1 on a counter top, 4 frames (steam).
23. `props/fridge.png` 1×2; `props/vending.png` 2×2, 2 frames (light blink).
24. `props/counter.png`, 3 tiles in a row: counter left end, counter with sink, counter right end.
25. `props/clock.png` 1×1, 4 frames (hand ticks); `props/painting.png` 2×1, an abstract landscape.
26. `props/whiteboard.png` 3×2 with abstract scribbles and sticky notes; a second variant with a blank board.
27. `props/meeting-table.png` 3×2; `props/sofa.png` 3×1, facing down; `props/armchair.png` 1×1, two colours.
28. `props/printer.png` 1×1, 4 frames (paper coming out).
29. `props/server-rack.png` 1×2, 4 frames (blinking lights).
30. `props/filing-cabinet.png` 1×2, with two drawers and brass handles.
31. `props/boxes.png` 1×1; `props/bin.png` 1×1; `props/floor-lamp.png` 1×2; `props/rug.png` 4×3, navy with a cream border.
32. `props/door.png` 2×2, 2 frames (closed, open). The entrance people walk through.
33. `props/window.png` 2×1, for the back wall, showing a warm late-afternoon sky outside.

**F. Big pieces the app draws text on** (9-slice: the corners and the border of the stated width stay sharp, the centre stretches; keep the centre one flat colour)
34. `ui/wall-screen.png`: 120×80 art (960×640 px), border 8 art. A large wall-mounted screen: dark bezel, small wall brackets, faint reflection streak in a corner. The glass centre is #0b0f14.
35. `ui/reception.png`: 120×48 art, border 8 art. The front edge of a wooden reception desk seen from above. The flat top centre is where the app's input console sits.
36. `ui/panel.png`: 48×64 art, border 6 art. A cream-and-walnut panel for drawers and dialogs.
37. `ui/button.png`: 24×12 art, border 3 art, a wooden key. `ui/button-primary.png`: the same in amber.

---

## How the app will use these

These notes are for us, not for the image model.

- **The office is assembled from tiles and props, not one painting.** Desk spots are fixed slots: 6 on the left, 6 on the right. The app fills them as screens are added.
- **When an agent is added:** `desk-arrives` plays, the person walks in through `door` to the new desk, and the right "sitting" row loops while they work.
- **Screen and badge:** the monitor shows `screens`/`glow` in the agent's colour, and the floating badge marks Codex or Claude.
- **Idle:** people occasionally stand, walk to the coffee machine or water cooler, and come back.
- **Handoff:** the person walks to the target desk (which shows `highlight`) carrying `folder`, and the `?` bubble shows until the user answers.
- **Team runs:** the coordinator walks to the whiteboard while planning.
- **Done / failed:** the person celebrates (row 8), or a `!` bubble appears.
- **Your character:** each screen picks a person in the screen editor (defaulting to the next unused one).
- **Interactive props:** the bookshelf still opens PROJECTS, the filing cabinet opens ACCESS, the wall screen is the main display, and the reception desk is the console.
