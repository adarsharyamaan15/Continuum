// Asset slots for the full-screen command center
// (docs/design/COMMAND_CENTER.md).
//
// Drop generated files into src/assets/command-center/ with exactly these
// names. Each slot is picked up automatically at build time; a missing slot
// falls back to the CSS placeholder, so the app works with any subset.
// Sprite sheets are single horizontal strips of equal-width frames.

import type { CSSProperties } from "react";
import type { RoleCategory } from "./api";

const files = import.meta.glob("./assets/command-center/**/*.{webp,png,svg,woff2}", {
  eager: true,
  query: "?url",
  import: "default",
}) as Record<string, string>;

export interface SheetSpec {
  /** Path inside src/assets/command-center/. */
  file: string;
  frames: number;
  /** One loop, in milliseconds. */
  ms: number;
  /** Plays this many times and holds the last frame (default: loops forever). */
  plays?: number;
  frameWidth: number;
  frameHeight: number;
}

/**
 * Full-canvas layers, back to front. Every layer except clouds is a full
 * 3840×2160 canvas drawn in the stage's coordinates (see ZONES), so props
 * line up with the interface at any window size.
 */
export const LAYERS = {
  /** Opaque sky; also fills any space around the 16:9 stage. */
  backdrop: "stage/backdrop.webp",
  /** Tileable cloud band that drifts slowly. */
  clouds: "stage/clouds.webp",
  skyline: "stage/skyline.webp",
  circuits: "stage/circuits.webp",
  /** The desk and its props, including the shelf and cabinet hotspots. */
  desk: "stage/desk.webp",
} as const;

/** Small looping effects placed on top of the desk art (see ZONES). */
export const AMBIENT: Record<"stars" | "lamp" | "steam" | "circuitPulse", SheetSpec> = {
  stars: { file: "ambient/stars.webp", frames: 4, ms: 3200, frameWidth: 960, frameHeight: 270 },
  lamp: { file: "ambient/lamp.webp", frames: 4, ms: 2400, frameWidth: 160, frameHeight: 160 },
  steam: { file: "ambient/steam.webp", frames: 6, ms: 1800, frameWidth: 64, frameHeight: 96 },
  circuitPulse: { file: "ambient/circuit-pulse.webp", frames: 6, ms: 2400, frameWidth: 320, frameHeight: 180 },
};

/** Interface skins: 9-slice frames (border thickness in px of the source). */
export const SKINS = {
  hud: { file: "ui/hud.png", slice: 24 },
  mainDisplay: { file: "ui/main-display.png", slice: 48 },
  console: { file: "ui/console.png", slice: 48 },
  drawer: { file: "ui/drawer.png", slice: 32 },
  button: { file: "ui/button.png", slice: 12 },
  buttonPrimary: { file: "ui/button-primary.png", slice: 12 },
  input: { file: "ui/input.png", slice: 12 },
  card: { file: "ui/card.png", slice: 16 },
  teamBoard: { file: "ui/team-board.png", slice: 24 },
} as const;

/** 32×32 pixel icons. */
export const ICONS = {
  projects: "icons/projects.png",
  access: "icons/access.png",
  roles: "icons/roles.png",
  files: "icons/files.png",
  folder: "icons/folder.png",
  start: "icons/start.png",
  close: "icons/close.png",
  add: "icons/add.png",
  agents: "icons/agents.png",
  team: "icons/team.png",
  project: "icons/project.png",
  stop: "icons/stop.png",
  resume: "icons/resume.png",
} as const;

/** 24×24 role badges shown on nameplates, one per kind of work. */
export const ROLE_BADGES: Record<RoleCategory, string> = {
  build: "roles/build.png",
  operate: "roles/operate.png",
  review: "roles/review.png",
  research: "roles/research.png",
  plan: "roles/plan.png",
  write: "roles/write.png",
  data: "roles/data.png",
  design: "roles/design.png",
};

/** Small overlays drawn in a screen's corner. */
export const OVERLAYS: Record<"receiving", SheetSpec> = {
  /** A team step working from a teammate's results: data arriving. */
  receiving: { file: "status/receiving.webp", frames: 6, ms: 900, frameWidth: 48, frameHeight: 48 },
};

/** Optional fonts. Use a pixel font you are licensed to bundle (e.g. OFL). */
export const FONTS = {
  display: "fonts/display.woff2",
  body: "fonts/body.woff2",
} as const;

export const MONITOR = {
  frame: "monitor/frame.png",
  stand: "monitor/stand.png",
  addSlot: "monitor/add-slot.webp",
} as const;

export const AVATARS: Record<"codex" | "claude-code", string> = {
  codex: "agents/codex.webp",
  "claude-code": "agents/claude.webp",
};

/** Idle "screensaver" loops, one per provider. */
export const IDLE: Record<"codex" | "claude-code", SheetSpec> = {
  codex: { file: "agents/codex-idle.webp", frames: 8, ms: 1600, frameWidth: 160, frameHeight: 100 },
  "claude-code": { file: "agents/claude-idle.webp", frames: 8, ms: 1600, frameWidth: 160, frameHeight: 100 },
};

/** What a screen shows while its agent works, by role category. */
export const ACTIVITY: Record<RoleCategory | "general", SheetSpec> = {
  build: { file: "activity/build.webp", frames: 8, ms: 1200, frameWidth: 160, frameHeight: 100 },
  operate: { file: "activity/operate.webp", frames: 8, ms: 1400, frameWidth: 160, frameHeight: 100 },
  review: { file: "activity/review.webp", frames: 8, ms: 1400, frameWidth: 160, frameHeight: 100 },
  research: { file: "activity/research.webp", frames: 8, ms: 1600, frameWidth: 160, frameHeight: 100 },
  plan: { file: "activity/plan.webp", frames: 8, ms: 1600, frameWidth: 160, frameHeight: 100 },
  write: { file: "activity/write.webp", frames: 8, ms: 1200, frameWidth: 160, frameHeight: 100 },
  data: { file: "activity/data.webp", frames: 8, ms: 1400, frameWidth: 160, frameHeight: 100 },
  design: { file: "activity/design.webp", frames: 8, ms: 1600, frameWidth: 160, frameHeight: 100 },
  general: { file: "activity/general.webp", frames: 8, ms: 1400, frameWidth: 160, frameHeight: 100 },
};

/** One-shot or short loops for task outcomes. */
export const STATUS: Record<"waiting" | "blocked" | "done" | "failed", SheetSpec> = {
  waiting: { file: "status/waiting.webp", frames: 2, ms: 1000, frameWidth: 160, frameHeight: 100 },
  /** A team step queued behind teammates' steps. */
  blocked: { file: "status/blocked.webp", frames: 4, ms: 1600, frameWidth: 160, frameHeight: 100 },
  done: { file: "status/done.webp", frames: 6, ms: 900, frameWidth: 160, frameHeight: 100, plays: 1 },
  failed: { file: "status/failed.webp", frames: 6, ms: 700, frameWidth: 160, frameHeight: 100, plays: 2 },
};

/**
 * Where every element sits on the 16:9 stage, in percent of its width and
 * height: [left, top, width, height]. The art and the interface share these
 * numbers; change them here and in the design doc together.
 */
export const ZONES = {
  hud: [0, 0, 100, 6.5],
  /** Agent monitors stand side by side on the desk, left of the main display. */
  seatsLeft: [9.5, 30, 20.5, 33],
  /** The wide main display in the middle of the row. */
  mainDisplay: [31, 12.5, 38, 49.5],
  /** Agent monitors right of the main display. */
  seatsRight: [70, 30, 20.5, 33],
  /** The console in front of the row, like a laptop on the desk. */
  console: [33.5, 69, 33, 27],
  shelf: [0, 58, 9, 32],
  cabinet: [91, 58, 9, 32],
  drawerLeft: [0, 6.5, 30, 93.5],
  drawerRight: [70, 6.5, 30, 93.5],
  // Ambient loops: each zone has its sprite frame's own aspect ratio, so
  // nothing is stretched (stage is 16:9; a square frame w% wide is w×16/9% tall).
  /** 960×270 frames across the full width. */
  stars: [0, 0, 100, 50],
  /** 320×180 frames (16:9 → as tall as wide in stage percent), in open sky. */
  pulseLeft: [3, 13, 8, 8],
  pulseRight: [88.5, 15, 8, 8],
  /** 160×160 frames on the lamp head. */
  lamp: [14.58, 63.43, 5.21, 8.8],
  /** 64×96 frames rising from the mug's rim (mug top ≈ 63%). */
  steam: [84.5, 57.7, 2, 5.3],
} as const;

/** URL of a slot, or undefined when the file hasn't been added yet. */
export function assetUrl(file: string): string | undefined {
  return files[`./assets/command-center/${file}`];
}

/** Every slot path, for the design doc and checks. */
export function allSlots(): string[] {
  return [
    ...Object.values(LAYERS),
    ...Object.values(AMBIENT).map((s) => s.file),
    ...Object.values(SKINS).map((s) => s.file),
    ...Object.values(ICONS),
    ...Object.values(ROLE_BADGES),
    ...Object.values(OVERLAYS).map((s) => s.file),
    ...Object.values(FONTS),
    ...Object.values(MONITOR),
    ...Object.values(AVATARS),
    ...Object.values(IDLE).map((s) => s.file),
    ...Object.values(ACTIVITY).map((s) => s.file),
    ...Object.values(STATUS).map((s) => s.file),
  ];
}

/** CSS variables and classes that apply whichever skins exist. */
export function skinStyle(): { vars: Record<string, string>; classes: string[] } {
  const vars: Record<string, string> = {};
  const classes: string[] = [];
  for (const [name, skin] of Object.entries(SKINS)) {
    const url = assetUrl(skin.file);
    if (url) {
      vars[`--skin-${name}`] = `url(${url})`;
      vars[`--skin-${name}-slice`] = String(skin.slice);
      classes.push(`skin-${name}`);
    }
  }
  return { vars, classes };
}

/** Loads bundled fonts, if present, as "Continuum Display" / "Continuum Body". */
export function loadFonts(): void {
  const pairs: [string, string][] = [
    ["Continuum Display", FONTS.display],
    ["Continuum Body", FONTS.body],
  ];
  for (const [family, file] of pairs) {
    const url = assetUrl(file);
    if (!url) continue;
    const face = new FontFace(family, `url(${url})`);
    void face.load().then((f) => document.fonts.add(f)).catch(() => undefined);
  }
}

/** Inline style that positions an element in a zone. */
export function zoneStyle(zone: readonly [number, number, number, number]): CSSProperties {
  const [left, top, width, height] = zone;
  return { left: `${left}%`, top: `${top}%`, width: `${width}%`, height: `${height}%` };
}
