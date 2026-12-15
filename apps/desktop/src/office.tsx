// The office scene: every agent screen is a person working at a desk
// (docs/design/OFFICE_ASSET_PROMPT.md). Desks fill fixed spots as screens
// are added; people walk in, work, wander to the coffee machine when idle,
// carry a folder to the screen work should be handed to, and gather at the
// whiteboard while a team plans. Everything is drawn with CSS placeholders
// until the art in src/assets/office/ exists.

import { useEffect, useMemo, useRef, useState } from "react";
import type { AgentStatus, DeskTask, Role, Seat } from "./api";
import { STATE_TEXT, screenState, seatTasks, tickerLine, type ScreenState } from "./command-center";
import {
  PERSON_ROWS,
  PERSON_SHEET,
  PROPS,
  SHEETS,
  cellStyle,
  frameStyle,
  officeAsset,
  personFile,
  useTile,
} from "./office-assets";
import {
  PEOPLE,
  PLACES,
  SLOTS,
  SPOTS,
  WALL_HEIGHT,
  WANDER_SPOTS,
  assignDesks,
  assignPeople,
  besideSeat,
  findPath,
  nextPerson,
  pctX,
  pctY,
  type Point,
  type Rect,
  type Slot,
} from "./office-layout";
import { ROLE_BADGES, assetUrl } from "./scene-manifest";

const box = ([x, y, w, h]: Rect): React.CSSProperties => ({
  left: `${pctX(x)}%`,
  top: `${pctY(y)}%`,
  width: `${pctX(w)}%`,
  height: `${pctY(h)}%`,
});

const PEOPLE_KEY = "continuum.people";
const DESKS_KEY = "continuum.desks";

function load(key: string): Record<string, number> {
  try {
    return JSON.parse(localStorage.getItem(key) ?? "{}") as Record<string, number>;
  } catch {
    return {};
  }
}
const loadPeople = () => load(PEOPLE_KEY);

// ------------------------------------------------------------- the people

type Pose = "walk" | "sit" | "stand" | "celebrate" | "think";
type Dir = "down" | "up" | "left" | "right";
type Bubble = "typing" | "routing" | "zz" | "wait" | "done" | "fail" | "ask" | "coffee" | "think" | null;

export interface SeatInput {
  id: string;
  slot: Slot;
  person: number;
  status: ScreenState;
  /** The screen this one's work should be handed to (a pending handoff). */
  handoffTo: string | null;
  /** This screen coordinates a team run that is planning. */
  planning: boolean;
}

interface Goal {
  key: string;
  kind: "desk" | "spot" | "visit" | "out";
  point: Point;
  pose: Pose;
  face: Dir;
  bubble: Bubble;
  carrying: boolean;
}

interface Actor {
  id: string;
  person: number;
  x: number;
  y: number;
  route: Point[];
  goalKey: string;
  pose: Pose;
  dir: Dir;
  bubble: Bubble;
  carrying: boolean;
  /** Outside the room (not drawn). */
  gone: boolean;
  /** The screen was removed: the person leaves for good. */
  removed: boolean;
  /** New people come in once their desk has arrived. */
  spawnAt: number;
  wander: { spot: keyof typeof SPOTS; until: number } | null;
  nextWander: number;
  celebrateUntil: number;
  lastStatus: ScreenState | null;
}

const SPEED = 3.0; // tiles per second
const rand = (a: number, b: number) => a + Math.random() * (b - a);

const BUBBLE_FOR: Partial<Record<ScreenState, Bubble>> = {
  working: "typing",
  routing: "routing",
  waiting: "zz",
  blocked: "wait",
  done: "done",
  failed: "fail",
  handoff: "ask",
};

/**
 * Decides where everyone should be and moves them there. Pure state; the
 * scene reads it every animation frame.
 */
export class OfficeSim {
  actors = new Map<string, Actor>();
  private inputs = new Map<string, SeatInput>();
  private started = false;
  constructor(private onCast: (cast: { id: string; person: number }[]) => void) {}

  update(inputs: SeatInput[], now: number) {
    const ids = new Set(inputs.map((i) => i.id));
    let changed = false;
    for (const inp of inputs) {
      this.inputs.set(inp.id, inp);
      const a = this.actors.get(inp.id);
      if (!a) {
        // At launch everyone is already at work; later arrivals walk in.
        const atDesk = !this.started && inp.status !== "offline";
        this.actors.set(inp.id, {
          id: inp.id,
          person: inp.person,
          x: atDesk ? inp.slot.seat.x : SPOTS.door.x,
          y: atDesk ? inp.slot.seat.y : SPOTS.door.y,
          route: [],
          goalKey: atDesk ? "desk" : "",
          pose: "sit",
          dir: "up",
          bubble: null,
          carrying: false,
          gone: !atDesk,
          removed: false,
          spawnAt: this.started ? now + 1300 : now,
          wander: null,
          nextWander: now + rand(15000, 45000),
          celebrateUntil: 0,
          lastStatus: inp.status,
        });
        changed = true;
      } else {
        if (a.person !== inp.person) changed = true;
        a.person = inp.person;
        a.removed = false;
      }
    }
    for (const a of this.actors.values()) {
      if (!ids.has(a.id)) {
        a.removed = true;
        this.inputs.delete(a.id);
      }
    }
    this.started = true;
    if (changed) this.emitCast();
  }

  private emitCast() {
    this.onCast([...this.actors.values()].map((a) => ({ id: a.id, person: a.person })));
  }

  private goal(a: Actor, inp: SeatInput | undefined, now: number): Goal {
    if (!inp || inp.status === "offline") {
      return { key: "out", kind: "out", point: SPOTS.door, pose: "walk", face: "down", bubble: null, carrying: false };
    }
    if (inp.planning) {
      return { key: "whiteboard", kind: "spot", point: SPOTS.whiteboard, pose: "think", face: "up", bubble: "think", carrying: false };
    }
    if (inp.status === "handoff" && inp.handoffTo) {
      const target = this.inputs.get(inp.handoffTo);
      if (target) {
        return {
          key: `visit:${target.id}`,
          kind: "visit",
          point: besideSeat(target.slot),
          pose: "stand",
          face: "left",
          bubble: "ask",
          carrying: true,
        };
      }
    }
    if (inp.status === "idle") {
      const atDesk = a.goalKey === "desk" && a.route.length === 0 && !a.gone;
      if (!a.wander && atDesk && now >= a.nextWander) {
        a.wander = { spot: WANDER_SPOTS[Math.floor(Math.random() * WANDER_SPOTS.length)], until: Infinity };
      }
      if (a.wander && now < a.wander.until) {
        const spot = a.wander.spot;
        return {
          key: `wander:${spot}`,
          kind: "spot",
          point: SPOTS[spot],
          pose: "stand",
          face: "down",
          bubble: spot === "coffee" || spot === "cooler" ? "coffee" : null,
          carrying: false,
        };
      }
      if (a.wander) {
        a.wander = null;
        a.nextWander = now + rand(25000, 70000);
      }
    } else if (a.wander) {
      a.wander = null;
      a.nextWander = now + rand(25000, 70000);
    }
    const celebrating = now < a.celebrateUntil;
    return {
      key: "desk",
      kind: "desk",
      point: inp.slot.seat,
      pose: celebrating ? "celebrate" : "sit",
      face: celebrating || inp.slot.facing === "down" ? "down" : "up",
      bubble: celebrating ? "done" : (BUBBLE_FOR[inp.status] ?? null),
      carrying: false,
    };
  }

  tick(now: number, dt: number) {
    for (const a of [...this.actors.values()]) {
      const inp = this.inputs.get(a.id);
      if (inp && a.lastStatus && inp.status === "done" && (a.lastStatus === "working" || a.lastStatus === "routing")) {
        a.celebrateUntil = now + 2200;
      }
      a.lastStatus = inp?.status ?? a.lastStatus;
      const goal = this.goal(a, inp, now);
      if (a.gone) {
        if (goal.kind === "out") {
          if (a.removed) {
            this.actors.delete(a.id);
            this.emitCast();
          }
          continue;
        }
        if (now < a.spawnAt) continue;
        a.gone = false;
        a.x = SPOTS.door.x;
        a.y = SPOTS.door.y;
        a.goalKey = "";
      }
      if (goal.key !== a.goalKey) {
        a.goalKey = goal.key;
        a.route = findPath({ x: a.x, y: a.y }, goal.point);
      }
      if (a.route.length) {
        let budget = SPEED * dt;
        while (budget > 0 && a.route.length) {
          const next = a.route[0];
          const dx = next.x - a.x;
          const dy = next.y - a.y;
          const dist = Math.hypot(dx, dy);
          if (dist > 0.001) a.dir = Math.abs(dx) > Math.abs(dy) ? (dx > 0 ? "right" : "left") : dy > 0 ? "down" : "up";
          if (dist <= budget) {
            a.x = next.x;
            a.y = next.y;
            a.route.shift();
            budget -= dist;
          } else {
            a.x += (dx / dist) * budget;
            a.y += (dy / dist) * budget;
            budget = 0;
          }
        }
        a.pose = "walk";
        a.carrying = goal.carrying;
        a.bubble = null;
        if (a.route.length === 0 && goal.kind === "out") {
          a.gone = true;
        }
        continue;
      }
      // Arrived.
      if (goal.kind === "out") {
        a.gone = true;
        continue;
      }
      if (a.wander && a.wander.until === Infinity && goal.key.startsWith("wander:")) {
        a.wander.until = now + rand(6000, 11000);
      }
      a.pose = goal.pose;
      a.dir = goal.face;
      a.bubble = goal.bubble;
      a.carrying = goal.carrying;
    }
  }
}

/** Which cell of a person's sprite sheet shows now. */
function personCell(a: Actor, now: number): [number, number] {
  const t = now / 1000;
  switch (a.pose) {
    case "walk":
      return [
        Math.floor(t * 8) % 4,
        a.dir === "down" ? PERSON_ROWS.walkDown : a.dir === "left" ? PERSON_ROWS.walkLeft : a.dir === "right" ? PERSON_ROWS.walkRight : PERSON_ROWS.walkUp,
      ];
    case "sit":
      return [a.bubble === "typing" ? Math.floor(t * 6) % 4 : 0, a.dir === "down" ? PERSON_ROWS.sitFront : PERSON_ROWS.sitBack];
    case "celebrate":
      return [Math.floor(t * 4) % 2, PERSON_ROWS.celebrateThink];
    case "think":
      return [2 + (Math.floor(t * 2) % 2), PERSON_ROWS.celebrateThink];
    default:
      return [Math.floor(t * 2) % 2, PERSON_ROWS.idleWave];
  }
}

const BUBBLE_GLYPH: Record<Exclude<Bubble, null>, string> = {
  typing: "•••",
  routing: "⇄",
  zz: "z",
  wait: "⇠",
  done: "✓",
  fail: "!",
  ask: "?",
  coffee: "☕",
  think: "…",
};
const BUBBLE_FRAME: Record<Exclude<Bubble, null>, number> = {
  typing: 0,
  think: 3,
  done: 4,
  fail: 5,
  ask: 6,
  zz: 7,
  wait: 7,
  coffee: 8,
  routing: 9,
};

/** A placeholder person: head, hair, body and legs in their colours. */
function PlaceholderPerson({ n }: { n: number }) {
  const look = PEOPLE[n] ?? PEOPLE[0];
  return (
    <div
      className={`pp hair-${look.style} ${look.extra ? `extra-${look.extra}` : ""}`}
      style={
        {
          "--skin": look.skin,
          "--hair": look.hair,
          "--shirt": look.shirt,
          "--pants": look.pants,
        } as React.CSSProperties
      }
    >
      <i className="pp-legs" />
      <i className="pp-body" />
      <i className="pp-arms" />
      <i className="pp-head" />
      <i className="pp-face" />
      <i className="pp-hair" />
      {look.extra && <i className="pp-extra" />}
    </div>
  );
}

// ------------------------------------------------------------------ scene

export interface OfficeProps {
  seats: Seat[];
  roles: Role[];
  agents: AgentStatus[] | null;
  tasks: DeskTask[];
  selectedSeat: string | null;
  /** Screens the orchestrator suggests handing work to. */
  targets: string[];
  /** Pending handoffs: whose work should go to whom. */
  handoffs: { from: string; to: string }[];
  /** Screens coordinating a team run that's planning. */
  planning: string[];
  /** The screen working on a project task (not a desk task). */
  working: string | null;
  canAdd: boolean;
  paused: boolean;
  /** The screens have loaded: who's there now was there at launch. */
  ready: boolean;
  onSelect: (id: string) => void;
  onEdit: (seat: Seat) => void;
  onAdd: () => void;
  onShelf: () => void;
  onCabinet: () => void;
}

export function OfficeScene(props: OfficeProps) {
  // Who sits where, kept per screen.
  const [stored, setStored] = useState<Record<string, number>>(loadPeople);
  const seatIds = props.seats.map((s) => s.id).join(",");
  const people = useMemo(() => assignPeople(props.seats.map((s) => s.id), stored), [seatIds, stored]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    localStorage.setItem(PEOPLE_KEY, JSON.stringify({ ...stored, ...people }));
  }, [people, stored]);
  const changePerson = (id: string) => {
    const taken = Object.entries(people)
      .filter(([k]) => k !== id)
      .map(([, v]) => v);
    setStored({ ...stored, ...people, [id]: nextPerson(people[id] ?? 0, taken) });
  };

  // Which desk each screen has, kept as screens come and go.
  const desks = useMemo(() => assignDesks(props.seats.map((s) => s.id), load(DESKS_KEY)), [seatIds]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    // Only screens that exist keep a desk; a removed screen's spot frees up.
    localStorage.setItem(DESKS_KEY, JSON.stringify(desks));
  }, [desks]);

  const views = props.seats.slice(0, SLOTS.length).map((seat) => {
    const tasks = seatTasks(props.tasks, seat);
    const latest = tasks[tasks.length - 1];
    const agent = props.agents?.find((a) => a.id === seat.agent);
    const status: ScreenState = props.working === seat.id ? "working" : screenState(latest, agent);
    return {
      seat,
      slot: SLOTS[desks[seat.id] ?? 0],
      status,
      role: props.roles.find((r) => r.id === seat.role_id),
      ticker: latest ? tickerLine(latest.events) || latest.request : "",
    };
  });

  // New desks are delivered (the first screens at launch are just there).
  const known = useRef<Set<string> | null>(null);
  const [arriving, setArriving] = useState<string[]>([]);
  useEffect(() => {
    if (!props.ready) return;
    const ids = props.seats.map((s) => s.id);
    if (known.current) {
      const fresh = ids.filter((id) => !known.current?.has(id));
      if (fresh.length) {
        setArriving((prev) => [...prev, ...fresh]);
        window.setTimeout(() => setArriving((prev) => prev.filter((id) => !fresh.includes(id))), 1400);
      }
    }
    known.current = new Set(ids);
  }, [seatIds, props.ready]); // eslint-disable-line react-hooks/exhaustive-deps

  // The people, moved every animation frame without re-rendering React.
  const [cast, setCast] = useState<{ id: string; person: number }[]>([]);
  const sim = useRef<OfficeSim | null>(null);
  if (!sim.current) sim.current = new OfficeSim(setCast);
  const inputs: SeatInput[] = views.map((v) => ({
    id: v.seat.id,
    slot: v.slot,
    person: people[v.seat.id] ?? 0,
    status: v.status,
    handoffTo: props.handoffs.find((h) => h.from === v.seat.id)?.to ?? null,
    planning: props.planning.includes(v.seat.id),
  }));
  const inputKey = JSON.stringify(inputs.map((i) => [i.id, i.person, i.status, i.handoffTo, i.planning, i.slot.index]));
  useEffect(() => {
    if (props.ready) sim.current?.update(inputs, performance.now());
  }, [inputKey, props.ready]); // eslint-disable-line react-hooks/exhaustive-deps

  const doorRef = useRef<HTMLDivElement | null>(null);
  const els = useRef(new Map<string, { root: HTMLDivElement | null; sprite: HTMLDivElement | null; bubble: HTMLDivElement | null }>());
  const selectedRef = useRef(props.selectedSeat);
  selectedRef.current = props.selectedSeat;
  useEffect(() => {
    if (props.paused) return;
    let frame = 0;
    let last = performance.now();
    const loop = (now: number) => {
      const dt = Math.min(0.1, (now - last) / 1000);
      last = now;
      const s = sim.current;
      if (s) {
        s.tick(now, dt);
        for (const a of s.actors.values()) {
          const el = els.current.get(a.id);
          if (!el?.root) continue;
          const root = el.root;
          root.style.left = `${pctX(a.x - 0.5)}%`;
          root.style.top = `${pctY(a.y - 1.5)}%`;
          root.style.zIndex = String(100 + Math.round(a.y * 10));
          const cls = `person pose-${a.pose} dir-${a.dir}${a.carrying ? " carrying" : ""}${a.gone ? " gone" : ""}${a.bubble === "typing" ? " typing" : ""}${selectedRef.current === a.id ? " chosen" : ""}`;
          if (root.className !== cls) root.className = cls;
          if (el.sprite) {
            const url = officeAsset(personFile(a.person));
            if (url) {
              const [col, row] = personCell(a, now);
              Object.assign(el.sprite.style, cellStyle(url, col, row, PERSON_SHEET.cols, PERSON_SHEET.rows));
            }
          }
          if (el.bubble) {
            const b = a.gone ? null : a.bubble;
            const want = b ?? "";
            const bubbleArt = officeAsset(SHEETS.bubbles.file);
            if (b === "typing" && bubbleArt && el.bubble.dataset.kind === "typing") {
              Object.assign(el.bubble.style, frameStyle(bubbleArt, Math.floor(now / 333) % 3, SHEETS.bubbles.cols));
            }
            if (el.bubble.dataset.kind !== want) {
              el.bubble.dataset.kind = want;
              el.bubble.className = `person-bubble ${b ? `b-${b}` : "hidden"}`;
              const art = officeAsset(SHEETS.bubbles.file);
              if (b && art) {
                el.bubble.textContent = "";
                Object.assign(el.bubble.style, frameStyle(art, BUBBLE_FRAME[b], SHEETS.bubbles.cols));
              } else {
                el.bubble.textContent = b ? BUBBLE_GLYPH[b] : "";
              }
            }
          }
        }
        // The door opens while someone is passing through it.
        const door = doorRef.current;
        if (door) {
          const near = [...s.actors.values()].some((a) => !a.gone && Math.abs(a.x - SPOTS.doorInside.x) < 1.3 && a.y > SPOTS.doorInside.y - 1);
          const want = near ? "open" : "";
          if (door.dataset.open !== want) {
            door.dataset.open = want;
            const art = officeAsset(PROPS.door.file);
            if (art) Object.assign(door.style, frameStyle(art, near ? 1 : 0, PROPS.door.frames));
          }
        }
      }
      frame = requestAnimationFrame(loop);
    };
    frame = requestAnimationFrame(loop);
    return () => cancelAnimationFrame(frame);
  }, [props.paused]);

  // The "+" marks the spot the next screen will get.
  const taken = new Set(Object.values(desks));
  const next = props.canAdd ? SLOTS.find((s) => !taken.has(s.index)) : undefined;
  const folderArt = officeAsset(SHEETS.folder.file);
  return (
    <div className="office" aria-label="The office">
      <Room onShelf={props.onShelf} onCabinet={props.onCabinet} doorRef={doorRef} />
      {views.map((v) => (
        <Desk
          key={v.seat.id}
          view={v}
          person={people[v.seat.id] ?? 0}
          selected={props.selectedSeat === v.seat.id}
          target={props.targets.includes(v.seat.id)}
          arriving={arriving.includes(v.seat.id)}
          onSelect={() => props.onSelect(v.seat.id)}
          onEdit={() => props.onEdit(v.seat)}
          onPerson={() => changePerson(v.seat.id)}
        />
      ))}
      {next && (
        <button className="office-empty" style={box([next.x, next.y, 2, 2])} onClick={props.onAdd} title="Add an agent: a desk is delivered here">
          {officeAsset(SHEETS.emptySpot.file) ? (
            <span className="art anim-2" style={frameStyle(officeAsset(SHEETS.emptySpot.file) as string, 0, SHEETS.emptySpot.cols)} />
          ) : (
            <span className="plus">+</span>
          )}
          <span className="office-empty-label">ADD AGENT</span>
        </button>
      )}
      {cast.map(({ id, person }) => (
        <div
          key={id}
          className="person gone"
          ref={(root) => {
            const cur = els.current.get(id) ?? { root: null, sprite: null, bubble: null };
            els.current.set(id, { ...cur, root });
          }}
          onClick={() => props.onSelect(id)}
          title={props.seats.find((s) => s.id === id)?.label}
        >
          <i className="person-ring" />
          {officeAsset(personFile(person)) ? (
            <div
              className="person-sprite"
              ref={(sprite) => {
                const cur = els.current.get(id) ?? { root: null, sprite: null, bubble: null };
                els.current.set(id, { ...cur, sprite });
              }}
            />
          ) : (
            <PlaceholderPerson n={person} />
          )}
          <i className="person-folder" style={folderArt ? frameStyle(folderArt, 0, SHEETS.folder.cols) : undefined} />
          <div
            className="person-bubble hidden"
            ref={(bubble) => {
              const cur = els.current.get(id) ?? { root: null, sprite: null, bubble: null };
              els.current.set(id, { ...cur, bubble });
            }}
          />
        </div>
      ))}
    </div>
  );
}

// -------------------------------------------------------------- the room

/** A prop: its art when the file exists, otherwise a CSS placeholder. */
function Prop({ name, rect, file, frames = 1, frame = 0, animate = false, children }: {
  name: string;
  rect: Rect;
  file?: string;
  frames?: number;
  frame?: number;
  animate?: boolean;
  children?: React.ReactNode;
}) {
  const url = file ? officeAsset(file) : undefined;
  return (
    <div className={`office-prop ${name} ${url ? "has-art" : ""} ${url && animate && frames > 1 ? `anim-${frames}` : ""}`} style={{ ...box(rect), ...(url ? frameStyle(url, frame, frames) : {}) }}>
      {!url && children}
    </div>
  );
}

function Room({ onShelf, onCabinet, doorRef }: { onShelf: () => void; onCabinet: () => void; doorRef: React.RefObject<HTMLDivElement | null> }) {
  const wood = useTile(SHEETS.floors, 0);
  const wallPlain = useTile(SHEETS.walls, 0);
  const wallBase = useTile(SHEETS.walls, 1);
  const shelfArt = officeAsset(PROPS.bookshelf.file);
  const cabinetArt = officeAsset(PROPS.cabinet.file);
  const doorArt = officeAsset(PROPS.door.file);
  return (
    <>
      <div className={`office-floor ${wood ? "has-art" : ""}`} style={wood ? { backgroundImage: `url(${wood})` } : undefined} />
      <div
        className={`office-wall ${wallPlain && wallBase ? "has-art" : ""}`}
        style={{
          ...box([0, 0, 30, WALL_HEIGHT]),
          ...(wallPlain && wallBase
            ? {
                backgroundImage: `url(${wallBase}), url(${wallPlain})`,
                backgroundSize: "3.3333% 45.45%, 3.3333% 45.45%",
                backgroundPosition: "0 100%, 0 0",
                backgroundRepeat: "repeat-x, repeat",
              }
            : {}),
        }}
      />
      {PLACES.windows.map((r, i) => (
        <Prop key={`w${i}`} name="window" rect={r} file={PROPS.window.file} />
      ))}
      <Prop name="clock" rect={PLACES.clock} file={PROPS.clock.file} frames={PROPS.clock.frames} animate />
      <Prop name="painting" rect={PLACES.painting} file={PROPS.painting.file} />
      <Prop name="kitchen-floor" rect={[4.8, 13.6, 5.3, 2.4]} />
      <Prop name="rug" rect={PLACES.rug} file={PROPS.rug.file} />
      <Prop name="counter" rect={PLACES.counter} file={PROPS.counter.file} />
      <Prop name="coffee" rect={PLACES.coffee} file={PROPS.coffee.file} frames={PROPS.coffee.frames} animate>
        <i className="steam" />
      </Prop>
      <Prop name="cooler" rect={PLACES.cooler} file={PROPS.cooler.file} frames={PROPS.cooler.frames} animate />
      <Prop name="fridge" rect={PLACES.fridge} file={PROPS.fridge.file} />
      <Prop name="sofa" rect={PLACES.sofa} file={PROPS.sofa.file} />
      <Prop name="armchair" rect={PLACES.armchair} file={PROPS.armchair.file} frames={PROPS.armchair.frames} />
      <Prop name="whiteboard" rect={PLACES.whiteboard} file={PROPS.whiteboard.file} frames={PROPS.whiteboard.frames} />
      <Prop name="server" rect={PLACES.server} file={PROPS.server.file} frames={PROPS.server.frames} animate />
      <Prop name="printer" rect={PLACES.printer} file={PROPS.printer.file} frames={PROPS.printer.frames} animate />
      {PLACES.plants.map((r, i) => (
        <Prop key={`p${i}`} name={`plant plant-${i % 3}`} rect={r} file={PROPS.plants.file} frames={PROPS.plants.frames} frame={i % 4} />
      ))}
      <div
        ref={doorRef}
        className={`office-prop door ${doorArt ? "has-art" : ""}`}
        style={{ ...box(PLACES.door), ...(doorArt ? frameStyle(doorArt, 0, PROPS.door.frames) : {}) }}
      />
      <button
        className={`office-prop bookshelf hotspot-office ${shelfArt ? "has-art" : ""}`}
        style={{ ...box(PLACES.shelf), ...(shelfArt ? frameStyle(shelfArt, 0, 1) : {}) }}
        onClick={onShelf}
        aria-label="Open projects"
        title="Projects"
      />
      <button
        className={`office-prop cabinet hotspot-office ${cabinetArt ? "has-art" : ""}`}
        style={{ ...box(PLACES.cabinet), ...(cabinetArt ? frameStyle(cabinetArt, 0, 1) : {}) }}
        onClick={onCabinet}
        aria-label="Open access"
        title="Access"
      />
    </>
  );
}

// ------------------------------------------------------------------- desks

const SCREEN_FRAME: Record<ScreenState, (agent: string, t: number) => number> = {
  idle: () => 1,
  offline: () => 0,
  working: (agent, t) => (agent === "claude-code" ? 5 : 2 + (Math.floor(t * 3) % 3)),
  routing: (agent, t) => (agent === "claude-code" ? 5 : 2 + (Math.floor(t * 3) % 3)),
  handoff: () => 6,
  waiting: () => 6,
  blocked: () => 6,
  done: () => 7,
  failed: () => 8,
};

function Desk(props: {
  view: { seat: Seat; slot: Slot; status: ScreenState; role: Role | undefined; ticker: string };
  person: number;
  selected: boolean;
  target: boolean;
  arriving: boolean;
  onSelect: () => void;
  onEdit: () => void;
  onPerson: () => void;
}) {
  const { seat, slot, status, role, ticker } = props.view;
  const up = slot.facing === "up";
  const deskArt = officeAsset(up ? SHEETS.deskUp.file : SHEETS.deskDown.file);
  const screenArt = officeAsset(SHEETS.screens.file);
  const glowArt = officeAsset(SHEETS.glow.file);
  // The arrival strip ends on the facing-up desk, so only those rows use it.
  const arriveArt = up ? officeAsset(SHEETS.arrives.file) : undefined;
  const highlightArt = officeAsset(SHEETS.highlight.file);
  const badge = role ? assetUrl(ROLE_BADGES[role.category]) : undefined;
  const working = status === "working" || status === "routing";
  const title = `${seat.label} · ${role?.name ?? "General"} · ${STATE_TEXT[status]}${ticker ? `\n${ticker}` : ""}`;
  // A desk facing you stands in front of its person; a facing-up desk behind.
  const z = 100 + Math.round((up ? slot.y + 1.3 : slot.y + 1.75) * 10);
  return (
    <>
      <button
        className={`office-desk facing-${slot.facing} ${seat.agent} state-${status} ${deskArt ? "with-art" : ""} ${props.selected ? "chosen" : ""} ${props.target ? "handoff-target" : ""} ${props.arriving ? "arriving" : ""}`}
        style={{ ...box([slot.x, slot.y, 2, 2]), zIndex: z }}
        onClick={props.onSelect}
        aria-pressed={props.selected}
        aria-label={`${seat.label}, ${role?.name ?? "general"}, ${STATE_TEXT[status].toLowerCase()}`}
        title={title}
      >
        {props.arriving && arriveArt ? (
          <span className="art anim-6-once" style={frameStyle(arriveArt, 0, SHEETS.arrives.cols)} />
        ) : deskArt ? (
          <span className="art" style={frameStyle(deskArt, 0, 1)} />
        ) : (
          <>
            <i className="dk-desk" />
            <i className="dk-monitor" />
            <i className="dk-keyboard" />
            <i className="dk-mug" />
            <i className="dk-chair" />
          </>
        )}
        {up && !(props.arriving && arriveArt) && (
          <span
            className="dk-screen"
            style={screenArt ? frameStyle(screenArt, SCREEN_FRAME[status](seat.agent, performance.now() / 1000), SHEETS.screens.cols) : undefined}
          />
        )}
        {!up && working && glowArt && (
          <span className="dk-glow" style={frameStyle(glowArt, seat.agent === "claude-code" ? 3 : 1, SHEETS.glow.cols)} />
        )}
        {props.target && (
          <span className="dk-highlight" style={highlightArt ? frameStyle(highlightArt, 0, SHEETS.highlight.cols) : undefined}>
            {!highlightArt && <b className="dk-here">⇢ HERE?</b>}
          </span>
        )}
      </button>
      <div className={`office-plate ${props.selected ? "chosen" : ""}`} style={{ ...box([slot.x - 0.1, slot.y + 1.78, 2.2, 0.42]), zIndex: z + 1 }}>
        {badge && <img className="role-badge" src={badge} alt="" />}
        <span className={`plate-name ${seat.agent}`}>{seat.label.toUpperCase()}</span>
        <span className={`plate-state s-${status}`}>{STATE_TEXT[status]}</span>
        <button className="link tiny" onClick={props.onPerson} title="Change who sits here">
          ☺
        </button>
        <button className="link tiny" onClick={props.onEdit} title="Change this screen">
          ⚙
        </button>
      </div>
    </>
  );
}
