// Every chat is a project: the stack picker, skills drawer, use-case gallery,
// setup log, checkpoints (undo), the changes review and the preview button.
import { useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  chat,
  errorText,
  memory,
  remote,
  type MemoryEntry,
  type MemoryView,
  type RemoteView,
  type TokenStats,
  points,
  preview,
  skills,
  type FileChange,
  type RestorePlan,
  type RestorePoint,
  type SkillInfo,
  type StackChoice,
  type AgentHealthInput,
  type ModelCatalog,
  type ModelPick,
  type ModelTier,
  type Role,
  type Seat,
  type SuggestionView,
  type TeamMember,
  type TeamPlan,
  type UsageHistory,
} from "./api";
import { USE_GROUPS, type UseCase } from "./uses";

// --------------------------------------------------------------- gallery

/** "What can I make?": ready-made starts that fill the console. */
export function UseGallery(props: { onPick: (use: UseCase) => void }) {
  const [group, setGroup] = useState(USE_GROUPS[0].id);
  const current = USE_GROUPS.find((g) => g.id === group) ?? USE_GROUPS[0];
  return (
    <div className="use-gallery">
      <h2>WHAT DO YOU WANT TO MAKE?</h2>
      <p className="use-sub">Every chat becomes a project with its own folder. Pick a start, or type anything below.</p>
      <div className="use-tabs" role="tablist">
        {USE_GROUPS.map((g) => (
          <button key={g.id} role="tab" aria-selected={g.id === group} className={g.id === group ? "on" : ""} onClick={() => setGroup(g.id)}>
            <span aria-hidden>{g.glyph}</span> {g.label.toUpperCase()}
          </button>
        ))}
      </div>
      <div className="use-grid">
        {current.uses.map((u) => (
          <button key={u.title} className="use-card" onClick={() => props.onPick(u)} title={u.prompt}>
            <span className="use-title">{u.title}</span>
            <span className="use-meta">
              {u.stack ? u.stack.replace(/-/g, " ") : "any stack"}
              {u.team ? " · team" : ""}
            </span>
          </button>
        ))}
      </div>
    </div>
  );
}

// -------------------------------------------------------- suggested team

const KIND_TAG: Record<TeamMember["kind"], string> = { coordinator: "PLANS", worker: "BUILDS", reviewer: "CHECKS" };
const AGENT_NAME = (agent: string) => (agent === "claude-code" ? "CLAUDE" : "CODEX");
const CLAUDE_EFFORTS = ["low", "medium", "high", "xhigh", "max"];
const PLAN_LABEL: Record<TeamPlan, string> = { best: "BEST RESULT", balanced: "BALANCED", lowest: "LOWEST USAGE" };
const PLAN_NOTE: Record<TeamPlan, string> = {
  best: "strongest models, a reviewer checks",
  balanced: "strong models where it's hard",
  lowest: "fewest runs, light models",
};

/** A suggestion being looked at: the request, the three plans and the user's edits to each. */
export interface SuggestionState {
  text: string;
  view: SuggestionView;
  plan: TeamPlan;
  members: Record<TeamPlan, TeamMember[]>;
}

export function suggestionState(text: string, view: SuggestionView): SuggestionState {
  const members = { best: [], balanced: [], lowest: [] } as Record<TeamPlan, TeamMember[]>;
  for (const p of view.plans) members[p.plan] = p.members;
  return { text, view, plan: "balanced", members };
}

/** "Coordinator plans · A and B do the work · QA checks", as the backend says it. */
export function describeTeam(members: TeamMember[]): string {
  const names = (kind: TeamMember["kind"]) => members.filter((m) => m.kind === kind).map((m) => m.role_name);
  const list = (xs: string[]) => (xs.length < 2 ? xs.join("") : `${xs.slice(0, -1).join(", ")} and ${xs[xs.length - 1]}`);
  const workers = names("worker");
  const parts: string[] = [];
  const [lead] = names("coordinator");
  if (lead) parts.push(`${lead} plans`);
  if (workers.length) parts.push(`${list(workers)} ${workers.length === 1 ? "does" : "do"} the work`);
  const [check] = names("reviewer");
  if (check) parts.push(`${check} checks`);
  return parts.join(" · ");
}

const modelsOf = (models: ModelCatalog, agent: string) => (agent === "claude-code" ? models.claude : models.codex);

/** The efforts a pick can use: Claude takes every level; Codex what the model offers. */
export function effortsFor(models: ModelCatalog, agent: string, model: string | null): string[] {
  if (agent === "claude-code") return CLAUDE_EFFORTS;
  const m = model ? models.codex.find((x) => x.id === model) : (models.codex.find((x) => x.is_default) ?? models.codex[0]);
  return m?.efforts.length ? m.efforts : ["low", "medium", "high"];
}

/** The nearest effort at or below `want` that the list has. */
export function nearestEffort(want: string | null, offered: string[]): string | null {
  if (!want) return null;
  const ladder = ["minimal", "low", "medium", "high", "xhigh", "max"];
  for (let i = ladder.indexOf(want); i >= 0; i--) if (offered.includes(ladder[i])) return ladder[i];
  return offered[0] ?? null;
}

/** The pick a plan gives a member (mirrors the backend's `tier_for`). */
export function planPick(models: ModelCatalog, plan: TeamPlan, agent: string, kind: TeamMember["kind"], category: string): ModelPick {
  const heavy = ["build", "design", "data"].includes(category);
  const [tier, effort]: [ModelTier, string] =
    plan === "best"
      ? kind === "coordinator"
        ? ["top", "high"]
        : kind === "reviewer"
          ? ["strong", "high"]
          : heavy
            ? ["top", "xhigh"]
            : ["strong", "high"]
      : plan === "balanced"
        ? kind === "coordinator"
          ? ["strong", "medium"]
          : kind === "reviewer"
            ? ["standard", "medium"]
            : heavy
              ? ["strong", "high"]
              : ["standard", "medium"]
        : heavy
          ? ["standard", "medium"]
          : ["light", "low"];
  if (agent === "claude-code") {
    const m = models.claude.find((x) => x.tier === tier);
    return { model: m?.id ?? null, effort };
  }
  const light = models.codex.find((x) => x.tier === "light");
  const model = tier === "light" && light ? light.id : null;
  const offered = effortsFor(models, "codex", model);
  return { model, effort: nearestEffort(effort, models.codex.length ? offered : ["low", "medium", "high"]) };
}

function tokens(n: number): string {
  return n >= 1_000_000 ? `${(n / 1_000_000).toFixed(1)}M` : n >= 1000 ? `${Math.round(n / 1000)}k` : String(n);
}

/** Runs a team needs (a team with no coordinator has its first worker plan too) and their tokens at the user's usual run size. */
export function estimate(members: TeamMember[], history: UsageHistory): { runs: number; tokens: number | null; missing: string[] } {
  const team = members.length > 1;
  const planner = team && !members.some((m) => m.kind === "coordinator") ? members[0] : null;
  const runs = [...members, ...(planner ? [planner] : [])];
  let total = 0;
  const missing = new Set<string>();
  for (const m of runs) {
    const median = m.agent === "claude-code" ? history.claude_median : history.codex_median;
    if (median == null) missing.add(m.agent === "claude-code" ? "Claude" : "Codex");
    else total += median;
  }
  return { runs: runs.length, tokens: missing.size === runs.length ? null : total, missing: [...missing] };
}

/**
 * Before a new project starts: the teams Continuum suggests for the request,
 * as three plans (best result, balanced, lowest usage), ready to go in one
 * click. Members can be dropped or added, moved between Codex and Claude,
 * and given another model or effort; screens the user already has are
 * reused.
 */
export function TeamSuggestPanel(props: {
  suggestion: SuggestionState;
  seats: Seat[];
  roles: Role[];
  health: AgentHealthInput;
  busy: boolean;
  soloLabel: string;
  onChange: (next: SuggestionState) => void;
  onAccept: () => void;
  onSolo: () => void;
  onBack: () => void;
}) {
  const { suggestion, health } = props;
  const { view, plan } = suggestion;
  const members = suggestion.members[plan];
  const models = view.models;
  const fresh = members.filter((m) => !m.seat_id).length;
  const reused = members.length - fresh;
  const ready = (agent: string) => (agent === "claude-code" ? health.claude_ready : health.codex_ready);
  const used = (agent: string) => Math.round(agent === "claude-code" ? health.claude_used : health.codex_used);
  const team = members.length > 1;
  const leftOut = view.plans.find((p) => p.plan === plan)?.left_out ?? [];
  const setMembers = (next: TeamMember[]) => props.onChange({ ...suggestion, members: { ...suggestion.members, [plan]: next } });
  const update = (i: number, change: Partial<TeamMember>) => setMembers(members.map((m, j) => (j === i ? { ...m, ...change } : m)));
  const setPick = (i: number, pick: ModelPick) => {
    const m = members[i];
    const name = modelsOf(models, m.agent).find((x) => x.id === pick.model)?.name ?? "Default model";
    update(i, { model: { ...m.model, pick, label: pick.effort ? `${name} · ${pick.effort}` : name } });
  };
  const swap = (i: number) => {
    const m = members[i];
    const to = m.agent === "codex" ? "claude-code" : "codex";
    // The plan's choice for this kind of work on the other agent.
    const pick = planPick(models, plan, to, m.kind, m.category);
    update(i, { agent: to, model: { ...m.model, pick } });
  };
  const drop = (i: number) => setMembers(members.filter((_, j) => j !== i));
  const [adding, setAdding] = useState(false);
  const [roleQuery, setRoleQuery] = useState("");
  const addRole = (role: Role) => {
    const kind: TeamMember["kind"] =
      role.id === "builtin:project-coordinator" || role.id === "builtin:product-planner"
        ? "coordinator"
        : role.id === "builtin:qa-engineer" || role.id === "builtin:code-reviewer"
          ? "reviewer"
          : "worker";
    const taken = new Set(members.map((m) => m.seat_id).filter(Boolean));
    const seat = props.seats.find((s) => s.role_id === role.id && !taken.has(s.id));
    const count = (a: string) => members.filter((m) => m.agent === a && !m.seat_id).length;
    const agent =
      seat?.agent ??
      (role.suggested_agent !== "any" && ready(role.suggested_agent)
        ? role.suggested_agent
        : count("claude-code") < count("codex") && ready("claude-code")
          ? "claude-code"
          : "codex");
    const pick = planPick(models, plan, agent, kind, role.category);
    const member: TeamMember = {
      role_id: role.id,
      role_name: role.name,
      category: role.category,
      agent,
      reason: "you added it",
      seat_id: seat?.id ?? null,
      kind,
      model: { pick, label: "", why: "picked by the plan for this kind of work" },
    };
    // Coordinators lead, reviewers come last.
    const next = kind === "coordinator" ? [member, ...members] : kind === "reviewer" ? [...members, member] : (() => {
      const at = members.findIndex((m) => m.kind === "reviewer");
      return at < 0 ? [...members, member] : [...members.slice(0, at), member, ...members.slice(at)];
    })();
    setMembers(next);
    setAdding(false);
    setRoleQuery("");
  };
  const addable = props.roles
    .filter((r) => !members.some((m) => m.role_id === r.id))
    .filter((r) => {
      const q = roleQuery.trim().toLowerCase();
      return !q || `${r.name} ${r.summary} ${r.category}`.toLowerCase().includes(q);
    });
  const est = estimate(members, view.history);
  // Enter starts the team; the panel is shown from its top.
  const panel = useRef<HTMLDivElement>(null);
  const accept = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    accept.current?.focus({ preventScroll: true });
    const body = panel.current?.closest(".md-body");
    if (body) body.scrollTop = 0;
  }, []);
  return (
    <div className="team-suggest" role="region" aria-label="Suggested team" ref={panel}>
      <h2>SUGGESTED TEAM FOR THIS PROJECT</h2>
      <p className="ts-request" title={suggestion.text}>“{suggestion.text}”</p>
      <div className="ts-plans" role="tablist" aria-label="Plans">
        {view.plans.map((p) => {
          const list = suggestion.members[p.plan];
          const e = estimate(list, view.history);
          return (
            <button
              key={p.plan}
              role="tab"
              aria-selected={p.plan === plan}
              className={`ts-plan ${p.plan === plan ? "on" : ""}`}
              onClick={() => props.onChange({ ...suggestion, plan: p.plan })}
              disabled={props.busy}
            >
              <b>
                {PLAN_LABEL[p.plan]}
                {p.plan === "balanced" ? " ★" : ""}
              </b>
              <span>
                {list.length} screen{list.length === 1 ? "" : "s"} · {PLAN_NOTE[p.plan]}
              </span>
              <span className="ts-plan-cost">
                {e.tokens != null ? `≈ ${tokens(e.tokens)} tokens` : `${e.runs} run${e.runs === 1 ? "" : "s"}`}
              </span>
            </button>
          );
        })}
      </div>
      <p className="ts-summary">{members.length ? describeTeam(members) : "No one on the team yet."}</p>
      <ol className="ts-members">
        {members.map((m, i) => {
          const seat = m.seat_id ? props.seats.find((s) => s.id === m.seat_id) : null;
          const options = modelsOf(models, m.agent);
          const efforts = effortsFor(models, m.agent, m.model.pick.model);
          return (
            <li key={m.role_id} className={`ts-member kind-${m.kind}`}>
              <span className="ts-kind">{KIND_TAG[m.kind]}</span>
              <span className="ts-role">
                <b>{m.role_name}</b>
                <span className="ts-reason">{m.reason}</span>
              </span>
              <button
                className={`ts-agent agent-${m.agent}`}
                onClick={() => swap(i)}
                disabled={!!seat || props.busy}
                title={seat ? `Your screen “${seat.label}” keeps its agent` : "Switch this screen between Codex and Claude"}
              >
                {AGENT_NAME(m.agent)}
                {!seat && " ⇄"}
              </button>
              <button className="ts-drop" onClick={() => drop(i)} disabled={props.busy} title={`Leave ${m.role_name} out`} aria-label={`Leave ${m.role_name} out`}>
                ✕
              </button>
              <span className="ts-model">
                <select
                  aria-label={`Model for ${m.role_name}`}
                  value={m.model.pick.model ?? ""}
                  disabled={props.busy}
                  onChange={(e) => {
                    const model = e.target.value || null;
                    setPick(i, { model, effort: nearestEffort(m.model.pick.effort, effortsFor(models, m.agent, model)) });
                  }}
                  title={options.find((o) => o.id === m.model.pick.model)?.description ?? "The agent's own default model"}
                >
                  <option value="">{m.agent === "codex" ? `Default${models.codex.find((x) => x.is_default) ? ` (${models.codex.find((x) => x.is_default)?.name})` : ""}` : "Default"}</option>
                  {options
                    .filter((o) => !(m.agent === "codex" && o.is_default))
                    .map((o) => (
                      <option key={o.id} value={o.id}>
                        {o.name}
                      </option>
                    ))}
                </select>
                <select
                  aria-label={`Effort for ${m.role_name}`}
                  value={m.model.pick.effort ?? ""}
                  disabled={props.busy}
                  onChange={(e) => setPick(i, { ...m.model.pick, effort: e.target.value || null })}
                  title="How hard the model thinks: more effort, more tokens"
                >
                  <option value="">default effort</option>
                  {efforts.map((x) => (
                    <option key={x} value={x}>
                      {x}
                    </option>
                  ))}
                </select>
                <span className="ts-where">
                  {m.model.why ? `${m.model.why} · ` : ""}
                  {seat ? `YOUR “${seat.label.toUpperCase()}”` : "NEW SCREEN"}
                  {!ready(m.agent) && <em> · NOT READY</em>}
                </span>
              </span>
            </li>
          );
        })}
      </ol>
      {adding ? (
        <div className="ts-add">
          <input
            autoFocus
            placeholder="Search roles: designer, SEO, tester, writer…"
            value={roleQuery}
            onChange={(e) => setRoleQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") setAdding(false);
              if (e.key === "Enter" && addable[0]) addRole(addable[0]);
            }}
          />
          <div className="ts-add-list">
            {addable.slice(0, 40).map((r) => (
              <button key={r.id} onClick={() => addRole(r)} title={r.summary}>
                <b>{r.name}</b>
                <span>{r.summary}</span>
              </button>
            ))}
            {!addable.length && <span className="tiny muted">No role matches. Make one under ROLES.</span>}
          </div>
          <button className="link" onClick={() => setAdding(false)}>
            CANCEL
          </button>
        </div>
      ) : (
        <button
          className="ts-add-button"
          onClick={() => setAdding(true)}
          disabled={props.busy || members.length >= 6}
          title={members.length >= 6 ? "A team has at most 6 members" : "Add any role to this team"}
        >
          + ADD ROLE
        </button>
      )}
      <p className="ts-foot tiny">
        {fresh > 0 && `${fresh} new screen${fresh === 1 ? "" : "s"}`}
        {fresh > 0 && reused > 0 && " · "}
        {reused > 0 && `${reused} of yours`}
        {members.length > 0 && ` · ${est.runs} agent run${est.runs === 1 ? "" : "s"} at least`}
        {est.tokens != null && ` · ≈ ${tokens(est.tokens)} tokens at your usual run size`}
        {` · Codex ${used("codex")}% used, Claude ${used("claude-code")}% used`}
        <br />
        {view.history.codex_runs + view.history.claude_runs > 0 ? (
          <>
            Your recent runs:
            {view.history.codex_median != null && ` Codex ≈ ${tokens(view.history.codex_median)}/run (${view.history.codex_runs})`}
            {view.history.claude_median != null && ` · Claude ≈ ${tokens(view.history.claude_median)}/run (${view.history.claude_runs})`}
            {est.missing.length > 0 && ` · no history yet for ${est.missing.join(" or ")}`}. Stronger models and higher effort use more.
          </>
        ) : (
          <>No usage history yet: estimates appear after your first runs. Stronger models and higher effort use more.</>
        )}
        {models.codex_note && (
          <>
            <br />
            {models.codex_note}
          </>
        )}
        {leftOut.length > 0 && (
          <>
            <br />
            No room for {leftOut.join(", ")} (12 screens at most).
          </>
        )}
        {fresh > view.room && (
          <>
            <br />
            <em>Only {view.room} more screen(s) fit. Leave someone out.</em>
          </>
        )}
      </p>
      <div className="ts-actions">
        <button ref={accept} className="primary" disabled={props.busy || members.length === 0 || fresh > view.room} onClick={props.onAccept}>
          {props.busy
            ? "SETTING UP…"
            : team
              ? "START WITH THIS TEAM ▶"
              : `START WITH ${members[0]?.role_name.toUpperCase() ?? "IT"} ▶`}
        </button>
        <button onClick={props.onSolo} disabled={props.busy} title="Skip the suggestion and start on the screen you picked">
          {props.soloLabel}
        </button>
        <button className="link" onClick={props.onBack} disabled={props.busy}>
          BACK
        </button>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------- memory

const MEMORY_KINDS = ["preference", "decision", "fact", "lesson"] as const;

function ago(at: number): string {
  const s = Math.max(0, (Date.now() - at) / 1000);
  if (s < 90) return "just now";
  if (s < 5400) return `${Math.round(s / 60)} min ago`;
  if (s < 129600) return `${Math.round(s / 3600)} h ago`;
  return `${Math.round(s / 86400)} d ago`;
}

/**
 * The MEMORY drawer: the universal memory every agent shares. Agents add
 * notes with a REMEMBER: section in their final message; here they can be
 * searched, added, edited, pinned (always given to agents) and deleted.
 */
export function MemoryPanel(props: { projectId: string | null; projectName: string | null }) {
  const [view, setView] = useState<MemoryView | null>(null);
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<"all" | "global" | "project">(props.projectId ? "project" : "all");
  const [draft, setDraft] = useState("");
  const [kind, setKind] = useState<string>("preference");
  const [here, setHere] = useState(false);
  const [editing, setEditing] = useState<{ id: number; text: string; kind: string } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const scope = filter === "global" ? "global" : filter === "project" ? props.projectId : null;
  const load = useMemo(
    () => () => {
      memory
        .list(query.trim() || null, scope, props.projectId)
        .then(setView)
        .catch((e) => setError(errorText(e)));
    },
    [query, scope, props.projectId],
  );
  useEffect(() => {
    const t = window.setTimeout(load, 200);
    return () => window.clearTimeout(t);
  }, [load]);
  useEffect(() => {
    // Agents add notes as they finish; refresh when they do.
    let timer = 0;
    const later = () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(load, 400);
    };
    const stops = [listen("continuum-memory", later), listen("continuum-desk", later)];
    return () => {
      window.clearTimeout(timer);
      stops.forEach((p) => void p.then((f) => f()));
    };
  }, [load]);
  const act = async (work: () => Promise<unknown>) => {
    setError(null);
    try {
      await work();
      load();
    } catch (e) {
      setError(errorText(e));
    }
  };
  const add = () => {
    const text = draft.trim();
    if (!text) return;
    void act(async () => {
      await memory.add(text, kind, here && props.projectId ? props.projectId : "global");
      setDraft("");
    });
  };
  const [importing, setImporting] = useState(false);
  const [report, setReport] = useState<string | null>(null);
  const [stats, setStats] = useState<TokenStats | null>(null);
  useEffect(() => {
    memory.tokenStats().then(setStats).catch(() => setStats(null));
  }, [view]);
  const importFrom = async (directory: boolean) => {
    const picked = await openDialog({
      multiple: true,
      directory,
      title: directory ? "Import folders into memory" : "Import files into memory",
    });
    const paths = Array.isArray(picked) ? picked : picked ? [picked] : [];
    if (!paths.length) return;
    setImporting(true);
    setReport(null);
    await act(async () => {
      const r = await memory.importPaths(paths, here && props.projectId ? props.projectId : "global");
      setReport(
        `Read ${r.files} file(s)${r.conversations ? ` and ${r.conversations} chat(s)` : ""}: ${r.added} new note(s), ${r.merged} already known.${r.skipped.length ? ` Skipped: ${r.skipped.slice(0, 4).join("; ")}${r.skipped.length > 4 ? "…" : ""}` : ""}`,
      );
    });
    setImporting(false);
  };
  const where = (m: MemoryEntry) =>
    m.scope === "global" ? "everywhere" : m.scope === props.projectId ? (props.projectName ?? "this project") : "another project";
  return (
    <div className="memory-panel">
      <p className="tiny muted">
        Every agent gets the notes that fit its request (★ pinned ones always) and adds what it learns. Preferences
        apply everywhere; decisions and lessons stay with their project.
        {view && ` ${view.global} everywhere${props.projectId ? ` · ${view.project} in this project` : ""}.`}
      </p>
      <div className="memory-add">
        <textarea
          value={draft}
          placeholder="Remember… e.g. “I prefer TypeScript and short answers”"
          maxLength={400}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) add();
          }}
        />
        <div className="memory-add-row">
          <select value={kind} onChange={(e) => setKind(e.target.value)} aria-label="Kind of note">
            {MEMORY_KINDS.map((k) => (
              <option key={k} value={k}>
                {k}
              </option>
            ))}
          </select>
          {props.projectId && (
            <label className="tiny">
              <input type="checkbox" checked={here} onChange={(e) => setHere(e.target.checked)} /> only this project
            </label>
          )}
          <button className="primary" onClick={add} disabled={!draft.trim()}>
            + REMEMBER
          </button>
        </div>
      </div>
      <div className="memory-import">
        <button onClick={() => void importFrom(false)} disabled={importing} title="Documents, notes, PDFs, Word files, spreadsheets, code, or a ChatGPT/Claude export (.zip or conversations.json)">
          ⇪ IMPORT FILES
        </button>
        <button onClick={() => void importFrom(true)} disabled={importing}>
          ⇪ IMPORT FOLDER
        </button>
        {importing && <span className="tiny muted">Reading…</span>}
      </div>
      {report && <p className="tiny memory-report">{report}</p>}
      {stats && stats.stats.prompts > 0 && (
        <p className="tiny muted token-stats" title="The token minimizer picks the notes and earlier results worth their tokens, compresses long context, and learns from every run.">
          ⚡ Token minimizer: ≈ {stats.stats.tokens_saved >= 1000 ? `${Math.round(stats.stats.tokens_saved / 1000)}k` : stats.stats.tokens_saved} tokens saved over {stats.stats.prompts} prompt(s); learned from {stats.codex.runs + stats.claude.runs} run(s)
          {stats.notes_judged > 0 && `, ${Math.round((100 * stats.notes_used) / stats.notes_judged)}% of chosen notes used`}.
        </p>
      )}
      <div className="memory-filter">
        <input value={query} placeholder="Search memory" onChange={(e) => setQuery(e.target.value)} />
        <span className="md-tabs">
          {(props.projectId ? (["project", "global", "all"] as const) : (["all", "global"] as const)).map((f) => (
            <button key={f} className={filter === f ? "on" : ""} onClick={() => setFilter(f)}>
              {f === "project" ? "THIS PROJECT" : f === "global" ? "EVERYWHERE" : "ALL"}
            </button>
          ))}
        </span>
      </div>
      {error && <p className="error small">{error}</p>}
      <ul className="memory-list">
        {view?.entries.map((m) => (
          <li key={m.id} className={`memory-item kind-${m.kind} ${m.pinned ? "pinned" : ""}`}>
            <button
              className={`memory-pin ${m.pinned ? "on" : ""}`}
              title={m.pinned ? "Pinned: every agent gets it. Click to unpin." : "Pin: every agent gets it"}
              aria-label={m.pinned ? "Unpin" : "Pin"}
              onClick={() => void act(() => memory.update(m.id, m.text, m.kind, !m.pinned, m.scope))}
            >
              ★
            </button>
            <div className="memory-body">
              {editing?.id === m.id ? (
                <div className="memory-edit">
                  <textarea value={editing.text} maxLength={400} onChange={(e) => setEditing({ ...editing, text: e.target.value })} />
                  <div className="memory-add-row">
                    <select value={editing.kind} onChange={(e) => setEditing({ ...editing, kind: e.target.value })}>
                      {MEMORY_KINDS.map((k) => (
                        <option key={k} value={k}>
                          {k}
                        </option>
                      ))}
                    </select>
                    <button
                      className="primary"
                      onClick={() =>
                        void act(async () => {
                          await memory.update(m.id, editing.text, editing.kind, m.pinned, m.scope);
                          setEditing(null);
                        })
                      }
                    >
                      SAVE
                    </button>
                    <button className="link" onClick={() => setEditing(null)}>
                      CANCEL
                    </button>
                  </div>
                </div>
              ) : (
                <p className="memory-text" onClick={() => setEditing({ id: m.id, text: m.text, kind: m.kind === "summary" ? "fact" : m.kind })} title="Click to edit">
                  <span className="memory-kind">{m.kind}</span> {m.text}
                </p>
              )}
              <span className="memory-meta tiny">
                {where(m)} · {m.source === "you" ? "you" : m.source} · {ago(m.updated_at)}
                {m.uses > 0 && ` · used ${m.uses}×`}
                {m.seen > 1 && ` · learned ${m.seen}×`}
              </span>
            </div>
            <span className="memory-actions">
              {m.scope !== "global" && (
                <button className="link tiny" title="Make it apply everywhere" onClick={() => void act(() => memory.update(m.id, m.text, m.kind, m.pinned, "global"))}>
                  ↑ ALL
                </button>
              )}
              <button className="link tiny danger" aria-label="Forget" title="Forget this note" onClick={() => void act(() => memory.remove(m.id))}>
                ✕
              </button>
            </span>
          </li>
        ))}
        {view && !view.entries.length && (
          <li className="tiny muted">
            {query ? "Nothing matches." : "Nothing yet. Agents add notes as they work, or add your own above."}
          </li>
        )}
      </ul>
    </div>
  );
}

// ---------------------------------------------------------------- remote

/**
 * REMOTE: control Continuum from Telegram. The user makes their own bot
 * with @BotFather, pastes its token (kept in the macOS Keychain), and pairs
 * their Telegram account with a one-time code.
 */
export function RemotePanel() {
  const [view, setView] = useState<RemoteView | null>(null);
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [now, setNow] = useState(Date.now());
  const load = () => remote.status().then(setView).catch((e) => setError(errorText(e)));
  useEffect(() => {
    void load();
    const stop = listen("continuum-remote", () => void load());
    const t = window.setInterval(() => setNow(Date.now()), 1000);
    return () => {
      void stop.then((f) => f());
      window.clearInterval(t);
    };
  }, []);
  const act = async (work: () => Promise<RemoteView>) => {
    setBusy(true);
    setError(null);
    try {
      setView(await work());
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  if (!view) return <p className="tiny muted">Loading…</p>;
  const left = view.code_expires_at ? Math.max(0, Math.round((view.code_expires_at - now) / 1000)) : 0;
  return (
    <div className="remote-panel">
      <p className="tiny muted">
        Check on your agents, start work, stop tasks and get told when things finish, from Telegram on your phone.
        Messages pass through Telegram's servers (bot chats aren't end-to-end encrypted). Only the Telegram account you pair can control Continuum.
      </p>
      {error && <p className="error small">{error}</p>}
      {view.last_error && <p className="error small">{view.last_error}</p>}
      {!view.connected ? (
        <ol className="remote-steps">
          <li>
            In Telegram, open{" "}
            <button className="link" onClick={() => void remote.open("botfather").catch((e) => setError(errorText(e)))}>
              @BotFather
            </button>
            , send <code>/newbot</code>, and pick a name and a username for your bot.
          </li>
          <li>BotFather replies with a token like <code>123456789:AA…</code>. Paste it here:</li>
          <li className="remote-token">
            <input
              type="password"
              autoComplete="off"
              spellCheck={false}
              placeholder="Bot token"
              value={token}
              onChange={(e) => setToken(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && token.trim()) void act(() => remote.connect(token.trim()).finally(() => setToken("")));
              }}
            />
            <button className="primary" disabled={busy || !token.trim()} onClick={() => void act(() => remote.connect(token.trim()).finally(() => setToken("")))}>
              {busy ? "CHECKING…" : "CONNECT"}
            </button>
          </li>
          <li className="tiny muted">Continuum checks the token with Telegram and keeps it in your macOS Keychain, not in its database.</li>
        </ol>
      ) : (
        <>
          <p className="remote-bot">
            Bot <b>@{view.bot}</b> · {view.polling ? <span className="ok">listening</span> : <span className="muted">not listening</span>}
          </p>
          {view.paired ? (
            <p>
              Paired with <b>{view.paired}</b>. Send <code>/help</code> to your bot to see what it can do.
            </p>
          ) : view.code && left > 0 ? (
            <div className="remote-pair">
              <p>Pair your Telegram account: open your bot and send</p>
              <p className="remote-code">/pair {view.code}</p>
              <p className="tiny muted">
                or{" "}
                <button className="link" onClick={() => void remote.open("bot").catch((e) => setError(errorText(e)))}>
                  open @{view.bot}
                </button>{" "}
                and press Start. The code works for {Math.floor(left / 60)}:{String(left % 60).padStart(2, "0")} more.
              </p>
            </div>
          ) : (
            <p className="tiny">
              Not paired. <button className="link" onClick={() => void act(remote.newCode)}>MAKE A PAIRING CODE</button>
            </p>
          )}
          <label className="remote-option">
            <input type="checkbox" checked={view.notify} onChange={(e) => void act(() => remote.options(e.target.checked, view.allow_approvals))} />
            Tell me when work finishes, fails or needs me
          </label>
          <label className="remote-option">
            <input
              type="checkbox"
              checked={view.allow_approvals}
              onChange={(e) => void act(() => remote.options(view.notify, e.target.checked))}
            />
            Let me answer agents' approval requests from Telegram (each answer applies once)
          </label>
          <div className="row gap">
            {view.paired && (
              <button onClick={() => void act(remote.newCode)} disabled={busy} title="Pair a different Telegram account">
                PAIR AGAIN
              </button>
            )}
            <button className="danger" onClick={() => void act(remote.disconnect)} disabled={busy}>
              DISCONNECT
            </button>
          </div>
          <p className="tiny muted">
            Disconnecting stops listening and removes the token from the Keychain. To revoke the token itself, send
            <code> /revoke</code> or <code>/token</code> to @BotFather.
          </p>
        </>
      )}
      <details className="tiny remote-help">
        <summary>What the bot understands</summary>
        <p>
          <code>/status</code> screens and running work · <code>/new &lt;request&gt;</code> start a project · any
          text goes to the current project · <code>/projects</code>, <code>/use N</code> · <code>/screens</code>,{" "}
          <code>/screen N</code> · <code>/stop</code> · <code>/approvals</code> · <code>/remember &lt;note&gt;</code> ·{" "}
          <code>/recall &lt;words&gt;</code> · <code>/usage</code> · <code>/unpair</code>
        </p>
      </details>
    </div>
  );
}

// ---------------------------------------------------------- stack picker

export interface StackPick {
  id: string | null;
  other: string | null;
  name: string;
}

/** The STACK ▾ picker: search, groups, missing-tool tags, and "Other…". */
export function StackPicker(props: { value: StackPick | null; onPick: (pick: StackPick | null) => void; onClose: () => void }) {
  const [stacks, setStacks] = useState<StackChoice[] | null>(null);
  const [query, setQuery] = useState("");
  const [other, setOther] = useState(props.value?.other ?? "");
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    chat.stacks().then(setStacks).catch((e) => setError(errorText(e)));
  }, []);
  const groups = useMemo(() => {
    const q = query.trim().toLowerCase();
    const shown = (stacks ?? []).filter(
      (s) => !q || `${s.name} ${s.summary} ${s.group_label} ${s.id}`.toLowerCase().includes(q),
    );
    const out: { label: string; items: StackChoice[] }[] = [];
    for (const s of shown) {
      const g = out.find((x) => x.label === s.group_label);
      if (g) g.items.push(s);
      else out.push({ label: s.group_label, items: [s] });
    }
    return out;
  }, [stacks, query]);
  return (
    <div className="overlay" onClick={props.onClose}>
      <div className="modal stack-picker" onClick={(e) => e.stopPropagation()} role="dialog" aria-label="Choose a stack">
        <div className="row">
          <h3>Start from a stack</h3>
          <button className="link" onClick={props.onClose} aria-label="Close">✕</button>
        </div>
        <p className="small muted">
          Continuum runs the stack's official setup when its tools are installed, otherwise it writes a small starter.
          Agents get the stack's commands in AGENTS.md.
        </p>
        <input autoFocus placeholder="Search: Next.js, Rust, game, bot, Python…" value={query} onChange={(e) => setQuery(e.target.value)} />
        {error && <div className="banner error">{error}</div>}
        <div className="stack-list">
          {!stacks && !error && <p className="small muted">Loading stacks…</p>}
          {groups.map((g) => (
            <div key={g.label} className="stack-group">
              <div className="stack-group-label">{g.label}</div>
              {g.items.map((s) => (
                <button
                  key={s.id}
                  className={`stack-item ${props.value?.id === s.id ? "on" : ""}`}
                  title={s.command ? `Runs: ${s.command}` : "Writes a built-in starter"}
                  onClick={() => {
                    props.onPick({ id: s.id, other: null, name: s.name });
                    props.onClose();
                  }}
                >
                  <span className="stack-name">{s.name}</span>
                  <span className="stack-summary">{s.summary}</span>
                  {s.missing.length > 0 && <span className="stack-needs">needs {s.missing.join(" + ")} · starter</span>}
                </button>
              ))}
            </div>
          ))}
        </div>
        <div className="stack-other">
          <input placeholder="Other stack, e.g. “SolidStart with Drizzle”" value={other} onChange={(e) => setOther(e.target.value)} />
          <button
            disabled={!other.trim()}
            onClick={() => {
              props.onPick({ id: null, other: other.trim(), name: other.trim() });
              props.onClose();
            }}
          >
            USE THIS
          </button>
          <button
            className="link"
            onClick={() => {
              props.onPick(null);
              props.onClose();
            }}
          >
            No stack
          </button>
        </div>
      </div>
    </div>
  );
}

// ---------------------------------------------------------- skills drawer

/** Skills: in a project, turned on or off for it; before a chat, picked for
 *  the next project. The user can also write their own. */
export function SkillsPanel(props: {
  projectId: string | null;
  chosen: string[];
  onChosen: (names: string[]) => void;
}) {
  const [all, setAll] = useState<SkillInfo[] | null>(null);
  const [installed, setInstalled] = useState<string[]>([]);
  const [query, setQuery] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [draft, setDraft] = useState<{ name: string; description: string; body: string } | null>(null);
  const reload = () => {
    skills.catalog().then(setAll).catch((e) => setError(errorText(e)));
    if (props.projectId) skills.inProject(props.projectId).then(setInstalled).catch((e) => setError(errorText(e)));
  };
  useEffect(reload, [props.projectId]);
  const on = (name: string) => (props.projectId ? installed.includes(name) : props.chosen.includes(name));
  const toggle = (name: string) => {
    setError(null);
    if (props.projectId) {
      skills
        .set(props.projectId, name, !on(name))
        .then(setInstalled)
        .catch((e) => setError(errorText(e)));
    } else {
      props.onChosen(on(name) ? props.chosen.filter((n) => n !== name) : [...props.chosen, name]);
    }
  };
  const q = query.trim().toLowerCase();
  const [agentFilter, setAgentFilter] = useState<"all" | "claude" | "codex">("all");
  const shown = (all ?? [])
    .filter((s) => !q || `${s.name} ${s.description} ${s.category}`.toLowerCase().includes(q))
    .filter((s) => agentFilter === "all" || s.target === agentFilter);
  const categories = [...new Set(shown.map((s) => s.category))];
  return (
    <div className="skills-panel">
      <p className="tiny muted">
        {props.projectId
          ? "Skills on for this project are in .agents/skills (Codex) and .claude/skills (Claude). Screens' roles add their own."
          : "Pick skills for your next project. Its stack and the screen's role add theirs automatically."}
      </p>
      <input placeholder={`Search ${all?.length ?? ""} skills`} value={query} onChange={(e) => setQuery(e.target.value)} />
      <span className="md-tabs skills-agents">
        {(["all", "claude", "codex"] as const).map((a) => (
          <button key={a} className={agentFilter === a ? "on" : ""} onClick={() => setAgentFilter(a)}>
            {a === "all" ? "ALL" : a === "claude" ? "FOR CLAUDE" : "FOR CODEX"}
          </button>
        ))}
      </span>
      {error && <div className="banner error">{error}</div>}
      {categories.map((c) => (
        <div key={c} className="skill-group">
          <div className="stack-group-label">{c.toUpperCase()}</div>
          {shown
            .filter((s) => s.category === c)
            .map((s) => (
              <label key={s.name} className={`skill-row ${on(s.name) ? "on" : ""}`} title={s.description}>
                <input type="checkbox" checked={on(s.name)} onChange={() => toggle(s.name)} />
                <span className="skill-name">
                  {s.name}
                  {s.target && s.target !== "both" && (
                    <em className={`skill-for for-${s.target}`} title={s.target === "claude" ? "Written for Claude Code's tools; only Claude gets it" : "Written for Codex's tools; only Codex gets it"}>
                      {s.target === "claude" ? "CLAUDE" : "CODEX"}
                    </em>
                  )}
                </span>
                <span className="skill-desc">{s.description}</span>
                {!s.builtin && s.id && (
                  <button
                    className="link tiny"
                    onClick={(e) => {
                      e.preventDefault();
                      skills.remove(s.id as string).then(reload).catch((err) => setError(errorText(err)));
                    }}
                  >
                    delete
                  </button>
                )}
              </label>
            ))}
        </div>
      ))}
      {draft ? (
        <div className="skill-draft">
          <input placeholder="name, e.g. house-style" value={draft.name} onChange={(e) => setDraft({ ...draft, name: e.target.value })} />
          <input placeholder="When should agents use it?" value={draft.description} onChange={(e) => setDraft({ ...draft, description: e.target.value })} />
          <textarea placeholder="Instructions: steps, rules, checks…" value={draft.body} onChange={(e) => setDraft({ ...draft, body: e.target.value })} />
          <div className="row gap">
            <button
              className="primary"
              onClick={() =>
                skills
                  .save(draft.name, draft.description, draft.body)
                  .then(() => {
                    setDraft(null);
                    reload();
                  })
                  .catch((e) => setError(errorText(e)))
              }
            >
              SAVE SKILL
            </button>
            <button onClick={() => setDraft(null)}>CANCEL</button>
          </div>
        </div>
      ) : (
        <button onClick={() => setDraft({ name: "", description: "", body: "" })}>+ WRITE A SKILL</button>
      )}
    </div>
  );
}

// -------------------------------------------------------------- setup log

export function SetupLog(props: { lines: string[]; running: boolean }) {
  const [open, setOpen] = useState(true);
  if (props.lines.length === 0) return null;
  const last = props.lines[props.lines.length - 1];
  return (
    <div className={`setup-log ${props.running ? "running" : ""}`}>
      <button className="link tiny" onClick={() => setOpen(!open)}>
        {props.running ? "⚙ SETTING UP THE PROJECT…" : "⚙ PROJECT SET UP"} {open ? "▾" : "▸"}
      </button>
      {open ? (
        <pre className="setup-lines">{props.lines.slice(-200).join("\n")}</pre>
      ) : (
        <div className="tiny muted ellipsis">{last}</div>
      )}
    </div>
  );
}

// ------------------------------------------------------ checkpoints (undo)

const when = (ms: number) =>
  new Date(ms).toLocaleString(undefined, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });

/** Restore points after every agent turn: CHANGES and UNDO TO HERE. */
export function Checkpoints(props: {
  projectId: string;
  busy: boolean;
  /** Bumped when the project changes, to reload the list. */
  version: number;
  onReview: (point: RestorePoint) => void;
  onNotice: (text: string) => void;
}) {
  const [list, setList] = useState<RestorePoint[] | null>(null);
  const [off, setOff] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<{ point: RestorePoint; plan: RestorePlan } | null>(null);
  const [all, setAll] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const reload = () => {
    points
      .list(props.projectId)
      .then((r) => {
        setOff(r.unavailable);
        setList(r.points);
      })
      .catch((e) => setError(errorText(e)));
  };
  useEffect(reload, [props.projectId, props.version]);
  if (off) return <div className="checkpoints tiny muted">⟲ Undo is off: {off}</div>;
  if (!list || list.length === 0) return null;
  const shown = all ? list : list.slice(0, 6);
  return (
    <div className="checkpoints">
      <div className="checkpoints-head tiny">⟲ CHECKPOINTS · undo any agent turn</div>
      {error && <div className="banner error">{error}</div>}
      {shown.map((p, i) => (
        <div key={p.id} className="checkpoint">
          <span className="cp-when tiny">{when(p.at_ms)}</span>
          <span className="cp-label">{p.label}</span>
          <span className="cp-files tiny muted">{p.files_changed} file{p.files_changed === 1 ? "" : "s"}</span>
          <button className="link tiny" onClick={() => props.onReview(p)}>
            CHANGES
          </button>
          {i > 0 && (
            <button
              className="link tiny"
              disabled={props.busy}
              title={props.busy ? "Wait until the agent is done" : "Put the project's files back as they were here"}
              onClick={() =>
                points
                  .plan(props.projectId, p.id)
                  .then((plan) => setConfirm({ point: p, plan }))
                  .catch((e) => setError(errorText(e)))
              }
            >
              UNDO TO HERE
            </button>
          )}
        </div>
      ))}
      {list.length > 6 && (
        <button className="link tiny" onClick={() => setAll(!all)}>
          {all ? "SHOW FEWER" : `SHOW ALL ${list.length}`}
        </button>
      )}
      {confirm && (
        <div className="overlay" onClick={() => setConfirm(null)}>
          <div className="modal" onClick={(e) => e.stopPropagation()} role="dialog" aria-label="Undo to here">
            <h3>Undo to “{confirm.point.label}”?</h3>
            {confirm.plan.write.length + confirm.plan.remove.length === 0 ? (
              <p className="small">The project's files already match this checkpoint.</p>
            ) : (
              <>
                <p className="small">
                  {confirm.plan.write.length} file(s) put back, {confirm.plan.remove.length} removed. Continuum saves a
                  checkpoint first, so you can undo this undo.
                </p>
                <ul className="plan-files tiny">
                  {confirm.plan.write.slice(0, 30).map((f) => (
                    <li key={`w${f}`}>↺ {f}</li>
                  ))}
                  {confirm.plan.remove.slice(0, 30).map((f) => (
                    <li key={`r${f}`} className="removed">✕ {f}</li>
                  ))}
                </ul>
              </>
            )}
            <div className="row end gap">
              <button onClick={() => setConfirm(null)}>CANCEL</button>
              <button
                className="primary"
                onClick={() => {
                  const target = confirm.point;
                  setConfirm(null);
                  points
                    .restore(props.projectId, target.id)
                    .then((o) => {
                      props.onNotice(`Undone to “${target.label}”: ${o.written} file(s) put back, ${o.removed} removed.`);
                      reload();
                    })
                    .catch((e) => setError(errorText(e)));
                }}
              >
                UNDO
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

// ------------------------------------------------------------ the review

/** One checkpoint's changes, file by file, with line comments that go back
 *  to the agent as one message. */
export function ChangesReview(props: {
  projectId: string;
  point: RestorePoint;
  targetLabel: string;
  onClose: () => void;
  onSend: (message: string) => Promise<void>;
}) {
  const [files, setFiles] = useState<FileChange[] | null>(null);
  const [file, setFile] = useState<string | null>(null);
  const [patch, setPatch] = useState<string>("");
  const [comments, setComments] = useState<{ path: string; line: string; text: string }[]>([]);
  const [writing, setWriting] = useState<{ line: string; text: string } | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    points
      .changes(props.projectId, props.point.id)
      .then((f) => {
        setFiles(f);
        if (f[0]) setFile(f[0].path);
      })
      .catch((e) => setError(errorText(e)));
  }, [props.projectId, props.point.id]);
  useEffect(() => {
    if (!file) return;
    points.patch(props.projectId, props.point.id, file).then(setPatch).catch((e) => setError(errorText(e)));
  }, [file, props.projectId, props.point.id]);
  const lines = patch.split("\n").filter((l) => !l.startsWith("diff --git") && !l.startsWith("index "));
  const message = reviewMessage(comments);
  return (
    <div className="overlay" onClick={props.onClose}>
      <div className="modal review" onClick={(e) => e.stopPropagation()} role="dialog" aria-label="Changes">
        <div className="row">
          <h3>Changes · {props.point.label}</h3>
          <button className="link" onClick={props.onClose} aria-label="Close">✕</button>
        </div>
        {error && <div className="banner error">{error}</div>}
        <div className="review-body">
          <ul className="review-files">
            {(files ?? []).map((f) => (
              <li key={f.path}>
                <button className={`review-file ${f.kind} ${file === f.path ? "on" : ""}`} onClick={() => setFile(f.path)}>
                  <span className="rf-kind">{f.kind === "added" ? "+" : f.kind === "deleted" ? "−" : "~"}</span>
                  <span className="rf-path">{f.path}</span>
                  <span className="rf-stat tiny">
                    {f.additions === null ? "binary" : `+${f.additions} −${f.deletions}`}
                  </span>
                </button>
              </li>
            ))}
            {files?.length === 0 && <li className="tiny muted">No file changes.</li>}
          </ul>
          <div className="review-patch">
            {lines.map((l, i) => {
              const kind = l.startsWith("+") && !l.startsWith("+++") ? "add" : l.startsWith("-") && !l.startsWith("---") ? "del" : l.startsWith("@@") ? "hunk" : "ctx";
              const commented = comments.filter((c) => c.path === file && c.line === `${i}`);
              return (
                <div key={i}>
                  <button
                    className={`patch-line ${kind}`}
                    title="Comment on this line"
                    onClick={() => kind !== "hunk" && setWriting({ line: `${i}`, text: "" })}
                  >
                    {l || " "}
                  </button>
                  {commented.map((c, j) => (
                    <div key={j} className="patch-comment tiny">💬 {c.text}</div>
                  ))}
                  {writing?.line === `${i}` && file && (
                    <div className="patch-compose">
                      <input
                        autoFocus
                        placeholder="What should change here?"
                        value={writing.text}
                        onChange={(e) => setWriting({ ...writing, text: e.target.value })}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" && writing.text.trim()) {
                            setComments([...comments, { path: file, line: `${i}`, text: `${writing.text.trim()} (at: ${l.slice(0, 80).trim()})` }]);
                            setWriting(null);
                          }
                          if (e.key === "Escape") setWriting(null);
                        }}
                      />
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </div>
        <div className="row end gap">
          <span className="tiny muted">{comments.length} comment(s)</span>
          <button
            className="primary"
            disabled={comments.length === 0}
            onClick={() => void props.onSend(message).then(props.onClose).catch((e) => setError(errorText(e)))}
          >
            SEND COMMENTS TO {props.targetLabel.toUpperCase()}
          </button>
        </div>
      </div>
    </div>
  );
}

/** The follow-up message built from review comments. */
export function reviewMessage(comments: { path: string; text: string }[]): string {
  if (comments.length === 0) return "";
  const lines = comments.map((c) => `- \`${c.path}\`: ${c.text}`);
  return `Please address these review comments on your last change:\n${lines.join("\n")}`;
}

// ---------------------------------------------------------------- preview

/** ▶ PREVIEW in the HUD: runs the project's dev server (or serves its
 *  pages) and opens the Preview window. */
export function PreviewButton(props: { projectId: string; onNotice: (text: string) => void; onError: (text: string) => void }) {
  const [url, setUrl] = useState<string | null>(null);
  const [starting, setStarting] = useState(false);
  useEffect(() => {
    preview.status(props.projectId).then((s) => setUrl(s.url)).catch(() => setUrl(null));
  }, [props.projectId]);
  if (url) {
    return (
      <span className="hud-preview">
        <button onClick={() => void preview.start(props.projectId)} title={url}>
          ▶ PREVIEW
        </button>
        <button className="link" title="Open in your browser" onClick={() => void preview.openInBrowser(props.projectId)}>
          ↗
        </button>
        <button
          className="link"
          title="Stop the preview"
          onClick={() =>
            void preview
              .stop(props.projectId)
              .then(() => setUrl(null))
              .catch((e) => props.onError(errorText(e)))
          }
        >
          ■
        </button>
      </span>
    );
  }
  return (
    <button
      disabled={starting}
      onClick={() => {
        setStarting(true);
        props.onNotice("Starting the preview… (installing packages can take a minute)");
        preview
          .start(props.projectId)
          .then((s) => {
            setUrl(s.url);
            if (s.url) props.onNotice(`Preview running at ${s.url}`);
          })
          .catch((e) => props.onError(errorText(e)))
          .finally(() => setStarting(false));
      }}
    >
      {starting ? "⟳ STARTING…" : "▶ PREVIEW"}
    </button>
  );
}
