# Prompt for round 2 of the command-center art

Round 1 ([ASSET_PROMPT.md](ASSET_PROMPT.md)) delivered the scene, skins, icons, agents and animations. Round 2 fixes the one layout problem and adds art for the features built since: side-by-side monitors, team runs where agents hand results to each other, project mode, role badges, and Claude usage in the top bar.

Paste everything between the lines into the image model, and attach `docs/design/mockup.webp` and the current `apps/desktop/src/assets/command-center/stage/desk.webp` as style references. Save each file into `apps/desktop/src/assets/command-center/` at exactly the listed path (replacing `stage/desk.webp`), then rebuild. Anything you skip keeps its CSS fallback.

---

You are continuing the pixel-art set for "Continuum", a macOS app where one person directs a team of AI agents at a desk at dusk under a synthwave sky. The attached images are the existing art: match their style exactly (same pixel scale of about 4 screen pixels per art pixel at 3840×2160, same palette, same light from the setting sun behind the desk, same charcoal bezels and wood). Everything must be original: no logos, brands, real people, existing characters, and no readable letters or words.

Palette: indigo #120a26, violet #2d1650, magenta #8c2f7a, coral #ff7a59, gold #ffb36b / #ffd36b, neon pink #ff6bd6, purple #b56bff, cyan #5ad6d0, wood #2a1810 / #3b2419 / #5a3a2a / #7a5038, charcoal #1c1f25 / #2e323a, screen glass #0b0f14. Codex is blue #5aa9e6; Claude is warm orange #e0895a; interface accents are cream #ded3af and amber #ffd27a.

Animations are ONE horizontal strip of equal-width frames, left to right, no gaps, seamless loops unless stated, gentle motion of a few pixels per frame, no flashing. WebP, sRGB, transparent where stated; sprite sheets under 120 KB, full-canvas layers under 600 KB.

1. stage/desk.webp — REPLACE. 3840×2160, transparent above y = 1426. Redraw the desk layer exactly like the current one, with one change: the agent monitors now stand in two rows on the back of the desk, covering x 365–1152 and x 2688–3475 down to y = 1361, so the desk lamp must move. Put the lamp on the desk surface between the bookshelf and the console, entirely inside x 560–760, y 1370–1560, with nothing in that area taller than y = 1370. Keep the bookshelf at 0, 1253, 346×691 and the filing cabinet at 3494, 1253, 346×691 exactly where they are, keep the mug at about x 3245–3322, y 1361–1490, and keep the middle of the desk (x 1190–2650) plain wood. Add a few thin cables running from the back edge of the desk toward where the monitors stand, so the row looks connected.

2. status/blocked.webp — 4 frames, 640×100 (160×100 each), on screen glass #0b0f14. "Waiting for teammates": two small linked nodes on the left and right with a dotted line between them; a small amber packet travels halfway along the line and pauses. Calm, looping.

3. status/receiving.webp — 6 frames, 288×48 (48×48 each), transparent. A tiny corner badge: a cyan packet slides in from the left into a small inbox shape, which glows once, then resets. Used in the corner of a screen whose agent is working from a teammate's results.

4. roles/build.png, roles/operate.png, roles/review.png, roles/research.png, roles/plan.png, roles/write.png, roles/data.png, roles/design.png — 24×24 each, transparent, two colours plus a cream highlight, readable at small size:
   - build: angle brackets;
   - operate: a server rack;
   - review: a magnifier with a tick;
   - research: a radar dish;
   - plan: three stacked cards;
   - write: a pen nib;
   - data: three bars;
   - design: a palette.

5. ui/team-board.png — 240×160, 9-slice with a 24 px border, transparent outside. A slightly raised dark-violet panel with a thin neon-purple edge and four small connector notches on the left and right edges (suggesting linked steps). Flat centre fill #140f22 at 90% opacity.

6. icons/team.png (three small linked heads), icons/project.png (a folder with angle brackets), icons/stop.png (a square), icons/resume.png (a circular arrow): 32×32 each, transparent, same 2-colour-plus-cream style as the existing icons.

7. agents/codex-idle.webp and agents/claude-idle.webp — OPTIONAL redo, 8 frames each, 1280×100 (160×100 frames). Same characters as now, but fill more of the frame (character about 60% of the frame height), so they read clearly on small monitors when twelve screens are on the desk.

Deliver every file separately, named with its exact path. If you can't hit an exact size, keep the exact aspect ratio at a whole-number multiple and keep frames equal width.

---

## What each file is for

| File | Where it appears |
|---|---|
| `stage/desk.webp` | The desk layer; frees the lamp from behind the left monitors. After replacing it, set `ZONES.lamp` to `[14.6, 63.4, 5.2, 8.8]` in `scene-manifest.ts`. |
| `status/blocked.webp` | Screens whose team step waits for teammates ("QUEUED") |
| `status/receiving.webp` | Corner overlay on screens working from teammates' results |
| `roles/*.png` | Badge before the role name on each screen's nameplate |
| `ui/team-board.png` | Frame of each team run on the main display |
| `icons/team.png`, `project.png`, `stop.png`, `resume.png` | TEAM switch, project chip, STOP and RESUME buttons |
| `agents/*-idle.webp` | Idle screensavers (optional, for small monitors) |
