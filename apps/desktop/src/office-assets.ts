// Art slots for the office scene (docs/design/OFFICE_ASSET_PROMPT.md).
//
// Drop the generated files into src/assets/office/ at these paths and
// rebuild. Every slot is optional: a missing file falls back to the CSS
// placeholder, so the office works with any subset of the art.

import { useEffect, useState } from "react";

const files = import.meta.glob("./assets/office/{tiles,desks,people,props,ui}/**/*.{png,webp}", {
  eager: true,
  query: "?url",
  import: "default",
}) as Record<string, string>;

/** URL of an office slot, or undefined until the file is added. */
export function officeAsset(file: string): string | undefined {
  return files[`./assets/office/${file}`];
}

/** A grid sprite sheet: `cols` × `rows` equal cells. */
export interface Grid {
  file: string;
  cols: number;
  rows: number;
}

/** Sprite sheets and how they're laid out. */
export const SHEETS = {
  floors: { file: "tiles/floors.png", cols: 8, rows: 1 },
  walls: { file: "tiles/walls.png", cols: 8, rows: 2 },
  deskUp: { file: "desks/desk-facing-up.png", cols: 1, rows: 1 },
  deskDown: { file: "desks/desk-facing-down.png", cols: 1, rows: 1 },
  /** off, idle, working blue A–C, working orange, waiting, done, failed. */
  screens: { file: "desks/screens.png", cols: 9, rows: 1 },
  /** Screen light on someone facing you: blue, blue bright, orange, orange bright. */
  glow: { file: "desks/glow.png", cols: 4, rows: 1 },
  arrives: { file: "desks/desk-arrives.png", cols: 6, rows: 1 },
  emptySpot: { file: "desks/empty-spot.png", cols: 2, rows: 1 },
  highlight: { file: "desks/highlight.png", cols: 4, rows: 1 },
  bubbles: { file: "ui/bubbles.png", cols: 10, rows: 1 },
  badges: { file: "ui/badges.png", cols: 2, rows: 1 },
  folder: { file: "ui/folder.png", cols: 2, rows: 1 },
  ring: { file: "ui/ring.png", cols: 4, rows: 1 },
} satisfies Record<string, Grid>;

/** Each person's sheet: 4 columns × 8 rows (see the prompt, batch C). */
export const PERSON_SHEET = { cols: 4, rows: 8 };
export const personFile = (n: number) => `people/agent-${String(n + 1).padStart(2, "0")}.png`;
export const COORDINATOR_FILE = "people/coordinator.png";

/** Rows of a person sheet. */
export const PERSON_ROWS = {
  walkDown: 0,
  walkLeft: 1,
  walkRight: 2,
  walkUp: 3,
  sitBack: 4,
  sitFront: 5,
  idleWave: 6,
  celebrateThink: 7,
} as const;

/** Props: file and animation frames (1 = still). */
export const PROPS = {
  bookshelf: { file: "props/bookshelf.png", frames: 1 },
  cabinet: { file: "props/filing-cabinet.png", frames: 1 },
  plants: { file: "props/plants.png", frames: 4 },
  cooler: { file: "props/water-cooler.png", frames: 3 },
  coffee: { file: "props/coffee-machine.png", frames: 4 },
  fridge: { file: "props/fridge.png", frames: 1 },
  /** Left end, sink, right end: drawn whole, 3 tiles wide. */
  counter: { file: "props/counter.png", frames: 1 },
  clock: { file: "props/clock.png", frames: 4 },
  painting: { file: "props/painting.png", frames: 1 },
  /** With notes, blank. */
  whiteboard: { file: "props/whiteboard.png", frames: 2 },
  server: { file: "props/server-rack.png", frames: 4 },
  printer: { file: "props/printer.png", frames: 4 },
  armchair: { file: "props/armchair.png", frames: 2 },
  sofa: { file: "props/sofa.png", frames: 1 },
  rug: { file: "props/rug.png", frames: 1 },
  door: { file: "props/door.png", frames: 2 },
  window: { file: "props/window.png", frames: 1 },
} as const;

/** Frame `i` of a horizontal strip as CSS background properties. */
export function frameStyle(url: string, i: number, frames: number): React.CSSProperties {
  return {
    backgroundImage: `url(${url})`,
    backgroundSize: `${frames * 100}% 100%`,
    backgroundPosition: frames > 1 ? `${(i / (frames - 1)) * 100}% 0` : "0 0",
  };
}

/** Cell (col, row) of a grid sheet as CSS background properties. */
export function cellStyle(url: string, col: number, row: number, cols: number, rows: number): React.CSSProperties {
  return {
    backgroundImage: `url(${url})`,
    backgroundSize: `${cols * 100}% ${rows * 100}%`,
    backgroundPosition: `${cols > 1 ? (col / (cols - 1)) * 100 : 0}% ${rows > 1 ? (row / (rows - 1)) * 100 : 0}%`,
  };
}

/**
 * One cell of a sheet cut out as its own image (a data URL), so a floor or
 * wall tile can repeat as a CSS background. Undefined until it's ready or
 * when the sheet isn't there.
 */
export function useTile(sheet: Grid, col: number, row = 0): string | undefined {
  const url = officeAsset(sheet.file);
  const [tile, setTile] = useState<string | undefined>(undefined);
  useEffect(() => {
    if (!url) return;
    const img = new Image();
    img.onload = () => {
      const w = Math.floor(img.naturalWidth / sheet.cols);
      const h = Math.floor(img.naturalHeight / sheet.rows);
      const canvas = document.createElement("canvas");
      canvas.width = w;
      canvas.height = h;
      const ctx = canvas.getContext("2d");
      if (!ctx) return;
      ctx.imageSmoothingEnabled = false;
      ctx.drawImage(img, col * w, row * h, w, h, 0, 0, w, h);
      setTile(canvas.toDataURL());
    };
    img.src = url;
  }, [url, sheet.cols, sheet.rows, col, row]);
  return tile;
}

/** Every office slot, for the design doc and checks. */
export function officeSlots(): string[] {
  return [
    ...Object.values(SHEETS).map((s) => s.file),
    ...Array.from({ length: 12 }, (_, i) => personFile(i)),
    COORDINATOR_FILE,
    ...Object.values(PROPS).map((p) => p.file),
    "ui/wall-screen.png",
    "ui/reception.png",
    "ui/button.png",
    "ui/button-primary.png",
  ];
}

/** CSS variables and classes for the office skins that exist. */
export function officeSkin(): { vars: Record<string, string>; classes: string[] } {
  const vars: Record<string, string> = {};
  const classes: string[] = [];
  for (const [name, varName, file] of [
    ["has-wall-screen", "--office-screen", "ui/wall-screen.png"],
    ["has-reception", "--office-reception", "ui/reception.png"],
    ["has-nameplate", "--office-plate", "ui/nameplate.png"],
    ["has-key", "--office-key", "ui/button.png"],
    ["has-key-primary", "--office-key-primary", "ui/button-primary.png"],
  ] as const) {
    const url = officeAsset(file);
    if (url) {
      vars[varName] = `url(${url})`;
      classes.push(name);
    }
  }
  return { vars, classes };
}
