// The office scene's floor plan, in tiles (docs/design/OFFICE_ASSET_PROMPT.md).
//
// The stage is 30 × 16.875 tiles (16:9). The main display hangs on the wall
// in the middle, the console is the reception desk at the bottom, desks fill
// 12 fixed spots (6 left, 6 right), and people walk the aisles, found by a
// small grid search that keeps them off furniture.

export const COLS = 30;
export const ROWS = 16.875;

export interface Point {
  x: number;
  y: number;
}

/** Converts tile coordinates to stage percentages. */
export const pctX = (x: number) => (x / COLS) * 100;
export const pctY = (y: number) => (y / ROWS) * 100;

/** A rectangle in tiles: [x, y, width, height]. */
export type Rect = readonly [number, number, number, number];

/** The back wall across the top. */
export const WALL_HEIGHT = 2.2;
/** The main walkway between the work areas and the bottom of the room. */
export const CORRIDOR_Y = 11.0;

/** Where things are, in tiles. */
// Sizes follow the art (docs/design/OFFICE_ASSET_PROMPT.md): a 1×2-tile
// prop is drawn 1×2 tiles, so pixels are never squashed.
export const PLACES = {
  mainDisplay: [9.3, 2.1, 11.4, 8.36] as Rect,
  console: [10.05, 11.64, 9.9, 4.56] as Rect,
  shelf: [0.2, 12.3, 2.0, 3.0] as Rect,
  cabinet: [28.3, 12.3, 1.5, 3.0] as Rect,
  door: [3.0, 15.0, 2.0, 2.0] as Rect,
  counter: [5.0, 14.8, 3.0, 1.0] as Rect,
  coffee: [5.05, 14.15, 1.0, 1.0] as Rect,
  cooler: [8.0, 13.8, 1.0, 2.0] as Rect,
  fridge: [9.0, 13.8, 1.0, 2.0] as Rect,
  rug: [20.9, 12.6, 4.0, 3.0] as Rect,
  sofa: [21.4, 12.75, 3.0, 1.0] as Rect,
  armchair: [21.0, 14.6, 1.0, 1.0] as Rect,
  whiteboard: [24.9, 11.75, 3.0, 2.0] as Rect,
  server: [29.0, 5.6, 1.0, 2.0] as Rect,
  printer: [0.25, 6.2, 1.0, 1.0] as Rect,
  plants: [
    [0.25, 2.4, 1, 2],
    [29.0, 2.4, 1, 2],
    [20.05, 14.7, 1, 2],
    [26.3, 14.6, 1, 2],
  ] as Rect[],
  windows: [
    [1.4, 1.12, 2, 1],
    [5.6, 1.12, 2, 1],
    [22.4, 1.12, 2, 1],
    [26.6, 1.12, 2, 1],
  ] as Rect[],
  clock: [14.5, 1.12, 1, 1] as Rect,
  painting: [16.8, 1.12, 2, 1] as Rect,
};

/** Where people stand to use something. */
export const SPOTS = {
  door: { x: 4.0, y: 17.6 },
  doorInside: { x: 4.0, y: 15.4 },
  coffee: { x: 5.55, y: 14.05 },
  cooler: { x: 8.5, y: 13.75 },
  sofa: { x: 22.9, y: 13.6 },
  lounge: { x: 23.4, y: 15.0 },
  whiteboard: { x: 26.4, y: 14.25 },
} satisfies Record<string, Point>;

/** Spots idle people wander to. */
export const WANDER_SPOTS: (keyof typeof SPOTS)[] = ["coffee", "cooler", "sofa", "lounge"];

// ------------------------------------------------------------------- desks

export interface Slot {
  index: number;
  side: "left" | "right";
  /** The desk module's top-left corner; a module is 2 × 2 tiles. */
  x: number;
  y: number;
  /**
   * "down": the person sits behind the desk facing you (the monitor's back
   * is to you); "up": they sit in front of it with their back to you and
   * the screen shows. Rows alternate, as in a real office.
   */
  facing: "down" | "up";
  /** Where the person sits (their feet). */
  seat: Point;
}

/** Rows: facing you, facing the screens, facing you. Aisles run above the
 *  "down" rows and below the "up" row, so every chair can be reached. */
const ROW_Y = [2.85, 5.05, 7.75];
const ROW_FACING: Slot["facing"][] = ["down", "up", "down"];
const LEFT_X = { inner: 5.6, outer: 1.6 };
const RIGHT_X = { inner: 22.4, outer: 26.4 };

/**
 * The 12 desk spots, in the order they fill: alternating sides like the
 * monitors did (seat 1 left, seat 2 right…), and on each side top to bottom,
 * the column next to the main display first.
 */
export const SLOTS: Slot[] = (() => {
  const perSide = (side: "left" | "right") => {
    const xs = side === "left" ? LEFT_X : RIGHT_X;
    const out: { x: number; y: number; facing: Slot["facing"] }[] = [];
    ROW_Y.forEach((y, row) => {
      out.push({ x: xs.inner, y, facing: ROW_FACING[row] }, { x: xs.outer, y, facing: ROW_FACING[row] });
    });
    return out;
  };
  const left = perSide("left");
  const right = perSide("right");
  const slots: Slot[] = [];
  for (let i = 0; i < 6; i++) {
    for (const [side, list] of [
      ["left", left],
      ["right", right],
    ] as const) {
      const { x, y, facing } = list[i];
      slots.push({ index: slots.length, side, x, y, facing, seat: { x: x + 1, y: facing === "down" ? y + 0.5 : y + 1.95 } });
    }
  }
  return slots;
})();

/** The desk part of a module, which people can't walk through. */
export const deskBlock = (s: Slot): Rect =>
  s.facing === "down" ? [s.x + 0.05, s.y + 0.3, 1.9, 1.45] : [s.x + 0.05, s.y + 0.45, 1.9, 0.85];

/** Where a visitor stands to talk to someone at a desk: beside it. */
export const besideSeat = (s: Slot): Point => ({ x: s.x + 2.25, y: s.facing === "down" ? s.y + 0.65 : s.y + 1.95 });

// ------------------------------------------------------------- pathfinding

/** The walk grid: half-tile cells. */
const CELL = 0.5;
const GW = Math.ceil(COLS / CELL);
const GH = Math.ceil(ROWS / CELL) + 2; // room below the bottom edge for the door

function blockedRects(): Rect[] {
  return [
    [0, 0, COLS, WALL_HEIGHT],
    PLACES.mainDisplay,
    PLACES.console,
    PLACES.shelf,
    PLACES.cabinet,
    PLACES.counter,
    PLACES.fridge,
    PLACES.cooler,
    PLACES.whiteboard,
    PLACES.server,
    PLACES.printer,
    PLACES.armchair,
    ...PLACES.plants,
    ...SLOTS.map(deskBlock),
    // The bottom wall, except the doorway.
    [0, 16.4, PLACES.door[0], 3],
    [PLACES.door[0] + PLACES.door[2], 16.4, COLS, 3],
  ];
}

let grid: boolean[] | null = null;

/** Whether a cell can be walked on (computed once). */
function walkable(cx: number, cy: number): boolean {
  if (!grid) {
    grid = new Array(GW * GH).fill(true);
    for (const [rx, ry, rw, rh] of blockedRects()) {
      for (let y = Math.floor(ry / CELL); y < Math.ceil((ry + rh) / CELL); y++) {
        for (let x = Math.floor(rx / CELL); x < Math.ceil((rx + rw) / CELL); x++) {
          if (x >= 0 && y >= 0 && x < GW && y < GH) grid[y * GW + x] = false;
        }
      }
    }
  }
  return cx >= 0 && cy >= 0 && cx < GW && cy < GH && grid[cy * GW + cx];
}

const cellOf = (p: Point) => ({ x: Math.min(GW - 1, Math.max(0, Math.floor(p.x / CELL))), y: Math.min(GH - 1, Math.max(0, Math.floor(p.y / CELL))) });
const centerOf = (cx: number, cy: number): Point => ({ x: (cx + 0.5) * CELL, y: (cy + 0.5) * CELL });

/** The nearest walkable cell to a point (people sit or stand at the edge of furniture). */
function nearestOpen(p: Point): { x: number; y: number } {
  const start = cellOf(p);
  if (walkable(start.x, start.y)) return start;
  for (let r = 1; r < 8; r++) {
    for (let dy = -r; dy <= r; dy++) {
      for (let dx = -r; dx <= r; dx++) {
        if (Math.max(Math.abs(dx), Math.abs(dy)) !== r) continue;
        if (walkable(start.x + dx, start.y + dy)) return { x: start.x + dx, y: start.y + dy };
      }
    }
  }
  return start;
}

/**
 * A walking route from `from` to `to` as corner points (axis-aligned
 * segments), ending exactly at `to`. A* on the half-tile grid with a cost for
 * turning, so routes are L-shaped and follow the aisles.
 */
export function findPath(from: Point, to: Point): Point[] {
  const s = nearestOpen(from);
  const g = nearestOpen(to);
  const key = (x: number, y: number, d: number) => (y * GW + x) * 4 + d;
  const dirs = [
    [1, 0],
    [-1, 0],
    [0, 1],
    [0, -1],
  ];
  const best = new Map<number, number>();
  const prev = new Map<number, number>();
  // A small binary heap of [f, cost, x, y, dir, key].
  const open: [number, number, number, number, number, number][] = [];
  const push = (n: [number, number, number, number, number, number]) => {
    open.push(n);
    let i = open.length - 1;
    while (i > 0) {
      const p = (i - 1) >> 1;
      if (open[p][0] <= open[i][0]) break;
      [open[p], open[i]] = [open[i], open[p]];
      i = p;
    }
  };
  const pop = () => {
    const top = open[0];
    const last = open.pop() as (typeof open)[number];
    if (open.length) {
      open[0] = last;
      let i = 0;
      for (;;) {
        const l = i * 2 + 1;
        const r = l + 1;
        let m = i;
        if (l < open.length && open[l][0] < open[m][0]) m = l;
        if (r < open.length && open[r][0] < open[m][0]) m = r;
        if (m === i) break;
        [open[m], open[i]] = [open[i], open[m]];
        i = m;
      }
    }
    return top;
  };
  const h = (x: number, y: number) => Math.abs(x - g.x) + Math.abs(y - g.y);
  for (let d = 0; d < 4; d++) {
    const k = key(s.x, s.y, d);
    best.set(k, 0);
    push([h(s.x, s.y), 0, s.x, s.y, d, k]);
  }
  let end: number | null = null;
  let guard = 0;
  while (open.length && guard++ < 20000) {
    const [, cost, x, y, d, k] = pop();
    if (cost > (best.get(k) ?? Infinity)) continue;
    if (x === g.x && y === g.y) {
      end = k;
      break;
    }
    dirs.forEach(([dx, dy], nd) => {
      const nx = x + dx;
      const ny = y + dy;
      if (!walkable(nx, ny)) return;
      const nc = cost + 1 + (nd === d ? 0 : 2.5);
      const nk = key(nx, ny, nd);
      if (nc < (best.get(nk) ?? Infinity)) {
        best.set(nk, nc);
        prev.set(nk, k);
        push([nc + h(nx, ny), nc, nx, ny, nd, nk]);
      }
    });
  }
  if (end === null) return [to];
  // Walk back, then keep only the corners.
  const cells: Point[] = [];
  for (let k: number | undefined = end; k !== undefined; k = prev.get(k)) {
    const cell = Math.floor(k / 4);
    cells.push(centerOf(cell % GW, Math.floor(cell / GW)));
  }
  cells.reverse();
  const corners: Point[] = [];
  for (let i = 1; i < cells.length - 1; i++) {
    const a = cells[i - 1];
    const b = cells[i];
    const c = cells[i + 1];
    if ((a.x === b.x) !== (b.x === c.x) || (a.y === b.y) !== (b.y === c.y)) corners.push(b);
  }
  // Leave the start along the first leg; finish exactly on the target.
  const route = [...corners];
  if (cells.length > 1) route.push(cells[cells.length - 1]);
  route.push(to);
  return dedupe(route);
}

function dedupe(points: Point[]): Point[] {
  return points.filter((p, i) => i === 0 || Math.hypot(p.x - points[i - 1].x, p.y - points[i - 1].y) > 0.01);
}

// ------------------------------------------------------------------ people

/** The look of a placeholder person (until the sprite sheets exist). */
export interface Look {
  skin: string;
  hair: string;
  shirt: string;
  pants: string;
  /** Hair shape for the placeholder. */
  style: "afro" | "short" | "bob" | "parted" | "undercut" | "grey" | "hijab" | "locs" | "braid" | "beanie" | "silver" | "cap";
  extra?: "glasses" | "headphones" | "watch" | "earrings";
}

/** The 12 people of docs/design/OFFICE_ASSET_PROMPT.md, as placeholder colours. */
export const PEOPLE: Look[] = [
  { skin: "#6b4226", hair: "#1d1410", shirt: "#d9a441", pants: "#3b3f58", style: "afro", extra: "glasses" },
  { skin: "#f1c9a5", hair: "#b5532b", shirt: "#3f8a4a", pants: "#2e3f63", style: "short", extra: "headphones" },
  { skin: "#e8c39e", hair: "#15161c", shirt: "#2e3f63", pants: "#22252e", style: "bob" },
  { skin: "#a8744f", hair: "#22170f", shirt: "#8fb8e8", pants: "#4a4f63", style: "parted" },
  { skin: "#dcae8a", hair: "#e36aa5", shirt: "#4f6fa8", pants: "#2c2f3a", style: "undercut" },
  { skin: "#e5b892", hair: "#b8b8b8", shirt: "#7a5038", pants: "#3a3a3a", style: "grey" },
  { skin: "#c98f66", hair: "#2e8b86", shirt: "#efe6d2", pants: "#5a3a2a", style: "hijab", extra: "watch" },
  { skin: "#4e301c", hair: "#1a120c", shirt: "#e0895a", pants: "#2e2e36", style: "locs" },
  { skin: "#f6d3b8", hair: "#c4471f", shirt: "#c84b5a", pants: "#3d5280", style: "braid" },
  { skin: "#c99668", hair: "#2a1c12", shirt: "#9a3b32", pants: "#30343f", style: "beanie" },
  { skin: "#f0cfb3", hair: "#d8dbe2", shirt: "#b23a3a", pants: "#1f2230", style: "silver", extra: "earrings" },
  { skin: "#b98a62", hair: "#1c140e", shirt: "#d8c7a4", pants: "#4b4f5c", style: "cap" },
];

/**
 * Gives each id one of `count` places, keeping what it already had and
 * giving newcomers the first free one, so nothing moves when another
 * screen comes or goes.
 */
export function assignStable(ids: string[], stored: Record<string, number>, count: number): Record<string, number> {
  const out: Record<string, number> = {};
  const used = new Set<number>();
  for (const id of ids) {
    const n = stored[id];
    if (Number.isInteger(n) && n >= 0 && n < count && !used.has(n)) {
      out[id] = n;
      used.add(n);
    }
  }
  for (const id of ids) {
    if (out[id] !== undefined) continue;
    let free = -1;
    for (let i = 0; i < count; i++) {
      if (!used.has(i)) {
        free = i;
        break;
      }
    }
    out[id] = free === -1 ? ids.indexOf(id) % count : free;
    used.add(out[id]);
  }
  return out;
}

/** Who sits at which screen (see `assignStable`). */
export const assignPeople = (seatIds: string[], stored: Record<string, number>) => assignStable(seatIds, stored, PEOPLE.length);

/** Which desk spot each screen has (see `assignStable`). */
export const assignDesks = (seatIds: string[], stored: Record<string, number>) => assignStable(seatIds, stored, SLOTS.length);

/** The next person (not at another desk) after `current`, for "change look". */
export function nextPerson(current: number, taken: number[]): number {
  for (let step = 1; step <= PEOPLE.length; step++) {
    const n = (current + step) % PEOPLE.length;
    if (!taken.includes(n)) return n;
  }
  return current;
}
