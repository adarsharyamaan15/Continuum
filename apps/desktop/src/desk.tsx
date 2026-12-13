import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import {
  cc,
  desk,
  errorText,
  type AgentStatus,
  type CommandCenterState,
  type AppGrant,
  type DeskAction,
  type DeskState,
  type DeskTask,
  type Grant,
  type RoutePreview,
  type TeamRun,
} from "./api";
import {
  Ambient,
  Icon,
  Layer,
  RoleLibrary,
  SeatRow,
  seatGrid,
  SeatEditor,
  splitSeats,
} from "./command-center";
import { resetsIn } from "./feed";
import { AMBIENT, ICONS, LAYERS, ZONES, loadFonts, skinStyle, zoneStyle } from "./scene-manifest";
import type { Project, Seat } from "./api";

const STATE_LABEL: Record<DeskTask["state"], string> = {
  routing: "Orchestrator routing…",
  handoff: "Handoff?",
  handed_off: "Sent to the team",
  queued: "Starting",
  running: "Working",
  waiting_agent: "Waiting for its agent",
  blocked: "Waiting for teammates",
  skipped: "Skipped",
  completed: "Done",
  failed: "Failed",
  cancelled: "Stopped",
  interrupted: "Interrupted",
};

const AGENT_LABEL: Record<string, string> = { codex: "Codex", "claude-code": "Claude Code" };

type PendingGrant = { paths: string[]; kind: "file" | "folder" };

/** A handoff the orchestrator (or an agent) suggested, waiting for the user. */
type HandoffOffer = {
  suggest: "seat" | "team";
  origin: "orchestrator" | "agent";
  to_seat?: string;
  to_title?: string;
  from_seat?: string | null;
  from_title?: string;
  reason: string;
};

function handoffOffer(task: DeskTask): HandoffOffer | null {
  for (let i = task.events.length - 1; i >= 0; i--) {
    if (task.events[i].kind === "handoff") return task.events[i].payload as unknown as HandoffOffer;
  }
  return null;
}

/** "Claude 2 · Backend developer" → "CLAUDE 2". */
const screenName = (title?: string) => (title ?? "").split(" · ")[0].toUpperCase();

/** The conversation-first home: ask for work on files and folders you grant. */
/** A code project opened inside the command center. */
export interface ProjectMode {
  id: string;
  name: string;
  root: string;
  /** The project's conversation, approvals and recovery cards. */
  main: React.ReactNode;
  /** Memory, handoff and sync tools, shown in the right drawer. */
  tools: React.ReactNode;
  busy: boolean;
  canStop: boolean;
  onSend: (text: string, agent: string, roleId: string | null) => Promise<void>;
  onStop: () => void;
  onClose: () => void;
}

export function DeskScreen(props: {
  /** Set when a code project is open: the stage works on it. */
  project?: ProjectMode;
  agents: AgentStatus[] | null;
  onRefreshAgents: () => void;
  onNewProject: () => void;
  onImport: () => void;
  projects: Project[];
  needsYou: string[];
  onOpenProject: (id: string) => void;
  onConnectedAgents: () => void;
  appError: string | null;
  onDismissAppError: () => void;
}) {
  const [state, setState] = useState<DeskState | null>(null);
  const [center, setCenter] = useState<CommandCenterState | null>(null);
  const [seatId, setSeatId] = useState<string | null>(() => localStorage.getItem("continuum.seat"));
  const chooseSeat = (id: string) => {
    setSeatId(id);
    localStorage.setItem("continuum.seat", id);
  };
  const seat = center?.seats.find((s) => s.id === seatId) ?? center?.seats[0] ?? null;
  const seatRole = center?.roles.find((r) => r.id === seat?.role_id);
  const selected = seat?.agent ?? "codex";
  const [request, setRequest] = useState("");
  const [pending, setPending] = useState<PendingGrant | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(() => {
    desk.state().then(setState).catch((e) => setError(errorText(e)));
  }, []);
  const refreshCenter = useCallback(() => {
    cc.state().then(setCenter).catch((e) => setError(errorText(e)));
  }, []);

  useEffect(() => {
    refresh();
    refreshCenter();
    const stop = listen("continuum-desk", () => refresh());
    const stopCenter = listen("continuum-command-center", () => refreshCenter());
    return () => {
      void stop.then((f) => f());
      void stopCenter.then((f) => f());
    };
  }, [refresh, refreshCenter]);

  const run = async <T,>(work: () => Promise<T>, then?: (value: T) => void) => {
    setError(null);
    try {
      const value = await work();
      then?.(value);
      refresh();
    } catch (e) {
      setError(errorText(e));
    }
  };

  const pickFiles = async () => {
    const result = await open({ multiple: true, title: "Choose files to work with" });
    const paths = Array.isArray(result) ? result : result ? [result] : [];
    if (paths.length) setPending({ paths, kind: "file" });
  };
  const pickFolder = async () => {
    const result = await open({ directory: true, multiple: false, title: "Choose a folder to work with" });
    if (typeof result === "string") setPending({ paths: [result], kind: "folder" });
  };
  const pickApp = async () => {
    const result = await open({
      multiple: false,
      title: "Choose an app Continuum may open documents in",
      defaultPath: "/Applications",
      filters: [{ name: "Applications", extensions: ["app"] }],
    });
    if (typeof result === "string") await run(() => desk.grantApp(result));
  };

  const [projectSeat, setProjectSeat] = useState<string | null>(null);
  const [teamMode, setTeamMode] = useState(false);
  // The orchestrator's live read of what's being typed (no agent is asked).
  const [hint, setHint] = useState<RoutePreview | null>(null);
  useEffect(() => {
    const text = request.trim();
    if (!text || !seat || teamMode) {
      setHint(null);
      return;
    }
    const timer = window.setTimeout(() => {
      desk.routePreview(text, seat.id).then(setHint).catch(() => setHint(null));
    }, 450);
    return () => window.clearTimeout(timer);
  }, [request, seat?.id, teamMode]);
  // In a code project the orchestrator's suggestion is answered before sending.
  const [projectOffer, setProjectOffer] = useState<(HandoffOffer & { text: string }) | null>(null);
  const sendToProject = (text: string, target: Seat | null) => {
    const project = props.project;
    if (!project) return;
    setProjectSeat(target?.id ?? null);
    void run(() => project.onSend(text, target?.agent ?? selected, target?.role_id ?? null), () => setRequest(""));
  };
  const [later, setLater] = useState<string[]>([]);
  const send = () => {
    const text = request.trim();
    if (!text) return;
    const project = props.project;
    if (project) {
      if (project.busy) return;
      if (!seat) return sendToProject(text, null);
      desk
        .routePreview(text, seat.id)
        .then((r) =>
          r.suggest === "seat"
            ? setProjectOffer({ ...r, origin: "orchestrator", from_seat: seat.id, from_title: seat.label, text })
            : sendToProject(text, seat),
        )
        .catch(() => sendToProject(text, seat));
      return;
    }
    if (teamMode && seat) {
      void run(() => desk.teamSubmit(text, seat.id), () => setRequest(""));
      return;
    }
    void run(() => desk.submit(text, selected, seat?.id), () => setRequest(""));
  };

  const tasks = state?.tasks ?? [];
  const [drawer, setDrawer] = useState<"projects" | "access" | null>(null);
  const [editing, setEditing] = useState<Seat | "new" | null>(null);
  const [library, setLibrary] = useState(false);
  const [scope, setScope] = useState<"seat" | "all">("all");
  const [hidden, setHidden] = useState(document.hidden);
  useEffect(() => {
    loadFonts();
    const onChange = () => setHidden(document.hidden);
    document.addEventListener("visibilitychange", onChange);
    return () => document.removeEventListener("visibilitychange", onChange);
  }, []);
  const seats = center?.seats ?? [];
  const roles = center?.roles ?? [];
  const { left, right } = splitSeats(seats);
  const canAdd = seats.length < (center?.max_seats ?? 12);
  const addOnLeft = left.length <= right.length;
  const grid = seatGrid(
    left.length + (canAdd && addOnLeft ? 1 : 0),
    right.length + (canAdd && !addOnLeft ? 1 : 0),
  );
  const teams = state?.teams ?? [];
  // Team steps appear on their team's board; solo tasks on their own.
  const solo = (scope === "seat" && seat ? tasks.filter((t) => t.seat_id === seat.id) : tasks).filter((t) => !t.team_id);
  const shownTeams = scope === "seat" && seat ? teams.filter((tm) => tasks.some((t) => t.team_id === tm.id && t.seat_id === seat.id)) : teams;
  const thread: ({ kind: "task"; task: DeskTask } | { kind: "team"; team: TeamRun })[] = [
    ...solo.map((task) => ({ kind: "task" as const, task, at: task.created_at })),
    ...shownTeams.map((team) => ({ kind: "team" as const, team, at: team.created_at })),
  ].sort((a, b) => a.at - b.at);
  const shown = thread;
  const shared = state?.grants.filter((g) => g.access.send).length ?? 0;
  const skins = skinStyle();
  const changed = () => {
    refreshCenter();
    props.onRefreshAgents();
  };
  // Handoffs waiting for an answer: the first one is put on screen.
  const offers = tasks.filter((t) => t.state === "handoff");
  const offerTask = offers.find((t) => !later.includes(t.id));
  const offer = offerTask ? handoffOffer(offerTask) : null;
  const targets = [
    ...offers.map((t) => handoffOffer(t)?.to_seat).filter((x): x is string => !!x),
    ...(projectOffer?.to_seat ? [projectOffer.to_seat] : []),
  ];
  const columnProps = {
    working: props.project?.busy ? projectSeat : null,
    roles,
    agents: props.agents,
    tasks,
    selectedSeat: seat?.id ?? null,
    targets,
    onSelect: chooseSeat,
    onEdit: (s: Seat) => setEditing(s),
    onAdd: () => setEditing("new" as const),
  };
  const messages = [props.appError, error].filter(Boolean) as string[];

  return (
    <div
      data-tauri-drag-region
      className={`stage-root ${hidden ? "paused" : ""} ${skins.classes.join(" ")}`}
      style={skins.vars as React.CSSProperties}
    >
      <Layer name="backdrop" file={LAYERS.backdrop} />
      <div className="stage">
        <Layer name="clouds" file={LAYERS.clouds} />
        <Layer name="skyline" file={LAYERS.skyline} />
        <Layer name="circuits" file={LAYERS.circuits} />
        <Ambient spec={AMBIENT.stars} zone={ZONES.stars} />
        <Ambient spec={AMBIENT.circuitPulse} zone={ZONES.pulseLeft} />
        <Ambient spec={AMBIENT.circuitPulse} zone={ZONES.pulseRight} />
        <Layer name="desk" file={LAYERS.desk} />
        <Ambient spec={AMBIENT.lamp} zone={ZONES.lamp} />
        <Ambient spec={AMBIENT.steam} zone={ZONES.steam} />

        {/* HUD: brand, drawers, usage */}
        <header className="zone hud" style={zoneStyle(ZONES.hud)} data-tauri-drag-region>
          <button className="hud-brand" onClick={() => setDrawer(drawer === "projects" ? null : "projects")}>
            <span className="logo" aria-hidden />
            CONTINUUM
          </button>
          <nav className="hud-buttons">
            <button className={drawer === "projects" ? "on" : ""} onClick={() => setDrawer(drawer === "projects" ? null : "projects")}>
              <Icon file={ICONS.projects} glyph="▤" /> PROJECTS
            </button>
            <button onClick={() => setLibrary(true)}>
              <Icon file={ICONS.roles} glyph="◆" /> ROLES
            </button>
            <button className={drawer === "access" ? "on" : ""} onClick={() => setDrawer(drawer === "access" ? null : "access")}>
              {props.project ? (
                <>
                  <Icon file={ICONS.folder} glyph="▣" /> TOOLS
                </>
              ) : (
                <>
                  <Icon file={ICONS.access} glyph="⚿" /> ACCESS{shared > 0 ? ` ${shared}` : ""}
                </>
              )}
            </button>
          </nav>
          {props.project && (
            <span className="hud-project" title={props.project.root}>
              <Icon file={ICONS.project} glyph="▣" />
              <span className="hud-project-name">{props.project.name.toUpperCase()}</span>
              <button className="link" onClick={props.project.onClose} title="Close the project" aria-label="Close the project">
                <Icon file={ICONS.close} glyph="✕" />
              </button>
            </span>
          )}
          <div className="hud-meters">
            {/* Remaining usage for both plans: Codex from its app server,
                Claude from Claude Code's own /usage (no model call). */}
            {(props.agents ?? [])
              .filter((a) => a.id === "codex" || a.id === "claude-code")
              .flatMap((a) =>
                a.usage
                  .filter((u) => u.window === "five_hour" || u.window === "weekly")
                  .map((u) => (
                    <span key={`${a.id}-${u.window}`} className="hud-meter" title={`${a.name}: ${Math.round(u.percent)}% used${u.resets_at ? `, ${resetsIn(u.resets_at)}` : ""}`}>
                      {a.id === "codex" ? "GPT" : "CLAUDE"} {u.window === "five_hour" ? "5H" : "WEEK"}{" "}
                      <b className={100 - u.percent <= 15 ? "low" : ""}>{Math.max(0, Math.round(100 - u.percent))}%</b>
                    </span>
                  )),
              )}
            {props.agents?.map((a) => (
              <span key={a.id} className={`hud-agent ${a.status}`} title={a.billing || a.detail}>
                <i className={`led ${a.status === "ready" ? "ok" : a.status === "not_installed" ? "bad" : "warn"}`} />
                {a.id === "codex" ? "GPT" : a.id === "claude-code" ? "CLAUDE" : a.name.toUpperCase()}
              </span>
            ))}
          </div>
        </header>

        {/* Agent screens on both sides of the main display */}
        <section className="zone seats" style={zoneStyle(ZONES.seatsLeft)} aria-label="Agent screens">
          <SeatRow {...columnProps} {...grid} side="left" seats={left} withAddSlot={canAdd && addOnLeft} />
        </section>
        <section className="zone seats" style={zoneStyle(ZONES.seatsRight)} aria-label="More agent screens">
          <SeatRow {...columnProps} {...grid} side="right" seats={right} withAddSlot={canAdd && !addOnLeft} />
        </section>

        {/* Main display: the conversation */}
        <section className="zone main-display" style={zoneStyle(ZONES.mainDisplay)}>
          <div className="md-bar">
            <span>
              {props.project ? `PROJECT ▸ ${props.project.name.toUpperCase()}` : "MAIN DISPLAY"} ▸ {(seat?.label ?? "").toUpperCase()}
              {seatRole ? ` · ${seatRole.name.toUpperCase()}` : ""}
            </span>
            {!props.project && (
              <span className="md-tabs">
                <button className={scope === "all" ? "on" : ""} onClick={() => setScope("all")}>ALL</button>
                <button className={scope === "seat" ? "on" : ""} onClick={() => setScope("seat")}>THIS SCREEN</button>
              </span>
            )}
          </div>
          <div className="md-body">
            {messages.map((m, i) => (
              <div key={i} className="md-line error" onClick={() => (m === error ? setError(null) : props.onDismissAppError())}>
                ✕ {m}
              </div>
            ))}
            {notice && (
              <div className="md-line info" onClick={() => setNotice(null)}>
                ▸ {notice}
              </div>
            )}
            {props.project ? (
              <div className="md-project">{props.project.main}</div>
            ) : shown.length === 0 ? (
              <div className="md-welcome">
                <h2>WHAT SHOULD WE WORK ON?</h2>
                <ol>
                  <li>Share files or a folder from the console below. Agents can read only what you share.</li>
                  <li>Pick a screen. Each one is an agent with a role; add more with “ADD AGENT”.</li>
                  <li>Type the task and press START. Several screens can work at once.</li>
                </ol>
              </div>
            ) : (
              <div className="desk-thread">
                {shown.map((item) =>
                  item.kind === "team" ? (
                    <TeamBoard
                      key={item.team.id}
                      team={item.team}
                      steps={tasks.filter((t) => t.team_id === item.team.id)}
                      seats={seats}
                      roles={roles}
                      grants={state?.grants ?? []}
                      apps={state?.apps ?? []}
                      run={run}
                      setNotice={setNotice}
                    />
                  ) : (
                    <DeskTaskCard
                      key={item.task.id}
                      task={item.task}
                      seatLabel={seats.find((x) => x.id === item.task.seat_id)?.label}
                      roleName={roles.find((r) => r.id === item.task.role_id)?.name}
                      grants={state?.grants ?? []}
                      apps={state?.apps ?? []}
                      run={run}
                      setNotice={setNotice}
                    />
                  ),
                )}
              </div>
            )}
          </div>
        </section>

        {/* The console on the desk */}
        <section className={`zone console ${projectOffer || offerTask ? "covered" : ""}`} style={zoneStyle(ZONES.console)} aria-hidden={!!(projectOffer || offerTask)}>
          <div className="composer-label">
            {teamMode && !props.project ? (
              <>▶ ASK THE TEAM · THE ORCHESTRATOR PICKS WHO DOES WHAT</>
            ) : (
              <>
                ▶ ASK {(seat?.label ?? AGENT_LABEL[selected] ?? "AGENT").toUpperCase()}
                {seatRole ? ` · ${seatRole.name.toUpperCase()}` : ""}
              </>
            )}
            {props.project ? ` · IN ${props.project.name.toUpperCase()}` : ""}
            <span className="caret" aria-hidden>
              _
            </span>
          </div>
          {hint && (hint.suggest === "seat" || (hint.suggest === "team" && !props.project)) && (
            <div className="route-hint" title={hint.reason}>
              ⇄ {hint.suggest === "seat" ? `BETTER ON ${hint.to_title.toUpperCase()}` : "LOOKS LIKE TEAM WORK"}
            </div>
          )}
          <textarea
            value={request}
            placeholder={
              props.project
                ? props.project.busy
                  ? "Working… you can type your next request."
                  : "What should be done next in this project?"
                : "Summarize these reports into index.md…"
            }
            onChange={(e) => setRequest(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) send();
            }}
          />
          <div className="console-row">
            {props.project ? (
              <button onClick={() => setDrawer("access")}>
                <Icon file={ICONS.folder} glyph="▣" /> PROJECT TOOLS
              </button>
            ) : (
              <>
                <button onClick={() => void pickFiles()}>
                  <Icon file={ICONS.files} glyph="⎘" /> FILES
                </button>
                <button onClick={() => void pickFolder()}>
                  <Icon file={ICONS.folder} glyph="▣" /> FOLDER
                </button>
                <button
                  className={`team-toggle ${teamMode ? "on" : ""}`}
                  onClick={() => setTeamMode(!teamMode)}
                  aria-pressed={teamMode}
                  title="Send the request to the whole team: the selected screen plans, every screen works on its part, and results pass between them"
                >
                  <Icon file={ICONS.team} glyph="⚇" /> TEAM
                </button>
              </>
            )}
            <span className="console-hint">
              {props.project
                ? `works in ${props.project.root}`
                : shared > 0
                  ? `${shared} shared · nothing else readable`
                  : "nothing shared yet"}{" "}
              · ⌘↩ to send
            </span>
            {props.project?.canStop ? (
              <button className="danger" onClick={props.project.onStop}>
                STOP <Icon file={ICONS.stop} glyph="■" />
              </button>
            ) : (
              <button className="primary start" disabled={!request.trim() || !!props.project?.busy} onClick={send}>
                START <Icon file={ICONS.start} glyph="▶" />
              </button>
            )}
          </div>
        </section>

        {/* The orchestrator asks before work moves between screens */}
        {projectOffer ? (
          <OrchestratorPrompt
            offer={projectOffer}
            request={projectOffer.text}
            onAccept={() => {
              const target = seats.find((x) => x.id === projectOffer.to_seat) ?? seat;
              if (target) chooseSeat(target.id);
              sendToProject(projectOffer.text, target);
              setProjectOffer(null);
            }}
            onKeep={() => {
              sendToProject(projectOffer.text, seat);
              setProjectOffer(null);
            }}
            onLater={() => setProjectOffer(null)}
            laterLabel="CANCEL"
          />
        ) : (
          offerTask &&
          offer && (
            <OrchestratorPrompt
              offer={offer}
              request={offerTask.request}
              waiting={offers.length - 1}
              onAccept={() => void run(() => desk.handoff(offerTask.id, offer.suggest === "team" ? "team" : "accept"), setNotice)}
              onKeep={() => void run(() => desk.handoff(offerTask.id, "keep"), setNotice)}
              onTeam={offer.suggest === "seat" && offer.origin === "orchestrator" ? () => void run(() => desk.handoff(offerTask.id, "team"), setNotice) : undefined}
              onLater={() => setLater([...later, offerTask.id])}
            />
          )
        )}

        {/* Props on the desk open the drawers */}
        <button className="hotspot shelf" style={zoneStyle(ZONES.shelf)} onClick={() => setDrawer("projects")} aria-label="Open projects" title="Projects" />
        <button className="hotspot cabinet" style={zoneStyle(ZONES.cabinet)} onClick={() => setDrawer("access")} aria-label="Open access" title="Access" />

        {drawer && <div className="drawer-scrim" onClick={() => setDrawer(null)} />}
        {drawer === "projects" && (
          <aside className="zone drawer left" style={zoneStyle(ZONES.drawerLeft)}>
            <div className="drawer-head">
              <span>PROJECTS</span>
              <button className="link" onClick={() => setDrawer(null)} aria-label="Close">
                <Icon file={ICONS.close} glyph="✕" />
              </button>
            </div>
            <div className="drawer-actions">
              <button className="primary" onClick={props.onNewProject}>
                <Icon file={ICONS.add} glyph="+" /> NEW CODE PROJECT
              </button>
              <button onClick={props.onImport}>IMPORT A CHAT</button>
              <button onClick={props.onConnectedAgents}>
                <Icon file={ICONS.agents} glyph="⚇" /> CONNECTED AGENTS
              </button>
            </div>
            <div className="drawer-list">
              {props.projects.length === 0 && <p className="tiny muted">No code projects yet.</p>}
              {props.projects.map((p) => (
                <button key={p.id} className="drawer-item" onClick={() => props.onOpenProject(p.id)}>
                  <span className="project-name">
                    {p.name}
                    {props.needsYou.includes(p.id) && <span className="tag attention">needs you</span>}
                  </span>
                  <span className="tiny muted ellipsis">{p.root}</span>
                </button>
              ))}
            </div>
            <div className="drawer-foot">
              {props.agents?.map((a) => (
                <div key={a.id} className="tiny">
                  <i className={`led ${a.status === "ready" ? "ok" : "warn"}`} /> {a.name}: {a.status === "ready" ? a.billing : a.detail}
                </div>
              ))}
              <button className="link tiny" onClick={props.onRefreshAgents}>REFRESH STATUS</button>
            </div>
          </aside>
        )}
        {drawer === "access" && (
          <aside className="zone drawer right" style={zoneStyle(ZONES.drawerRight)}>
            <div className="drawer-head">
              <span>{props.project ? "PROJECT TOOLS" : "ACCESS"}</span>
              <button className="link" onClick={() => setDrawer(null)} aria-label="Close">
                <Icon file={ICONS.close} glyph="✕" />
              </button>
            </div>
            {props.project ? (
              props.project.tools
            ) : (
              <AccessPanel
                grants={state?.grants ?? []}
                apps={state?.apps ?? []}
                run={run}
                setNotice={setNotice}
                onAddFiles={() => void pickFiles()}
                onAddFolder={() => void pickFolder()}
                onAddApp={() => void pickApp()}
              />
            )}
          </aside>
        )}
      </div>

      {editing && (
        <SeatEditor
          seat={editing === "new" ? null : editing}
          seats={seats}
          roles={roles}
          categories={center?.categories ?? []}
          onClose={() => setEditing(null)}
          onSaved={(id) => {
            setEditing(null);
            changed();
            if (id) chooseSeat(id);
          }}
          onError={setError}
        />
      )}
      {library && (
        <RoleLibrary
          roles={roles}
          categories={center?.categories ?? []}
          selectedSeat={seat}
          onClose={() => setLibrary(false)}
          onChanged={changed}
          onError={setError}
        />
      )}
      {pending && (
        <GrantDialog
          pending={pending}
          onCancel={() => setPending(null)}
          onConfirm={(access) => {
            const p = pending;
            setPending(null);
            void run(async () => {
              for (const path of p.paths) await desk.grant(path, access.read, access.send, access.modify);
            });
          }}
        />
      )}
    </div>
  );
}

type Runner = <T>(work: () => Promise<T>, then?: (value: T) => void) => Promise<void>;

/** The orchestrator's question, shown over the console until it's answered. */
function OrchestratorPrompt(props: {
  offer: HandoffOffer;
  request: string;
  waiting?: number;
  onAccept: () => void;
  onKeep: () => void;
  onTeam?: () => void;
  onLater: () => void;
  laterLabel?: string;
}) {
  const o = props.offer;
  const fromAgent = o.origin === "agent";
  return (
    <section className="zone orch-prompt" style={zoneStyle(ZONES.console)} role="dialog" aria-label="Orchestrator">
      <div className="composer-label">
        ▶ ORCHESTRATOR <span className="orch-blink">· HANDOFF?</span>
        {props.waiting ? <span className="orch-more"> +{props.waiting} MORE</span> : null}
      </div>
      <div className="orch-body">
        <p className="orch-ask">
          {fromAgent ? (
            <>
              <b>{screenName(o.from_title)}</b> wants to hand part of the work to <b>{o.to_title}</b>:
            </>
          ) : o.suggest === "team" ? (
            <>Give this to the whole team? A coordinator splits it and the screens work in parallel.</>
          ) : (
            <>
              Hand this to <b>{o.to_title}</b>?
            </>
          )}
        </p>
        <p className="orch-request" title={props.request}>
          “{props.request}”
        </p>
        {o.reason && <p className="orch-reason">{o.reason}</p>}
      </div>
      <div className="console-row">
        {o.suggest === "team" ? (
          <button className="primary" onClick={props.onAccept}>
            <Icon file={ICONS.team} glyph="⚇" /> RUN AS TEAM
          </button>
        ) : (
          <button className="primary" onClick={props.onAccept}>
            HAND OFF TO {screenName(o.to_title)} ⇢
          </button>
        )}
        <button onClick={props.onKeep}>
          {fromAgent ? "NO THANKS" : `${o.suggest === "team" ? "ONLY" : "KEEP ON"} ${screenName(o.from_title) || "THIS SCREEN"}`}
        </button>
        {props.onTeam && (
          <button onClick={props.onTeam} title="Let a coordinator split it across every screen">
            <Icon file={ICONS.team} glyph="⚇" /> TEAM
          </button>
        )}
        <span className="console-hint" />
        <button className="link tiny" onClick={props.onLater}>
          {props.laterLabel ?? "LATER"}
        </button>
      </div>
    </section>
  );
}

const TEAM_STATE: Record<TeamRun["state"], string> = {
  planning: "Planning",
  running: "Working",
  completed: "Done",
  partial: "Partly done",
  failed: "Failed",
  cancelled: "Stopped",
  interrupted: "Interrupted",
};

/** One team run: the plan, every step's owner and status, and what passes between them. */
function TeamBoard(props: {
  team: TeamRun;
  steps: DeskTask[];
  seats: Seat[];
  roles: { id: string; name: string }[];
  grants: Grant[];
  apps: AppGrant[];
  run: Runner;
  setNotice: (n: string) => void;
}) {
  const { team } = props;
  const planner = props.steps.find((s) => s.plan_key === "plan");
  const work = props.steps.filter((s) => s.plan_key !== "plan");
  const label = (seatId: string | null) => props.seats.find((s) => s.id === seatId)?.label ?? "a removed screen";
  const keyOf = (id: string) => props.steps.find((s) => s.id === id)?.plan_key ?? "?";
  const active = team.state === "planning" || team.state === "running";
  const resumable = ["partial", "interrupted", "failed", "cancelled"].includes(team.state);
  return (
    <div className={`team-board ${team.state}`}>
      <div className="team-head">
        <span className="team-title">TEAM ▸ {team.request}</span>
        <span className={`status ${team.state}`}>{TEAM_STATE[team.state]}</span>
        {active && (
          <button className="link tiny danger-link" onClick={() => void props.run(() => desk.teamCancel(team.id))}>
            <Icon file={ICONS.stop} glyph="■" /> STOP TEAM
          </button>
        )}
        {resumable && (
          <button className="link tiny" onClick={() => void props.run(() => desk.teamResume(team.id))} title="Runs the unfinished steps again; finished steps are kept">
            <Icon file={ICONS.resume} glyph="↻" /> RESUME
          </button>
        )}
      </div>
      <div className="team-plan tiny">
        {planner && (
          <span className={`team-chip ${planner.state}`}>
            PLAN · {label(planner.seat_id)} · {STATE_LABEL[planner.state]}
          </span>
        )}
        {work.map((s) => (
          <span key={s.id} className={`team-chip ${s.state}`} title={s.request}>
            {s.plan_key === team.final_step ? "★ " : ""}
            {s.plan_key} · {label(s.seat_id)}
            {s.depends_on.length > 0 ? ` ⇠ ${s.depends_on.map(keyOf).join(", ")}` : ""} · {STATE_LABEL[s.state]}
          </span>
        ))}
      </div>
      {planner && <OrchestratorLine planner={planner} />}
      {team.detail && <div className="small muted">{team.detail}</div>}
      {work.map((s) => (
        <DeskTaskCard
          key={s.id}
          task={s}
          seatLabel={`${s.plan_key ?? ""} · ${label(s.seat_id)}`}
          roleName={props.roles.find((r) => r.id === s.role_id)?.name}
          grants={props.grants}
          apps={props.apps}
          run={props.run}
          setNotice={props.setNotice}
        />
      ))}
    </div>
  );
}

/** What the orchestrator decided for a team: coordinator, and who does what. */
function OrchestratorLine(props: { planner: DeskTask }) {
  const find = (kind: string) => props.planner.events.find((e) => e.kind === kind)?.payload as Record<string, unknown> | undefined;
  const coordinator = find("coordinator");
  const assigned = find("assigned");
  if (!coordinator && !assigned) return null;
  const moves = (assigned?.moves as { key: string; from_title: string; to_title: string; reason: string | null }[] | undefined) ?? [];
  return (
    <div className="orch-line tiny">
      <span className="orch-tag">⇄ ORCHESTRATOR</span>
      {coordinator && (
        <span>
          {" "}
          coordinator {String(coordinator.title)} ({String(coordinator.reason)})
        </span>
      )}
      {assigned && <span> · work spread over {String(assigned.screens)} screen{assigned.screens === 1 ? "" : "s"}</span>}
      {moves.map((m) => (
        <div key={m.key} className="orch-move">
          moved <b>{m.key}</b> from {m.from_title} to {m.to_title}
          {m.reason ? `: ${m.reason}` : ""}
        </div>
      ))}
    </div>
  );
}

function GrantDialog(props: {
  pending: PendingGrant;
  onCancel: () => void;
  onConfirm: (access: { read: boolean; send: boolean; modify: boolean }) => void;
}) {
  const folder = props.pending.kind === "folder";
  const [send, setSend] = useState(true);
  const [modify, setModify] = useState(false);
  const names = props.pending.paths.map((p) => p.split("/").pop()).join(", ");
  return (
    <div className="overlay" onClick={props.onCancel}>
      <div className="modal" onClick={(e) => e.stopPropagation()}>
        <div className="row">
          <h3>Allow access to {folder ? "this folder" : props.pending.paths.length > 1 ? "these files" : "this file"}</h3>
        </div>
        <p className="small ellipsis" title={props.pending.paths.join("\n")}>
          {names}
        </p>
        <label className="check">
          <input type="checkbox" checked disabled /> <span><strong>Read</strong>: Continuum can list and open {folder ? "its files" : "it"}.</span>
        </label>
        <label className="check">
          <input type="checkbox" checked={send} onChange={(e) => setSend(e.target.checked)} />
          <span>
            <strong>Share with agents</strong>: its contents may be sent to OpenAI or Anthropic when you ask Codex or
            Claude for something. Both can read only what you share: Codex through its sandbox, Claude because
            Continuum answers each of its file requests.
          </span>
        </label>
        <label className="check">
          <input type="checkbox" checked={modify} onChange={(e) => setModify(e.target.checked)} disabled={!folder} />
          <span>
            <strong>Allow changes</strong>: Continuum may save results into {folder ? "this folder" : "a folder"} and move
            or rename files inside it. It asks before overwriting anything and never deletes.
            {!folder && " (Share a folder to allow this.)"}
          </span>
        </label>
        <p className="tiny muted">
          You can change or revoke this at any time in Access. Revoking stops tasks using it, but can't recall content
          already sent.
        </p>
        <div className="row end gap">
          <button onClick={props.onCancel}>Cancel</button>
          <button className="primary" onClick={() => props.onConfirm({ read: true, send, modify })}>
            Allow
          </button>
        </div>
      </div>
    </div>
  );
}

function AccessPanel(props: {
  grants: Grant[];
  apps: AppGrant[];
  run: Runner;
  setNotice: (n: string) => void;
  onAddFiles: () => void;
  onAddFolder: () => void;
  onAddApp: () => void;
}) {
  const toggle = (g: Grant, key: "send" | "modify") => {
    const next = { ...g.access, [key]: !g.access[key] };
    void props.run(() => desk.setAccess(g.id, true, next.send, next.modify));
  };
  return (
    <aside className="access-panel">
      <div className="side-label row">
        <span>Access</span>
      </div>
      {props.grants.length === 0 && <p className="tiny muted">Nothing shared yet.</p>}
      {props.grants.map((g) => (
        <div key={g.id} className="grant">
          <div className="small ellipsis" title={g.path}>
            {g.kind === "folder" ? "▸ " : ""}
            {g.path.split("/").pop()}
          </div>
          <div className="tiny muted ellipsis" title={g.path}>{g.path}</div>
          <div className="grant-flags tiny">
            <span className="flag on">read</span>
            <button className={`flag ${g.access.send ? "on" : ""}`} onClick={() => toggle(g, "send")} title="Share with Codex and Claude">
              share
            </button>
            {g.kind === "folder" && (
              <button className={`flag ${g.access.modify ? "on" : ""}`} onClick={() => toggle(g, "modify")} title="Allow saving and moving">
                change
              </button>
            )}
            <button className="link tiny danger-link" onClick={() => void props.run(() => desk.revoke(g.id), props.setNotice)}>
              Revoke
            </button>
          </div>
        </div>
      ))}
      <div className="row gap wrap">
        <button className="tiny-button" onClick={props.onAddFiles}>+ Files</button>
        <button className="tiny-button" onClick={props.onAddFolder}>+ Folder</button>
      </div>

      <div className="side-label row">
        <span>Apps</span>
      </div>
      <p className="tiny muted">Continuum can open documents in these apps. It doesn't operate their menus or windows.</p>
      {props.apps.map((a) => (
        <div key={a.id} className="grant row">
          <span className="small grow">{a.name}</span>
          <button className="link tiny danger-link" onClick={() => void props.run(() => desk.revokeApp(a.id))}>
            Remove
          </button>
        </div>
      ))}
      <button className="tiny-button" onClick={props.onAddApp}>+ App</button>
    </aside>
  );
}

function savedPath(action: DeskAction): string | null {
  if (action.kind !== "save") return null;
  if (action.state === "applied" && action.outcome?.startsWith("Saved ")) return action.outcome.slice(6);
  return action.payload.from ?? null;
}

function DeskTaskCard(props: {
  task: DeskTask;
  seatLabel?: string;
  roleName?: string;
  grants: Grant[];
  apps: AppGrant[];
  run: Runner;
  setNotice: (n: string) => void;
}) {
  const { task } = props;
  const [appId, setAppId] = useState<number | null>(null);
  const active = task.state === "running" || task.state === "queued";
  const app = appId ?? props.apps[0]?.id ?? null;
  const progress = task.events.filter((e) =>
    ["routed", "rerouted", "handoff_answered", "handed_on", "coordinator", "command", "note", "refused", "refused_access", "unexpected", "error", "applied", "action_failed", "discarded", "outputs", "plan"].includes(e.kind),
  );
  const chooseFolderAndSave = async (action: DeskAction) => {
    const folder = await open({ directory: true, multiple: false, title: "Save into which folder?" });
    if (typeof folder === "string") await props.run(() => desk.apply(action.id, folder), props.setNotice);
  };
  return (
    <div className={`desk-task ${task.state}`}>
      <div className="desk-request">{task.request}</div>
      <div className="desk-meta tiny">
        <span className={`owner ${task.agent}`}>
          {props.seatLabel ?? AGENT_LABEL[task.agent] ?? task.agent}
          {props.roleName ? ` · ${props.roleName}` : ""}
        </span>
        <span className={`status ${task.state}`}>{STATE_LABEL[task.state]}</span>
        {active && (
          <button className="link tiny danger-link" onClick={() => void props.run(() => desk.cancel(task.id))}>
            Stop
          </button>
        )}
      </div>
      {task.detail && <div className="small muted">{task.detail}</div>}
      {task.state === "handoff" &&
        (() => {
          const o = handoffOffer(task);
          if (!o) return null;
          return (
            <div className="row gap wrap">
              <button className="primary" onClick={() => void props.run(() => desk.handoff(task.id, o.suggest === "team" ? "team" : "accept"), props.setNotice)}>
                {o.suggest === "team" ? "Run as team" : `Hand off to ${screenName(o.to_title)}`}
              </button>
              <button onClick={() => void props.run(() => desk.handoff(task.id, "keep"), props.setNotice)}>
                {o.origin === "agent" ? "No thanks" : `Keep on ${screenName(o.from_title)}`}
              </button>
            </div>
          );
        })()}
      {task.state === "waiting_agent" && (
        <div className="row gap">
          {(() => {
            const other = task.agent === "codex" ? "claude-code" : "codex";
            return (
              <>
                <button onClick={() => void props.run(() => desk.reassign(task.id, other))}>
                  Give this task to {AGENT_LABEL[other]}
                </button>
                <span className="tiny muted">Only if you want {AGENT_LABEL[other]} to do it instead.</span>
              </>
            );
          })()}
        </div>
      )}
      {progress.length > 0 && (
        <ul className="desk-progress tiny">
          {progress.slice(-12).map((e) => (
            <li key={e.seq} className={e.kind}>
              {describeEvent(e.kind, e.payload)}
            </li>
          ))}
        </ul>
      )}
      {task.result && <div className="desk-result">{task.result}</div>}
      {task.actions.length > 0 && (
        <div className="desk-actions">
          {task.actions.map((a) => (
            <div key={a.id} className={`desk-action ${a.state}`}>
              <span className="small grow">{describeAction(a)}</span>
              {a.state === "proposed" && (
                <>
                  {a.kind === "save" && !a.payload.to ? (
                    <button onClick={() => void chooseFolderAndSave(a)}>Save to…</button>
                  ) : (
                    <button className="primary" onClick={() => void props.run(() => desk.apply(a.id), props.setNotice)}>
                      {a.payload.overwrite ? "Overwrite" : "Apply"}
                    </button>
                  )}
                  <button onClick={() => void props.run(() => desk.discard(a.id))}>Decline</button>
                </>
              )}
              {savedPath(a) && props.apps.length > 0 && (
                <button
                  disabled={app === null}
                  onClick={() => void props.run(() => desk.open(savedPath(a) as string, app as number), props.setNotice)}
                >
                  Open
                </button>
              )}
            </div>
          ))}
          {props.apps.length > 1 && (
            <label className="tiny muted">
              Open in{" "}
              <select value={app ?? undefined} onChange={(e) => setAppId(Number(e.target.value))}>
                {props.apps.map((x) => (
                  <option key={x.id} value={x.id}>
                    {x.name}
                  </option>
                ))}
              </select>
            </label>
          )}
        </div>
      )}
    </div>
  );
}

function describeEvent(kind: string, p: Record<string, unknown>): string {
  switch (kind) {
    case "command":
      return `ran ${String(p.command ?? "").replace(/^\/bin\/zsh -lc /, "")}${p.exit_code === 0 ? "" : ` (exit ${String(p.exit_code)})`}`;
    case "note":
      return String(p.text ?? "");
    case "refused":
      return `Refused a change: ${String(p.reason ?? "")}`;
    case "unexpected":
      return `The agent used an unexpected tool (${String(p.item)}); it was recorded.`;
    case "refused_access":
      return `Blocked ${String(p.tool)} ${String(p.target ?? "").split("/").pop()}: ${String(p.reason ?? "")}`;
    case "error":
      return `Agent: ${String(p.text ?? "")}`;
    case "outputs": {
      const files = (p.files as string[] | undefined) ?? [];
      return files.length ? `⇢ passed on: ${files.join(", ")}` : "⇢ passed on its summary";
    }
    case "plan":
      return `Planned ${String(p.steps)} step(s); final: ${String(p.final_step ?? "?")}`;
    case "routed":
      return `⇄ Orchestrator: runs on ${String(p.to_title ?? "this screen")}`;
    case "rerouted":
      return `⇄ Orchestrator moved this to ${String(p.to_title ?? "another screen")}: ${String(p.reason ?? "")}`;
    case "coordinator":
      return `⇄ Orchestrator: ${String(p.title)} coordinates (${String(p.reason)})`;
    case "handoff_answered":
      return p.choice === "keep" ? "⇄ You kept it here" : p.choice === "team" ? "⇄ Sent to the team" : "⇄ Handed over";
    case "handed_on":
      return `⇢ Asked to hand on to ${String(p.to_title ?? "another screen")}: ${String(p.task ?? "").slice(0, 120)}`;
    case "applied":
      return String(p.outcome ?? "Applied");
    case "action_failed":
      return `Not done: ${String(p.reason ?? "")}`;
    case "discarded":
      return `Discarded: ${String(p.reason ?? "")}`;
    default:
      return kind;
  }
}

function describeAction(a: DeskAction): string {
  const base = (p?: string | null) => (p ? p.split("/").pop() : "");
  if (a.kind === "save") {
    const where = a.payload.to ? `to ${a.payload.to}` : "(choose a folder)";
    if (a.state === "applied") return a.outcome ?? `Saved ${base(a.payload.name)}`;
    if (a.state !== "proposed") return `${base(a.payload.name)}: ${a.outcome ?? a.state}`;
    return `${a.payload.overwrite ? "Overwrite with" : "Save"} ${a.payload.name} ${where}`;
  }
  if (a.state === "applied") return a.outcome ?? "Moved";
  if (a.state !== "proposed") return `Move ${base(a.payload.from)}: ${a.outcome ?? a.state}`;
  return `${a.payload.overwrite ? "Move and overwrite" : "Move"} ${a.payload.from} → ${a.payload.to}`;
}
