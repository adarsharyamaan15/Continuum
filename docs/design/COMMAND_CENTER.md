# Command center: full-screen layout, asset slots and animation

With no code project open, Continuum is one full-window scene: a desk at dusk under a synthwave sky. A large **main display** in the middle shows the conversation, **agent screens** stand on both sides of it, a **console** on the desk takes requests, and props on the desk open **drawers** for projects and access. There are no separate panels: the title bar is hidden (the window buttons float over the sky), and the top bar (HUD) is the window's drag handle. Code projects keep their own layout and have a "◀ COMMAND CENTER" link back.

An agent **seat** is Codex (on the user's ChatGPT plan) or Claude Code (on their Claude plan) plus an optional **role**. Several seats can use the same agent and run tasks at the same time. Adding a seat adds a screen.

Code: `apps/desktop/src/desk.tsx` (the stage), `apps/desktop/src/command-center.tsx` (screens, layers, seat editor, role library), `apps/desktop/src/scene-manifest.ts` (zones and asset slots), "stage" and "command center" sections of `apps/desktop/src/styles.css`. Roles: `crates/core/src/role.rs`; seats and custom roles: `crates/storage/src/roles.rs`.

## The stage and its zones

Everything sits on one **16:9 stage**, scaled to fit the window; the sky continues around it when the window has another shape. Positions are percentages of the stage (`ZONES` in `scene-manifest.ts`) and text scales with the stage width, so the art and the interface always line up. Pixel values are for the 3840×2160 art canvas.

| Zone | % [left, top, width, height] | Pixels on 3840×2160 | What the app draws there |
|---|---|---|---|
| HUD | 0, 0, 100, 6.5 | 0, 0, 3840×140 | Brand, PROJECTS / ROLES / ACCESS buttons, usage meters, agent status lights. Left 84 px kept clear for the window buttons. |
| Seats, left | 9.5, 30, 20.5, 33 | 365, 648, 787×713 | Agent monitors standing side by side on the desk, first seat nearest the main display, "ADD AGENT" at the outer end |
| Main display | 31, 12.5, 38, 49.5 | 1190, 270, 1459×1069 | The conversation: welcome text, task cards, results, errors |
| Seats, right | 70, 30, 20.5, 33 | 2688, 648, 787×713 | More agent monitors side by side |
| Console | 33.5, 69, 33, 27 | 1286, 1490, 1267×583 | "▶ ASK <screen> · <role>", the request box, FILES, FOLDER, START |
| Shelf (prop) | 0, 58, 9, 32 | 0, 1253, 346×691 | Invisible button: opens the Projects drawer |
| Cabinet (prop) | 91, 58, 9, 32 | 3494, 1253, 346×691 | Invisible button: opens the Access drawer |
| Stars | 0, 0, 100, 50 | 0, 0, 3840×1080 | Ambient twinkle (960×270 frames keep their shape) |
| Pulses | 3, 13, 8, 8 and 88.5, 15, 8, 8 | 115, 281, 307×173 and 3398, 324, 307×173 | Ambient circuit pulses in open sky |
| Lamp glow | 10, 54, 5, 8.9 | 384, 1166, 192×192 | Ambient loop on the lamp (currently behind the left monitors; see below) |
| Steam | 84.5, 57.7, 2, 5.3 | 3245, 1246, 77×114 | Ambient loop rising from the mug's rim |
| Drawer, left | 0, 6.5, 30, 93.5 | 0, 140, 1152×2020 | Projects: new code project, import a chat, connected agents, project list, agent status |
| Drawer, right | 70, 6.5, 30, 93.5 | 2688, 140, 1152×2020 | Access: shared files and folders, their read / share / change switches, revoke, allowed apps |

### How monitors are added

Monitors stand side by side in one row on the desk, like a real multi-monitor setup: odd seats to the left of the main display (growing outward), even seats to the right, and the "ADD AGENT" slot at the outer end of the emptier side. Both sides always share the same column and row count, taken from the fuller side, so every monitor is the same size:

| Screens on the fuller side (including ADD AGENT) | Layout per side | Monitor width |
|---|---|---|
| 1 | one monitor | 10.5% of the stage |
| 2–3 | one row | up to 10.5%, shrinking to fit |
| 4–6 | two rows (a second bank behind) | about 9.7% to 6% |
| 7 (12 seats, no add slot) | two rows | about 4.5% |

Every screen keeps the sprites' 16:10 shape: adding monitors makes them smaller, never stretched. Small monitors hide the agent tag; two-row banks also hide the ticker. Frames and skins get real border space, so content never overlaps a bezel, and nameplates are clipped to their own monitor's width.

The desk's top edge is at 66% (y = 1426); monitor rows end at 63% (y = 1361), so their stands sit on the desk's back edge. The art must not draw monitors, screens, keyboards or the console: the app draws those from separate skins so they can multiply and move.

## Layers, back to front

1. `stage/backdrop.webp`: the sky, opaque. Also stretched to cover any space around the stage.
2. `stage/clouds.webp`: a tileable cloud band, drifting left over 140 s.
3. `stage/skyline.webp`: mountains and city silhouette.
4. `stage/circuits.webp`: neon wires; dims and brightens over 6 s.
5. `ambient/stars.webp`, `ambient/circuit-pulse.webp`: sparse twinkles and small pulses travelling along wires.
6. `stage/desk.webp`: desk surface and props, with the shelf and cabinet exactly in their zones.
7. `ambient/lamp.webp`, `ambient/steam.webp`.
8. The interface: HUD, screens, main display, console, drawers (drawn by the app, skinned by `ui/*`).

## Screens

Each screen shows the seat name and agent (GPT or CLAUDE), a display that animates its state, and a one-line ticker of its latest action. Under it: a status light, `ROLE · STATE` (with `×N` when several tasks run on it) and ⚙ to change it. Click a screen to send the console's request to it; it glows in its agent's colour (Codex `#5aa9e6`, Claude `#e0895a`) and shows **P1 ▶**.

| State | When | Animation |
|---|---|---|
| idle | no task, or the last one was stopped | `agents/<agent>-idle.webp` screensaver |
| working | a task is queued or running | `activity/<category>.webp` for the seat's role (below) |
| waiting | its agent isn't available; the task is kept | `status/waiting.webp`, slow blink |
| done | the last task finished | `status/done.webp`, once, holds the last frame |
| failed | failed or interrupted | `status/failed.webp`, a short glitch, twice |
| offline | agent not installed or not signed in | static "SIGN IN" / "OFFLINE" |

| Category | Roles | Working animation |
|---|---|---|
| build | Frontend, Backend, Full-stack, Mobile, Refactoring | code lines typing in, caret, glowing bracket |
| operate | DevOps, SRE, Performance, File organizer | server rack LEDs and a gauge |
| review | Code reviewer, QA, Security, Error corrector, Accessibility, Fact checker | magnifier sweeping a list, ticks and crosses |
| research | Researcher, Competitive analyst | radar sweep with dots |
| plan | Product planner, Project coordinator, Prompt engineer, API designer | cards sliding across a board |
| write | Technical writer, Summarizer, Copy editor, Translator, UX writer | pen writing lines |
| data | Data analyst, Spreadsheet builder, Database engineer | bars rising and settling |
| design | UI designer | swatches and a drawing cursor |
| general | no role | dots hopping over a progress bar |

## Interface skins

Skins are 9-slice PNGs: the border (thickness in the table) stays sharp, the centre stretches. Each replaces the CSS look of its part when present.

| Path | Size | Border | Used for |
|---|---|---|---|
| `ui/hud.png` | 600×96 | 24 | the top bar |
| `ui/main-display.png` | 800×560 | 48 | the main display's bezel |
| `ui/console.png` | 800×360 | 48 | the console body on the desk |
| `ui/drawer.png` | 480×800 | 32 | drawer panels |
| `ui/card.png` | 240×160 | 16 | task cards and list items |
| `ui/button.png` | 96×48 | 12 | normal buttons |
| `ui/button-primary.png` | 96×48 | 12 | START and other main actions |
| `ui/input.png` | 240×96 | 12 | the request box |
| `monitor/frame.png` | 360×260 | 24 | agent screen bezels |

Icons, 32×32 PNG: `icons/projects.png`, `access`, `roles`, `files`, `folder`, `start`, `close`, `add`, `agents`.

Fonts (optional): `fonts/display.woff2` for headings and labels, `fonts/body.woff2` for text. Use pixel fonts you're licensed to bundle (for example fonts under the SIL Open Font License); image models can't make fonts.

## Asset slots

All paths are inside `apps/desktop/src/assets/command-center/`. Every slot is optional; missing ones use the CSS placeholders. Rebuild after adding files.

| Path | Size |
|---|---|
| `stage/backdrop.webp`, `stage/skyline.webp`, `stage/circuits.webp`, `stage/desk.webp` | 3840×2160 each (transparent except the backdrop) |
| `stage/clouds.webp` | 3840×640, transparent, tileable left-right |
| `ambient/stars.webp` | 4 frames × 960×270 |
| `ambient/circuit-pulse.webp` | 6 frames × 320×180 |
| `ambient/lamp.webp` | 4 frames × 160×160 |
| `ambient/steam.webp` | 6 frames × 64×96 |
| `ui/*.png`, `monitor/frame.png` | see Interface skins |
| `monitor/stand.png` | 120×60 |
| `monitor/add-slot.webp` | 160×100 |
| `agents/codex.webp`, `agents/claude.webp` | 96×96 |
| `agents/codex-idle.webp`, `agents/claude-idle.webp` | 8 frames × 160×100 |
| `activity/{build,operate,review,research,plan,write,data,design,general}.webp` | 8 frames × 160×100 |
| `status/waiting.webp` | 2 frames × 160×100 |
| `status/done.webp`, `status/failed.webp` | 6 frames × 160×100 |
| `icons/*.png` | 32×32 |
| `fonts/display.woff2`, `fonts/body.woff2` | optional |

Sprite sheets are one horizontal strip of equal-width frames, left to right, no padding. The app slides the strip with a transform in `steps(frames)`.

The prompt for generating all of this is in [ASSET_PROMPT.md](ASSET_PROMPT.md).

## Performance budget

- Only `transform` and `opacity` animate. No canvas, video, WebGL or JavaScript animation loops.
- At most 12 screens. Everything pauses while the window is hidden; all motion stops with macOS "Reduce motion".
- Sprite sheets at most 120 KB each; full-canvas layers at most 600 KB each; the whole set under 5 MB.

## Roles and safety

A role is text given to the agent before each task's request. Roles and skills change how an agent works, never what it can reach: file access is only what the user shared, enforced natively for both agents ([ADR 0008](../adr/0008-general-desktop-access.md)).

## Orchestrator

Every request goes through the orchestrator (`crates/core/src/router.rs`) before an agent sees it. It is local and deterministic: it matches the request against each screen's role (a curated keyword list for built-in roles; the name, summary and skill names of custom roles) and checks whether each agent can take work (installed, verified version, signed in, and no usage window at 98% or more, read from each CLI's own usage report). It never calls a model, so routing costs no plan usage.

- **A request sent to one screen** is briefly shown as **ROUTING**, then runs there, unless another screen's role fits clearly better, the chosen screen's agent can't take work, or the request is several kinds of work in several parts (or asks for teamwork). Then the orchestrator's question replaces the console (**HANDOFF?** on the screen, **⇢ HERE?** and a glow on the suggested one): **HAND OFF TO …**, **KEEP ON …**, **RUN AS TEAM** or **LATER**. Nothing moves without the user's answer; the task card keeps the same buttons.
- **While typing**, the console shows where the orchestrator would send the request ("⇄ BETTER ON CLAUDE 2 · BACKEND DEVELOPER"), without asking any agent.
- **An agent can ask to hand work on.** A solo task's prompt lists the other screens and their roles; an agent that finishes its own part and finds the rest belongs to another role writes `continuum-handoff.json` (`to`, `task`, `reason`). The orchestrator turns it into the same on-screen question. Accepted, the next screen gets the earlier screen's request, summary, notes and files (it may read that folder). Chains stop after three handoffs.
- **Code projects** use the same check before sending: a better-fitting screen is offered on screen first.
- **Team runs**: the orchestrator picks the coordinator (a Project coordinator screen if one can run, then a Product planner, then the selected screen), tells it which screens can't take work, and checks its plan: a step moves when its screen's agent can't run, when its screen's role has nothing to do with it and another's clearly does (at least two matching terms), or when its screen already has a step running at the same time and an equally fitting screen is free. The team board shows the coordinator and every move with its reason. A step whose agent becomes unavailable before it starts, or that stops on a usage limit, moves to a screen that can run (at most twice per step); in team runs this is automatic, because the shared files were already allowed to go to both agents. A solo task asks instead.

## Team runs

The console's **TEAM** switch sends one request to the whole team. The orchestrator picks the coordinator (see above): its agent writes a plan (`continuum-plan.json`) giving each step to a screen, with the steps it waits for. Continuum checks the plan (`crates/core/src/team.rs`: known screens only, unique step names, no waiting in a circle, at most 8 steps), then:

- starts every step that waits for nothing, at the same time, each on its own screen;
- starts a waiting step as soon as everything it needs has completed, and gives it the team's request, the whole plan, and each prerequisite's summary, notes (`continuum-notes.md`) and output files (it can read those folders);
- skips steps whose prerequisite failed, with the reason;
- makes the run a **project** once the plan is in: a new folder named after the plan's `name` (or the request), inside the one folder shared for the run with permission to change files, listed under PROJECTS. Without exactly one such folder there's no project, and the team board says why;
- saves the final step's files **and folders** (for example `site/`) into the project as the result, and every other step's work into `team-work/<step>/` beside it; without a project, the final step saves as a solo task does and the other steps only pass their work on. Folders are copied without following links, without `.git` or `node_modules`, and without files that have other hard links, up to 2,000 files and 500 MB; a link already at the destination is never written through;
- once every step is done, applies file moves (so no step loses a file another is reading), records what was built in the project's memory and takes its file snapshot, so work can continue there in project mode;
- after a restart, keeps finished steps; **RESUME** re-runs only the unfinished ones; **STOP TEAM** stops all of them.

The main display's **ALL** shows every task and team run; **THIS SCREEN** shows only the selected screen's tasks and, in a team run, only its steps (the rest of the plan stays visible, faded).

On screens: a queued step shows "QUEUED" (`status/blocked.webp`), and a step working from teammates' results shows the `status/receiving.webp` corner overlay. The main display shows each run as a team board (`ui/team-board.png`) with every step's owner, status and prerequisites. Live check (2026-12-12): a Codex coordinator planned three steps; Codex and Claude ran their steps in parallel and a Codex step combined both outputs, in 60 seconds (`live_team_runs_independent_steps_together_and_passes_results_on`).

## The office scene (default)

The command center is drawn as a top-down pixel office (`src/office.tsx`, `src/office-layout.ts`, `src/office-assets.ts`); the earlier synthwave desk is still there as **CLASSIC** (PROJECTS drawer → SCENE).

- **Layout:** the room is 30 × 16.875 tiles. The main display is the wall screen, the console is the reception desk, the bookshelf opens PROJECTS, and the filing cabinet opens ACCESS.
- **Desks:** 12 spots, 6 on each side of the screen. The top and bottom rows face you (the person sits behind the desk), and the middle row faces the screens (the monitor shows the state in the agent's colour).
- **Each screen keeps its desk and its person** (stored per screen). A new screen gets the first free spot, where the dashed **+** is. **☺** on a nameplate changes who sits there; **⚙** edits the screen.
- **A new screen:** the boxes arrive and unpack into a desk, and the person walks in through the door (which opens) to their chair.
- **What people do:**
  - **Working:** they type, with a typing bubble; a screen facing you glows blue for Codex or orange for Claude.
  - **Done:** they stand up and celebrate, then sit with ✓.
  - **Failed:** "!" appears.
  - **Waiting:** sleepy eyes appear.
  - **Handoff:** they carry a folder to the target desk, which pulses, and wait there with "?" until you answer.
  - **Team planning:** the coordinator thinks at the whiteboard.
  - **Idle:** now and then they visit the coffee machine, water cooler or sofa.
  - **Agent offline:** they leave through the door and come back when it's ready.
  - **Screen removed:** they leave for good.
- **Walking:** people take L-shaped routes on a half-tile grid (A\* with a turn cost) that keeps them off desks, furniture and the screen. Everyone is drawn by their feet, nearest in front.
- **Art:** every piece uses `src/assets/office/` when the file exists, otherwise a CSS placeholder. The 9-slice frames for the wall screen, reception desk and nameplates come from `ui/`. See [OFFICE_ASSET_PROMPT.md](OFFICE_ASSET_PROMPT.md).

## Every chat is a project (ADR 0009)

- **New chat:** with no project open, the main display shows **WHAT DO YOU WANT TO MAKE?** It offers a use-case gallery: about 40 starts in 8 groups (websites, apps, games, data, writing, research, files, automations). A card fills the console and presets the stack and TEAM. Desk work from before projects is listed under "Earlier work".
- **The console:**
  - **◇ STACK ▾** opens the stack picker: 82 stacks in 10 groups with search, a "needs Node.js · starter" tag when a tool is missing, **Other…** for any stack in your own words, and **No stack**.
  - **FILES** / **FOLDER** pick files that are copied into the project's `inputs/`.
  - **TEAM** runs the chat as a team.
- **Suggested team:** before anything is created, **START** shows **SUGGESTED TEAM FOR THIS PROJECT** on the main display (`crates/core/src/team_builder.rs`, command `team_suggest`). It's local and instant; no model is asked.
  - **Roles:** the request is matched against the built-in roles' keyword lists (as the orchestrator does), and the chosen stack adds the roles it always needs (a Three.js site brings a 3D artist, FastAPI a backend developer and a database engineer). A role joins on a strong match or because the stack needs it, never on one passing word.
  - **Shape:** up to 4 workers (fewer for small requests), a **Project coordinator** when there are two or more, and a reviewer for build work (**QA / test engineer**, or **Code reviewer** for backend and CLI stacks). At most 6 members.
  - **Codex or Claude:** each new screen gets the role's preferred agent. An agent that isn't ready or has used 85% or more of a usage window gets no new screens if the other is fine. Otherwise new screens are spread so neither agent gets more than about 60%.
  - **Your screens:** a screen you already have with the same role is reused, keeping its agent. New screens stop at the 12-screen limit: the reviewer is left out first, then the coordinator, then the least-needed worker, and the panel says who.
  - **Panel:** each member shows its role, why it's there, Codex or Claude (**⇄** switches a new screen), and whether it's a new screen or yours. **✕** leaves a member out. The foot shows how many screens are new and the minimum number of agent runs.
  - **Plans:** three tabs, **BEST RESULT**, **BALANCED** (the default) and **LOWEST USAGE**, set each member's model and effort (`crates/core/src/models.rs`): the strongest model at high effort for coordinators and reviewers, or the smallest model that fits each role at low effort. Each member has its own **model** and **effort** pickers, from the models each CLI lists (Codex's from its app server). The foot estimates the plan's tokens from your own recent runs and says when there's no history yet.
  - **+ ADD ROLE** adds any built-in or custom role to the team.
  - **START WITH THIS TEAM** (focused, so Enter accepts) adds the screens (`team_setup`; in the office their desks arrive and the people walk in), then starts the project: as a team run led by the coordinator, or on the single member's screen. **JUST “…”** starts on the screen picked in the console, as before. **BACK**, or editing the request, closes the panel. If the suggestion can't be made, START works as before.
- **START WITH THIS TEAM** (or JUST “…”) creates `~/Continuum Projects/<name>/` (changeable in PROJECTS), sets it up, and sends the message. The setup log shows on the main display.
- **Staying in a project:** the app reopens the last project at launch. The top bar's project chip has **＋ NEW**, which leaves it for a new chat. PROJECTS lists every project with its stack and a **REVEAL** (in Finder) button.
- **✦ SKILLS** (top bar): browse the 164 built-in skills and your own, filtered by **ALL**, **FOR CLAUDE** or **FOR CODEX**; a badge marks skills written for one agent. In a project, the switches install or remove a skill. Before a chat, they pick skills for the next project. **+ WRITE A SKILL** saves your own.
- **Inside a project:**
  - the conversation;
  - the project's team boards (team runs now work inside projects);
  - **⟲ CHECKPOINTS**, with **CHANGES** (file list, per-file diff, line comments, **SEND COMMENTS TO …**) and **UNDO TO HERE** (shows the files first; can itself be undone), see ADR 0010;
  - **▶ PREVIEW** in the top bar runs the project and opens it in a Preview window (↗ opens it in your browser, ■ stops it).
- **The top bar** shows one compact meter per agent: its status light, then the 5-hour and weekly usage left (details on hover).

## Memory, models, skills and remote (ADR 0011, ADR 0012)

- **Models per screen:** the screen editor has **Model** and **Effort** pickers. Claude runs get `--model`, `--effort` and a fallback model; Codex runs get the model and reasoning effort. A task card's first line says which ran ("Started on opus · high effort").
- **◉ MEMORY** (top bar): the universal memory every agent shares, across projects.
  - **Kinds and scope:** preferences, decisions, facts, lessons, summaries and references, either for every project or for one.
  - **Who adds notes:** you add, edit, pin and delete them. Agents add notes by ending a line with `REMEMBER: <kind>: <note>`, and the card shows "◉ Remembered …".
  - **⇪ IMPORT FILES / ⇪ IMPORT FOLDER** turn documents (text, code, Markdown, CSV, PDF, Word, RTF, HTML, ODT; Excel files aren't read yet) into reference notes. ChatGPT and Claude chat exports give only the personal statements in your own messages.
  - **Safety:** secrets are redacted and near-duplicates merged before anything is stored.
- **Token minimizer:** a small local model learns, from each run, how many tokens each agent's prompts cost and which notes agents actually use. Each prompt gets only the notes worth their tokens, within a budget set by the screen's effort, and long earlier results are shortened to what the request needs. Task cards show "⚡ Prompt ≈ N tokens · context trimmed A → B chars · K memory note(s)"; the MEMORY drawer shows the totals.
- **Skills per agent:** a project installs at most 24 skills per agent, each only for the agent it was written for: your picks first, then the stack's, every team member's role's, then the agent's defaults.
- **⌁ REMOTE** (top bar): control Continuum from Telegram through your own bot.
  - **Setup:** make a bot with @BotFather, paste its token (kept in the Keychain), and send the 6-digit pairing code from your own account.
  - **Who it obeys:** only that account, in its private chat.
  - **Commands:** `/status`, `/new`, plain text to the current project, `/projects`, `/screens`, `/stop`, `/approvals` (off unless allowed), `/remember`, `/recall`, `/usage`.
  - **Notifications:** finished, failed and needs-you messages arrive in the chat.
  - **DISCONNECT** removes the token from the Keychain.

## Projects in the command center

Opening a project keeps the command center: the top bar shows the project (＋ NEW leaves it), the main display shows its conversation, approvals and recovery cards, the console sends requests to the project through the selected screen's agent (with its role as the task's first constraint), and **TOOLS** opens memory, handoff and sync in the right drawer.

## Usage

The top bar shows the remaining 5-hour and weekly usage for both plans. Codex reports it through its app server; Claude's comes from Claude Code's own `/usage` command, which runs locally with no model call, tokens or cost (verified on Claude Code 2.1.341).

Live checks (2026-12-13, Codex only; Claude was kept out to save its plan usage): a request sent to a File organizer was offered to the Frontend developer and ran there after the handoff was accepted; a Researcher wrote its facts, then asked on its own to hand the website to the Frontend developer, which built it from the researcher's file; a team run planned by the Project coordinator ran three steps in parallel on three screens and combined them, with nothing sent to the unavailable agent (`live_handoff_from_a_mismatched_screen_runs_where_it_fits`, `live_agent_asks_to_hand_on_work_that_isnt_its_role`, `live_orchestrated_team_spreads_work_and_avoids_an_unavailable_agent`).

## Not built yet

- Agents talking back and forth mid-step: results pass forward along the plan or through an accepted handoff, not as a live chat. A team step can't ask to hand work on; the coordinator's plan decides who does what.
- The orchestrator matches words, not meaning: it can miss a fit phrased in unusual terms, and the user can always keep a request where they sent it.
- Per-seat usage (Codex reports account-wide usage; Claude Code reports nothing until a limit is hit).
- Remote control through WhatsApp: Telegram only for now (ADR 0012).

## Art follow-up for the side-by-side layout

The current `stage/desk.webp` (generated for the earlier layout) draws the desk lamp at 384, 1166, which the left monitor row now covers. Prompt for a corrected desk layer:

> Redraw only `stage/desk.webp` (3840×2160, transparent above y = 1426) in exactly the same style, palette and pixel scale as the current version. Keep the bookshelf at 0, 1253, 346×691, the filing cabinet at 3494, 1253, 346×691, and the mug at about 3245, 1361. Move the desk lamp so that it stands on the desk surface between the bookshelf and the console, entirely inside 560, 1370, 200×190, with nothing taller than y = 1370 there; the agent monitors occupy 365–1152 and 2688–3475 horizontally down to y = 1361. Keep the middle of the desk (x 1190–2650) plain wood.

After replacing the file, set `ZONES.lamp` in `scene-manifest.ts` to `[14.6, 63.4, 5.2, 8.8]` so the glow sits on the new lamp.
