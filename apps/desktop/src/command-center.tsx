// The command center: one retro "screen" per agent seat, on a desk scene.
// Layout, slots and animation rules: docs/design/COMMAND_CENTER.md.

import { useEffect, useMemo, useState } from "react";
import {
  cc,
  errorText,
  type AgentStatus,
  type ModelCatalog,
  type DeskEvent,
  type DeskTask,
  type Role,
  type RoleCategory,
  type RoleDraft,
  type Seat,
} from "./api";
import {
  ACTIVITY,
  AVATARS,
  IDLE,
  MONITOR,
  OVERLAYS,
  ROLE_BADGES,
  STATUS,
  assetUrl,
  zoneStyle,
  type SheetSpec,
} from "./scene-manifest";
import { effortsFor, nearestEffort } from "./workbench";

export const AGENT_LABEL: Record<string, string> = { codex: "Codex", "claude-code": "Claude Code" };

export type ScreenState = "idle" | "routing" | "handoff" | "working" | "waiting" | "blocked" | "done" | "failed" | "offline";

// ------------------------------------------------------------------ sprites

/** 10×10 pixel avatars used until the generated avatar art is added. */
const SPRITES: Record<string, string[]> = {
  codex: [
    "...####...",
    "..#....#..",
    ".#.#..#.#.",
    ".#......#.",
    ".#.####.#.",
    "..#....#..",
    "...####...",
    ".##.##.##.",
    "#..####..#",
    "..#....#..",
  ],
  "claude-code": [
    "....##....",
    "....##....",
    ".#..##..#.",
    "..#.##.#..",
    "##########",
    "##########",
    "..#.##.#..",
    ".#..##..#.",
    "....##....",
    "....##....",
  ],
};

export function PixelAvatar({ agent, size = 6 }: { agent: string; size?: number }) {
  const url = assetUrl(AVATARS[agent as "codex"] ?? "");
  if (url) return <img className="avatar-img" src={url} alt="" style={{ width: size * 10, height: size * 10 }} />;
  const rows = SPRITES[agent] ?? SPRITES.codex;
  return (
    <div
      className={`sprite ${agent}`}
      aria-hidden
      style={{ gridTemplateColumns: `repeat(10, ${size}px)`, gridTemplateRows: `repeat(10, ${size}px)` }}
    >
      {rows.join("").split("").map((c, i) => (
        <span key={i} className={c === "#" ? "on" : ""} />
      ))}
    </div>
  );
}

/** Plays a sprite sheet if its file exists, otherwise the CSS placeholder. */
function Sheet({ spec, fallback }: { spec: SheetSpec; fallback: React.ReactNode }) {
  const url = assetUrl(spec.file);
  if (!url) return <>{fallback}</>;
  return (
    <div className="sheet">
      <img
        className="sheet-strip"
        src={url}
        alt=""
        style={
          spec.plays
            ? {
                // Play-once sheets stop ON the last frame: slide (frames - 1)
                // steps and hold, instead of sliding past the end.
                width: `${spec.frames * 100}%`,
                animationName: "cc-sheet-once",
                animationDuration: `${spec.ms}ms`,
                animationTimingFunction: `steps(${spec.frames - 1})`,
                animationIterationCount: spec.plays,
                animationFillMode: "forwards",
                ["--sheet-end" as string]: `${(-100 * (spec.frames - 1)) / spec.frames}%`,
              }
            : {
                width: `${spec.frames * 100}%`,
                animationDuration: `${spec.ms}ms`,
                animationTimingFunction: `steps(${spec.frames})`,
              }
        }
      />
    </div>
  );
}

/** CSS-only placeholder animations: transforms and opacity only. */
function Placeholder({ kind }: { kind: string }) {
  const bars = Array.from({ length: 6 }, (_, i) => <span key={i} style={{ animationDelay: `${i * 0.12}s` }} />);
  return <div className={`fx fx-${kind}`}>{bars}</div>;
}

// ------------------------------------------------------------------- screens

export function seatTasks(tasks: DeskTask[], seat: Seat): DeskTask[] {
  return tasks.filter((t) => t.seat_id === seat.id);
}

export function screenState(task: DeskTask | undefined, agent: AgentStatus | undefined): ScreenState {
  if (agent && agent.status !== "ready" && !task) return "offline";
  if (!task) return "idle";
  switch (task.state) {
    case "routing":
      return "routing";
    case "handoff":
      return "handoff";
    case "queued":
    case "running":
      return "working";
    case "waiting_agent":
      return "waiting";
    case "blocked":
      return "blocked";
    case "completed":
      return "done";
    case "failed":
    case "interrupted":
      return "failed";
    default:
      return "idle";
  }
}

export function tickerLine(events: DeskEvent[]): string {
  for (let i = events.length - 1; i >= 0; i--) {
    const e = events[i];
    const p = e.payload as Record<string, unknown>;
    if (e.kind === "command") return `> ${String(p.command ?? "").replace(/^\/bin\/zsh -lc /, "")}`;
    if (e.kind === "message") return String(p.text ?? "").split("\n")[0];
    if (e.kind === "refused_access") return `✕ blocked ${String(p.tool ?? "")}`;
    if (e.kind === "applied") return `✓ ${String(p.outcome ?? "")}`;
    if (e.kind === "handoff") return `⇄ hand off to ${String(p.to_title ?? "the team")}?`;
    if (e.kind === "rerouted") return `⇄ moved here: ${String(p.reason ?? "")}`;
    if (e.kind === "routed") return "⇄ orchestrator: runs here";
  }
  return "";
}

export const STATE_TEXT: Record<ScreenState, string> = {
  idle: "IDLE",
  routing: "ROUTING",
  handoff: "HANDOFF?",
  working: "WORKING",
  waiting: "WAITING",
  blocked: "QUEUED",
  done: "DONE",
  failed: "ERROR",
  offline: "OFFLINE",
};

function Screen(props: {
  seat: Seat;
  role: Role | undefined;
  agent: AgentStatus | undefined;
  tasks: DeskTask[];
  selected: boolean;
  working?: boolean;
  /** The orchestrator suggests handing work to this screen. */
  target?: boolean;
  onSelect: () => void;
  onEdit: () => void;
}) {
  const { seat, role } = props;
  const latest = props.tasks[props.tasks.length - 1];
  const state = props.working ? "working" : screenState(latest, props.agent);
  const running = props.tasks.filter((t) => t.state === "running" || t.state === "queued").length;
  const category: RoleCategory | "general" = role?.category ?? "general";
  const frameUrl = assetUrl(MONITOR.frame);
  const content = (() => {
    switch (state) {
      case "working":
        return <Sheet spec={ACTIVITY[category]} fallback={<Placeholder kind={category} />} />;
      case "routing":
        return <div className="fx fx-routing">⇄</div>;
      case "handoff":
        return (
          <>
            <Sheet spec={STATUS.waiting} fallback={null} />
            <div className="fx-tag">HANDOFF?</div>
          </>
        );
      case "waiting":
        return <Sheet spec={STATUS.waiting} fallback={<div className="fx fx-waiting">WAITING</div>} />;
      case "blocked":
        return <Sheet spec={STATUS.blocked} fallback={<div className="fx fx-waiting">⇠ TEAM</div>} />;
      case "done":
        return <Sheet spec={STATUS.done} fallback={<div className="fx fx-done">✓</div>} />;
      case "failed":
        return <Sheet spec={STATUS.failed} fallback={<div className="fx fx-failed">ERR</div>} />;
      case "offline":
        return <div className="fx fx-offline">{props.agent?.status === "not_signed_in" ? "SIGN IN" : "OFFLINE"}</div>;
      default:
        return (
          <Sheet
            spec={IDLE[seat.agent]}
            fallback={
              <div className="fx fx-idle">
                <PixelAvatar agent={seat.agent} size={4} />
              </div>
            }
          />
        );
    }
  })();
  return (
    <div className={`monitor ${seat.agent} ${props.selected ? "chosen" : ""} ${props.target ? "handoff-target" : ""} state-${state}`}>
      <button
        className="monitor-face"
        onClick={props.onSelect}
        aria-pressed={props.selected}
        title={role ? `${seat.label}: ${role.name}. ${role.summary}` : `${seat.label}: general`}
        style={
          frameUrl
            ? {
                // The frame gets real border space, so the screen never overlaps it.
                borderStyle: "solid",
                borderColor: "transparent",
                borderWidth: "0.6em",
                borderImage: `url(${frameUrl}) 24 fill / 0.6em stretch`,
                background: "none",
                boxShadow: "none",
              }
            : undefined
        }
      >
        {props.target ? <span className="p1 target-tag">⇢ HERE?</span> : props.selected && <span className="p1">P1 ▶</span>}
        <div className="screen-top">
          <span className="screen-name">{seat.label.toUpperCase()}</span>
          <span className={`screen-agent ${seat.agent}`}>{seat.agent === "codex" ? "GPT" : "CLAUDE"}</span>
        </div>
        <div className="screen-view">
          {content}
          {state === "working" && latest && latest.depends_on.length > 0 && (
            <div className="receiving" title="Working from teammates' results">
              <Sheet spec={OVERLAYS.receiving} fallback={<span className="receiving-glyph">⇠</span>} />
            </div>
          )}
        </div>
        <div className="screen-ticker">{latest ? tickerLine(latest.events) || latest.request : role?.summary ?? "Ready for a task"}</div>
      </button>
      {assetUrl(MONITOR.stand) && <img className="stand-img" src={assetUrl(MONITOR.stand)} alt="" />}
      <div className={`monitor-base ${assetUrl(MONITOR.stand) ? "has-stand" : ""}`}>
        <span className={`led ${state === "working" ? "ok blink" : state === "failed" || state === "offline" ? "bad" : state === "waiting" || state === "blocked" || state === "routing" || state === "handoff" ? "warn blink" : "ok"}`} />
        <span className="plate" title={`${role?.name ?? "General"} · ${STATE_TEXT[state]}`}>
          {role && assetUrl(ROLE_BADGES[role.category]) && (
            <img className="role-badge" src={assetUrl(ROLE_BADGES[role.category])} alt={role.name} />
          )}
          {/* Dense layouts drop the role name; the badge and hover keep it. */}
          <span className="plate-role">{(role?.name ?? "General").toUpperCase()} · </span>
          {STATE_TEXT[state]}
          {running > 1 ? ` ×${running}` : ""}
        </span>
        <button className="link tiny gear" onClick={props.onEdit} title="Change this screen">
          ⚙
        </button>
      </div>
    </div>
  );
}

// -------------------------------------------------------------------- stage

/** A full-canvas art layer, or nothing when its file isn't there yet. */
export function Layer({ name, file }: { name: string; file: string }) {
  const url = assetUrl(file);
  return <div className={`stage-layer ${name} ${url ? "has-art" : ""}`} style={url ? { backgroundImage: `url(${url})` } : undefined} />;
}

/** A small looping effect positioned in a zone; nothing without its art. */
export function Ambient({ spec, zone }: { spec: SheetSpec; zone: readonly [number, number, number, number] }) {
  const url = assetUrl(spec.file);
  if (!url) return null;
  return (
    <div className="ambient" style={zoneStyle(zone)}>
      <Sheet spec={spec} fallback={null} />
    </div>
  );
}

/**
 * One side's row of agent monitors, standing side by side on the desk. The
 * left row grows outward from the main display (first seat nearest it); the
 * add slot sits at the outer end. Both sides share one column and row count
 * (see `seatGrid`), so all monitors are the same size.
 */
export function SeatRow(props: {
  side: "left" | "right";
  /** Shared by both sides so every monitor has the same size. */
  columns: number;
  rows: number;
  seats: Seat[];
  roles: Role[];
  agents: AgentStatus[] | null;
  tasks: DeskTask[];
  selectedSeat: string | null;
  /** Screens the orchestrator is suggesting work be handed to. */
  targets?: string[];
  /** A seat working on something not tracked as a desk task (a project task). */
  working?: string | null;
  withAddSlot: boolean;
  onSelect: (id: string) => void;
  onEdit: (seat: Seat) => void;
  onAdd: () => void;
}) {
  const screens = props.seats.map((seat) => (
    <Screen
      key={seat.id}
      seat={seat}
      role={props.roles.find((r) => r.id === seat.role_id)}
      agent={props.agents?.find((a) => a.id === seat.agent)}
      tasks={seatTasks(props.tasks, seat)}
      selected={props.selectedSeat === seat.id}
      working={props.working === seat.id}
      target={props.targets?.includes(seat.id)}
      onSelect={() => props.onSelect(seat.id)}
      onEdit={() => props.onEdit(seat)}
    />
  ));
  // Built like a screen (top line, 16:10 view, ticker) so it lines up with them.
  const add = props.withAddSlot ? (
    <div className="monitor add" key="add">
      <button className="monitor-face add-face" onClick={props.onAdd} title="Add an agent screen">
        <div className="screen-top">
          <span className="screen-name">ADD AGENT</span>
        </div>
        <div className="screen-view">
          {assetUrl(MONITOR.addSlot) ? <img src={assetUrl(MONITOR.addSlot)} alt="" /> : <span className="plus">+</span>}
        </div>
        <div className="screen-ticker">New screen</div>
      </button>
      <div className="monitor-base">
        <span className="plate">EMPTY SLOT</span>
      </div>
    </div>
  ) : null;
  // Left side reads outward: [add] … seat 3, seat 1 | main display | seat 2, seat 4 … [add]
  const items = props.side === "left" ? [add, ...screens.reverse()] : [...screens, add];
  return (
    <div
      // "dense": monitors are narrow (three or more across, or two rows),
      // so nameplates switch to badge + state and the agent tag hides.
      className={`seat-row ${props.side} ${props.rows > 1 ? "two-rows" : ""} ${props.columns >= 3 ? "dense" : ""}`}
      style={{ ["--cols" as string]: props.columns }}
    >
      {items}
    </div>
  );
}

/**
 * Columns and rows for both seat rows, from the fuller side: one row of up
 * to three monitors, then two rows. Monitors shrink as columns grow; they
 * never stretch.
 */
export function seatGrid(leftItems: number, rightItems: number): { columns: number; rows: number } {
  const most = Math.max(leftItems, rightItems, 1);
  const rows = most > 3 ? 2 : 1;
  return { columns: Math.ceil(most / rows), rows };
}

/** Splits seats between the two sides of the main display. */
export function splitSeats(seats: Seat[]): { left: Seat[]; right: Seat[] } {
  return {
    left: seats.filter((_, i) => i % 2 === 0),
    right: seats.filter((_, i) => i % 2 === 1),
  };
}

/** A 32×32 icon if its art exists, otherwise the text glyph. */
export function Icon({ file, glyph }: { file: string; glyph: string }) {
  const url = assetUrl(file);
  return url ? <img className="icon" src={url} alt="" /> : <span className="icon glyph" aria-hidden>{glyph}</span>;
}

// --------------------------------------------------------------- seat editor

function RoleSelect(props: {
  roles: Role[];
  categories: { id: RoleCategory; label: string }[];
  value: string | null;
  onChange: (id: string | null) => void;
}) {
  return (
    <select value={props.value ?? ""} onChange={(e) => props.onChange(e.target.value || null)}>
      <option value="">General (no role)</option>
      {props.categories.map((c) => (
        <optgroup key={c.id} label={c.label}>
          {props.roles
            .filter((r) => r.category === c.id)
            .map((r) => (
              <option key={r.id} value={r.id}>
                {r.name}
                {r.builtin ? "" : " (yours)"}
              </option>
            ))}
        </optgroup>
      ))}
    </select>
  );
}

export function SeatEditor(props: {
  seat: Seat | null;
  seats: Seat[];
  roles: Role[];
  categories: { id: RoleCategory; label: string }[];
  onClose: () => void;
  onSaved: (id: string | null) => void;
  onError: (message: string) => void;
}) {
  const [agent, setAgent] = useState<Seat["agent"]>(props.seat?.agent ?? "claude-code");
  const [roleId, setRoleId] = useState<string | null>(props.seat?.role_id ?? null);
  const nextLabel = useMemo(() => {
    const base = agent === "codex" ? "Codex" : "Claude";
    const n = props.seats.filter((s) => s.agent === agent).length + 1;
    return n > 1 ? `${base} ${n}` : base;
  }, [agent, props.seats]);
  const [label, setLabel] = useState(props.seat?.label ?? "");
  const role = props.roles.find((r) => r.id === roleId);
  // The model and effort this screen runs with.
  const [catalog, setCatalog] = useState<ModelCatalog | null>(null);
  useEffect(() => {
    cc.modelsCatalog()
      .then((r) => setCatalog(r.models))
      .catch(() => setCatalog(null));
  }, []);
  const [model, setModel] = useState<string>(props.seat?.model ?? "");
  const [effort, setEffort] = useState<string>(props.seat?.effort ?? "");
  const options = catalog ? (agent === "claude-code" ? catalog.claude : catalog.codex) : [];
  const efforts = catalog ? effortsFor(catalog, agent, model || null) : [];
  const chooseAgent = (next: Seat["agent"]) => {
    setAgent(next);
    // A model belongs to one agent; the effort carries over where it can.
    setModel("");
    if (catalog) setEffort(nearestEffort(effort || null, effortsFor(catalog, next, null)) ?? "");
  };
  const save = async () => {
    try {
      const name = label.trim() || nextLabel;
      let id: string;
      if (props.seat) {
        await cc.seatUpdate(props.seat.id, name, agent, roleId);
        id = props.seat.id;
      } else {
        id = (await cc.seatAdd(name, agent, roleId)).id;
      }
      if (!props.seat || (props.seat.model ?? "") !== model || (props.seat.effort ?? "") !== effort || props.seat.agent !== agent) {
        await cc.seatModel(id, model || null, effort || null);
      }
      props.onSaved(id);
    } catch (e) {
      props.onError(errorText(e));
    }
  };
  const remove = async () => {
    if (!props.seat) return;
    try {
      await cc.seatRemove(props.seat.id);
      props.onSaved(null);
    } catch (e) {
      props.onError(errorText(e));
    }
  };
  return (
    <div className="overlay" onClick={props.onClose}>
      <div className="modal" onClick={(e) => e.stopPropagation()}>
        <div className="row">
          <h3>{props.seat ? "Change this screen" : "Add an agent screen"}</h3>
          <button className="link" onClick={props.onClose}>
            Close
          </button>
        </div>
        <label className="field">
          <span className="small">Agent</span>
          <select value={agent} onChange={(e) => chooseAgent(e.target.value as Seat["agent"])}>
            <option value="claude-code">Claude Code (your Claude plan)</option>
            <option value="codex">Codex (your ChatGPT plan)</option>
          </select>
        </label>
        <label className="field">
          <span className="small">Role</span>
          <RoleSelect roles={props.roles} categories={props.categories} value={roleId} onChange={setRoleId} />
        </label>
        {role && (
          <p className="tiny muted">
            {role.summary}
            {role.suggested_agent !== "any" && role.suggested_agent !== agent
              ? ` Usually suits ${AGENT_LABEL[role.suggested_agent]}.`
              : ""}
          </p>
        )}
        <div className="field-row">
          <label className="field">
            <span className="small">Model</span>
            <select
              value={model}
              onChange={(e) => {
                setModel(e.target.value);
                if (catalog && effort) setEffort(nearestEffort(effort, effortsFor(catalog, agent, e.target.value || null)) ?? "");
              }}
            >
              <option value="">Default{agent === "codex" && catalog?.codex.find((m) => m.is_default) ? ` (${catalog.codex.find((m) => m.is_default)?.name})` : ""}</option>
              {options
                .filter((o) => !(agent === "codex" && o.is_default))
                .map((o) => (
                  <option key={o.id} value={o.id}>
                    {o.name}
                  </option>
                ))}
            </select>
          </label>
          <label className="field">
            <span className="small">Effort</span>
            <select value={effort} onChange={(e) => setEffort(e.target.value)}>
              <option value="">Default</option>
              {efforts.map((x) => (
                <option key={x} value={x}>
                  {x}
                </option>
              ))}
            </select>
          </label>
        </div>
        <p className="tiny muted">
          {options.find((o) => o.id === model)?.description ??
            (agent === "claude-code"
              ? "Default uses your Claude Code setting. Fable for the hardest problems, Opus for complex work, Sonnet for most tasks, Haiku for quick ones."
              : "Default uses your Codex setting.")}{" "}
          More effort and stronger models give better work and use more of your plan.
          {agent === "codex" && catalog?.codex_note ? ` ${catalog.codex_note}` : ""}
        </p>
        <label className="field">
          <span className="small">Screen name</span>
          <input value={label} placeholder={nextLabel} onChange={(e) => setLabel(e.target.value)} maxLength={40} />
        </label>
        <p className="tiny muted">
          Each screen runs its own tasks, so several can work at once. A role changes how the agent works, never what
          it can access: that's still only what you share.
        </p>
        <div className="row end gap">
          {props.seat && (
            <button className="danger" onClick={() => void remove()}>
              Remove screen
            </button>
          )}
          <button className="primary" onClick={() => void save()}>
            {props.seat ? "Save" : "Add screen"}
          </button>
        </div>
      </div>
    </div>
  );
}

// -------------------------------------------------------------- role library

const EMPTY_DRAFT: RoleDraft = {
  name: "",
  category: "build",
  summary: "",
  instructions: "",
  skills: [],
  suggested_agent: "any",
};

export function RoleLibrary(props: {
  roles: Role[];
  categories: { id: RoleCategory; label: string }[];
  selectedSeat: Seat | null;
  onClose: () => void;
  onChanged: () => void;
  onError: (message: string) => void;
}) {
  const [filter, setFilter] = useState<RoleCategory | "all" | "mine">("all");
  const [draft, setDraft] = useState<{ id: string | null; value: RoleDraft } | null>(null);
  const shown = props.roles.filter((r) =>
    filter === "all" ? true : filter === "mine" ? !r.builtin : r.category === filter,
  );
  const assign = async (role: Role) => {
    if (!props.selectedSeat) return;
    try {
      await cc.seatUpdate(props.selectedSeat.id, props.selectedSeat.label, props.selectedSeat.agent, role.id);
      props.onChanged();
    } catch (e) {
      props.onError(errorText(e));
    }
  };
  const save = async () => {
    if (!draft) return;
    try {
      await cc.roleSave(draft.id, draft.value);
      setDraft(null);
      props.onChanged();
    } catch (e) {
      props.onError(errorText(e));
    }
  };
  const remove = async (role: Role) => {
    try {
      await cc.roleDelete(role.id);
      props.onChanged();
    } catch (e) {
      props.onError(errorText(e));
    }
  };
  const set = (patch: Partial<RoleDraft>) => setDraft((d) => (d ? { ...d, value: { ...d.value, ...patch } } : d));
  return (
    <div className="overlay" onClick={props.onClose}>
      <div className="modal wide role-library" onClick={(e) => e.stopPropagation()}>
        <div className="row">
          <h3>Roles</h3>
          <button className="link" onClick={props.onClose}>
            Close
          </button>
        </div>
        {!draft ? (
          <>
            <div className="row gap wrap">
              {(["all", ...props.categories.map((c) => c.id), "mine"] as const).map((f) => (
                <button key={f} className={`flag ${filter === f ? "on" : ""}`} onClick={() => setFilter(f)}>
                  {f === "all" ? "All" : f === "mine" ? "Yours" : props.categories.find((c) => c.id === f)?.label}
                </button>
              ))}
              <button className="primary tiny-button" onClick={() => setDraft({ id: null, value: { ...EMPTY_DRAFT } })}>
                + New role
              </button>
            </div>
            <div className="role-grid">
              {shown.map((r) => (
                <div key={r.id} className={`role-card cat-${r.category}`}>
                  <div className="row">
                    <strong className="small">{r.name}</strong>
                    <span className="tag">{r.builtin ? r.category : "yours"}</span>
                  </div>
                  <span className="tiny muted">{r.summary}</span>
                  <span className="tiny muted">
                    Suits {r.suggested_agent === "any" ? "either agent" : AGENT_LABEL[r.suggested_agent]}
                    {r.skills.length > 0 ? ` · ${r.skills.length} skill(s)` : ""}
                  </span>
                  <div className="row gap">
                    {props.selectedSeat && (
                      <button className="tiny-button" onClick={() => void assign(r)}>
                        Use on {props.selectedSeat.label}
                      </button>
                    )}
                    <button
                      className="link tiny"
                      onClick={() =>
                        setDraft({
                          id: r.builtin ? null : r.id,
                          value: {
                            name: r.builtin ? `${r.name} (copy)` : r.name,
                            category: r.category,
                            summary: r.summary,
                            instructions: r.instructions,
                            skills: r.skills,
                            suggested_agent: r.suggested_agent,
                          },
                        })
                      }
                    >
                      {r.builtin ? "Copy and edit" : "Edit"}
                    </button>
                    {!r.builtin && (
                      <button className="link tiny danger-link" onClick={() => void remove(r)}>
                        Delete
                      </button>
                    )}
                  </div>
                </div>
              ))}
            </div>
          </>
        ) : (
          <div className="role-editor">
            <label className="field">
              <span className="small">Name</span>
              <input value={draft.value.name} maxLength={80} onChange={(e) => set({ name: e.target.value })} />
            </label>
            <div className="row gap">
              <label className="field grow">
                <span className="small">Kind of work (picks the screen animation)</span>
                <select value={draft.value.category} onChange={(e) => set({ category: e.target.value as RoleCategory })}>
                  {props.categories.map((c) => (
                    <option key={c.id} value={c.id}>
                      {c.label}
                    </option>
                  ))}
                </select>
              </label>
              <label className="field grow">
                <span className="small">Suits</span>
                <select
                  value={draft.value.suggested_agent}
                  onChange={(e) => set({ suggested_agent: e.target.value as RoleDraft["suggested_agent"] })}
                >
                  <option value="any">Either agent</option>
                  <option value="claude-code">Claude Code</option>
                  <option value="codex">Codex</option>
                </select>
              </label>
            </div>
            <label className="field">
              <span className="small">One-line summary</span>
              <input value={draft.value.summary} maxLength={200} onChange={(e) => set({ summary: e.target.value })} />
            </label>
            <label className="field">
              <span className="small">Instructions (given to the agent at the start of every task)</span>
              <textarea
                value={draft.value.instructions}
                maxLength={8000}
                rows={5}
                onChange={(e) => set({ instructions: e.target.value })}
              />
            </label>
            <div className="small">Skills</div>
            {draft.value.skills.map((s, i) => (
              <div key={i} className="skill-row">
                <input
                  value={s.name}
                  placeholder="Skill name"
                  maxLength={80}
                  onChange={(e) =>
                    set({ skills: draft.value.skills.map((x, j) => (j === i ? { ...x, name: e.target.value } : x)) })
                  }
                />
                <textarea
                  value={s.prompt}
                  placeholder="What this skill tells the agent to do"
                  maxLength={4000}
                  rows={2}
                  onChange={(e) =>
                    set({ skills: draft.value.skills.map((x, j) => (j === i ? { ...x, prompt: e.target.value } : x)) })
                  }
                />
                <button
                  className="link tiny danger-link"
                  onClick={() => set({ skills: draft.value.skills.filter((_, j) => j !== i) })}
                >
                  Remove
                </button>
              </div>
            ))}
            <button
              className="tiny-button"
              disabled={draft.value.skills.length >= 20}
              onClick={() => set({ skills: [...draft.value.skills, { name: "", prompt: "" }] })}
            >
              + Skill
            </button>
            <p className="tiny muted">
              Roles and skills shape how an agent works. They can't give it access to anything you haven't shared.
            </p>
            <div className="row end gap">
              <button onClick={() => setDraft(null)}>Cancel</button>
              <button
                className="primary"
                disabled={!draft.value.name.trim() || !draft.value.instructions.trim()}
                onClick={() => void save()}
              >
                Save role
              </button>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
