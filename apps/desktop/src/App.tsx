import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  api,
  errorText,
  type AgentStatus,
  type Approval,
  type EngineEvent,
  type MemoryItem,
  type OperationInfo,
  type Project,
  type ProjectDetail,
} from "./api";
import { agentLabel, describe, resetsIn, windowLabel, type FeedItem } from "./feed";
import { HandoffModal, ImportModal, NewProjectModal, SyncModal } from "./modals";

type Modal = "new" | "import" | "handoff" | "sync" | null;

export default function App() {
  const [agents, setAgents] = useState<AgentStatus[] | null>(null);
  const [projects, setProjects] = useState<Project[]>([]);
  const [selected, setSelected] = useState<string | null>(null);
  const [detail, setDetail] = useState<ProjectDetail | null>(null);
  const [approvals, setApprovals] = useState<Approval[]>([]);
  const [modal, setModal] = useState<Modal>(null);
  const [error, setError] = useState<string | null>(null);
  const selectedRef = useRef<string | null>(null);
  selectedRef.current = selected;

  const refreshAgents = useCallback(() => {
    api.agentsStatus().then(setAgents).catch((e) => setError(errorText(e)));
  }, []);

  const refreshProjects = useCallback(async () => {
    const list = await api.listProjects();
    setProjects(list);
    return list;
  }, []);

  const refreshDetail = useCallback(async (projectId: string) => {
    const d = await api.projectDetail(projectId);
    if (selectedRef.current === projectId) {
      setDetail(d);
      setApprovals((prev) => [...prev.filter((a) => a.project_id !== projectId), ...d.approvals]);
    }
  }, []);

  useEffect(() => {
    refreshAgents();
    // Every launch starts on the dashboard; projects open from the sidebar.
    refreshProjects().catch((e) => setError(errorText(e)));
  }, [refreshAgents, refreshProjects]);

  useEffect(() => {
    if (!selected) {
      setDetail(null);
      return;
    }
    refreshDetail(selected).catch((e) => setError(errorText(e)));
  }, [selected, refreshDetail]);

  // Live engine events.
  useEffect(() => {
    const stopEvents = listen<EngineEvent>("continuum-event", ({ payload }) => {
      if (payload.project_id !== selectedRef.current) return;
      if (payload.type === "task_finished") {
        void refreshDetail(payload.project_id);
        refreshAgents();
        return;
      }
      setDetail((d) => {
        if (!d) return d;
        const known = d.tasks.some((t) => t.id === payload.task_id);
        if (!known) {
          void refreshDetail(payload.project_id);
          return d;
        }
        const tasks =
          payload.type === "state"
            ? d.tasks.map((t) => (t.id === payload.task_id ? { ...t, state: payload.to } : t))
            : d.tasks;
        return { ...d, tasks, events: [...d.events, payload], running: true };
      });
    });
    const stopApprovals = listen<Approval>("continuum-approval", ({ payload }) => {
      setApprovals((prev) => [...prev.filter((a) => a.request_id !== payload.request_id), payload]);
    });
    return () => {
      void stopEvents.then((f) => f());
      void stopApprovals.then((f) => f());
    };
  }, [refreshDetail, refreshAgents]);

  const openProject = async (project: Project) => {
    setModal(null);
    await refreshProjects();
    setSelected(project.id);
  };

  return (
    <div className="shell">
      <aside className="sidebar">
        <button className="brand" onClick={() => setSelected(null)} title="Back to the dashboard">
          <div className="logo" aria-hidden />
          <div>
            <h1>Continuum</h1>
          </div>
        </button>
        <div className="side-actions">
          <button className="primary" onClick={() => setModal("new")}>+ New project</button>
          <button onClick={() => setModal("import")}>Import a chat</button>
        </div>
        <div className="side-label">Projects</div>
        <nav className="project-list">
          {projects.length === 0 && <p className="muted small pad">No projects yet.</p>}
          {projects.map((p) => (
            <button
              key={p.id}
              className={`project-item ${p.id === selected ? "active" : ""}`}
              onClick={() => setSelected(p.id)}
            >
              <span className="project-name">
                {p.name}
                {approvals.some((a) => a.project_id === p.id) && (
                  <span className="tag attention" title="Waiting for your answer">needs you</span>
                )}
              </span>
              <span className="muted tiny ellipsis">{p.root}</span>
            </button>
          ))}
        </nav>
        <AgentsPanel agents={agents} onRefresh={refreshAgents} />
      </aside>

      <main className="main">
        {error && (
          <div className="banner error" onClick={() => setError(null)}>
            {error} <span className="muted">(click to dismiss)</span>
          </div>
        )}
        {!detail ? (
          <Welcome onNew={() => setModal("new")} onImport={() => setModal("import")} />
        ) : (
          <ProjectScreen
            detail={detail}
            agents={agents ?? []}
            approvals={approvals.filter((a) => a.project_id === detail.project.id)}
            onApprovalAnswered={(id) => setApprovals((prev) => prev.filter((a) => a.request_id !== id))}
            onChanged={() => refreshDetail(detail.project.id)}
            onError={setError}
            onHandoff={() => setModal("handoff")}
            onSync={() => setModal("sync")}
          />
        )}
      </main>

      {modal === "new" && <NewProjectModal onClose={() => setModal(null)} onCreated={openProject} />}
      {modal === "import" && <ImportModal onClose={() => setModal(null)} onCreated={openProject} />}
      {modal === "handoff" && detail && (
        <HandoffModal projectId={detail.project.id} onClose={() => setModal(null)} onSync={() => setModal("sync")} />
      )}
      {modal === "sync" && detail && (
        <SyncModal
          projectId={detail.project.id}
          onClose={() => {
            setModal(null);
            void refreshDetail(detail.project.id);
          }}
        />
      )}
    </div>
  );
}

function AgentsPanel({ agents, onRefresh }: { agents: AgentStatus[] | null; onRefresh: () => void }) {
  return (
    <div className="agents-panel">
      <div className="side-label row">
        <span>Agents</span>
        <button className="link tiny" onClick={onRefresh}>Refresh</button>
      </div>
      {agents === null && <p className="muted small pad">Checking…</p>}
      {agents?.map((a) => (
        <div key={a.id} className={`agent-card ${a.id}`}>
          <div className="row">
            <span className="agent-name">
              {a.name} {a.experimental && <span className="tag">experimental</span>}
            </span>
            <span className={`status-dot ${a.status}`} title={a.detail} />
          </div>
          <div className="muted tiny">
            {a.manual && "Automatic runs: "}
            {a.status === "ready" ? "Ready" : a.status === "blocked" ? "Blocked" : a.detail}
          </div>
          {a.billing && <div className="tiny billing">{a.billing}</div>}
          {a.blockers.map((b) => (
            <div key={b} className="tiny blocker">{b}</div>
          ))}
          {a.warnings.map((w) => (
            <div key={w} className="tiny muted">Note: {w}</div>
          ))}
          {a.usage.map((u) => (
            <div key={u.window} className="usage">
              <div className="bar">
                <div
                  className={`fill ${u.percent >= 85 ? "high" : u.percent >= 60 ? "mid" : "low"}`}
                  style={{ width: `${Math.min(u.percent, 100)}%` }}
                />
                <div className="threshold" title="Continuum hands off at 85%" />
              </div>
              <div className="tiny muted row">
                <span>{windowLabel(u.window)}: {u.percent}%</span>
                <span>{resetsIn(u.resets_at)}</span>
              </div>
            </div>
          ))}
          {a.manual && (
            <div className={`tiny manual ${a.manual.available ? "available" : ""}`}>
              <strong>Continue in Claude Code yourself: </strong>
              {a.manual.detail}
            </div>
          )}
          {a.id === "claude-code" && a.status === "not_installed" && (
            <div className="tiny muted hint">
              Install Claude Code with Anthropic's instructions at <code>code.claude.com/docs/en/setup</code>, then
              refresh. Until then you can still copy the handoff into the Claude or ChatGPT app.
            </div>
          )}
          {a.id === "codex" && a.status === "not_signed_in" && (
            <div className="tiny muted hint">
              Run <code>codex login</code> in Terminal to sign in with ChatGPT, then refresh.
            </div>
          )}
        </div>
      ))}
    </div>
  );
}

function Welcome({ onNew, onImport }: { onNew: () => void; onImport: () => void }) {
  return (
    <div className="welcome">
      <div className="workspace-cover">
        <div className="cover-copy">
          <h2>Your workspace</h2>
          <p>Keep your code, conversations, and agent handoffs together.</p>
        </div>
      </div>
      <div className="welcome-actions">
        <button className="card-button" onClick={onNew}>
          <span className="action-icon" aria-hidden="true">+</span>
          <strong>New project</strong>
          <span className="muted small">Start with an empty folder or an existing codebase.</span>
        </button>
        <button className="card-button" onClick={onImport}>
          <span className="action-icon" aria-hidden="true">↙</span>
          <strong>Import a conversation</strong>
          <span className="muted small">Bring a ChatGPT or Claude conversation into your project.</span>
        </button>
      </div>
    </div>
  );
}

interface ProjectScreenProps {
  detail: ProjectDetail;
  agents: AgentStatus[];
  approvals: Approval[];
  onApprovalAnswered: (requestId: string) => void;
  onChanged: () => Promise<void>;
  onError: (message: string) => void;
  onHandoff: () => void;
  onSync: () => void;
}

function ProjectScreen(props: ProjectScreenProps) {
  const { detail, agents, approvals } = props;
  const { project } = detail;
  const [draft, setDraft] = useState("");
  const [agent, setAgent] = useState(project.agent);
  const [sending, setSending] = useState(false);
  useEffect(() => setAgent(project.agent), [project.id, project.agent]);

  const activeTask = [...detail.tasks].reverse().find((t) =>
    !["completed", "failed", "cancelled", "paused", "interrupted"].includes(t.state),
  );
  const busy = detail.running || !!activeTask || sending;

  const send = async () => {
    if (!draft.trim() || busy) return;
    setSending(true);
    try {
      await api.sendMessage(project.id, draft, agent);
      setDraft("");
      await props.onChanged();
    } catch (e) {
      props.onError(errorText(e));
    } finally {
      setSending(false);
    }
  };

  const chooseAgent = (value: string) => {
    setAgent(value);
    api.setProjectAgent(project.id, value).catch((e) => props.onError(errorText(e)));
  };

  return (
    <div className="project">
      <header className="project-head">
        <div>
          <h2>{project.name}</h2>
          <div className="muted tiny ellipsis">{project.root}</div>
        </div>
        <div className="head-actions">
          <button onClick={props.onHandoff} title="Continue this project yourself in Claude Code, or in the Claude or ChatGPT app">
            Continue elsewhere
          </button>
          <button onClick={props.onSync} title="Tell Continuum about work you did outside it">
            I worked outside Continuum
          </button>
        </div>
      </header>

      <div className="project-body">
        <section className="conversation">
          <Conversation detail={detail} onResume={async (taskId) => {
            try {
              await api.resumeTask(taskId);
              await props.onChanged();
            } catch (e) {
              props.onError(errorText(e));
            }
          }} />

          {approvals.map((a) => (
            <ApprovalCard
              key={a.request_id}
              approval={a}
              operations={props.detail.tasks.flatMap((t) => t.operations)}
              onAnswered={() => props.onApprovalAnswered(a.request_id)}
            />
          ))}

          <div className="composer">
            <textarea
              value={draft}
              placeholder={busy ? "Working… you can type your next request." : "What should be done next? (⌘↵ to send)"}
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) void send();
              }}
            />
            <div className="composer-bar">
              <label className="muted small">
                Agent{" "}
                <select value={agent} onChange={(e) => chooseAgent(e.target.value)}>
                  <option value="auto">Auto (best available)</option>
                  {agents.map((a) => (
                    <option key={a.id} value={a.id}>
                      {a.name}
                      {a.experimental ? " (experimental)" : ""}
                      {a.status === "blocked" ? " · blocked" : a.status !== "ready" ? ` · ${a.detail.toLowerCase()}` : ""}
                    </option>
                  ))}
                </select>
              </label>
              <span className="muted tiny">
                {agent === "auto"
                  ? "Continuum picks the healthiest agent and hands off when one runs low."
                  : `${agentLabel(agent)} goes first; another agent takes over if it can't continue.`}
              </span>
              {activeTask ? (
                <button className="danger" onClick={() => api.cancelTask(activeTask.id).catch((e) => props.onError(errorText(e)))}>
                  Stop
                </button>
              ) : (
                <button className="primary" disabled={!draft.trim() || busy} onClick={() => void send()}>
                  {sending ? "Starting…" : "Send"}
                </button>
              )}
            </div>
          </div>
        </section>

        <MemoryPanel projectId={project.id} memory={detail.memory} onChanged={props.onChanged} onError={props.onError} />
      </div>
    </div>
  );
}

function Conversation({ detail, onResume }: { detail: ProjectDetail; onResume: (taskId: string) => void }) {
  const end = useRef<HTMLDivElement>(null);
  const byTask = useMemo(() => {
    const map = new Map<string, FeedItem[]>();
    for (const ev of detail.events) {
      const item = describe(ev);
      if (!item) continue;
      const list = map.get(ev.task_id) ?? [];
      list.push(item);
      map.set(ev.task_id, list);
    }
    return map;
  }, [detail.events]);

  useEffect(() => {
    end.current?.scrollIntoView({ behavior: "smooth", block: "end" });
  }, [detail.events.length, detail.tasks.length]);

  if (detail.tasks.length === 0) {
    return (
      <div className="conversation-empty">
        <div className="conversation-art" aria-hidden="true" />
        <h3>What are we working on?</h3>
        <p className="muted small">
          Describe a change, ask a question, or pick up an earlier conversation.
          {detail.memory.some((m) => m.kind === "imported_chat") &&
            " Your imported chat is in the project memory, so you can say “continue where we left off”."}
        </p>
      </div>
    );
  }

  return (
    <div className="messages">
      {detail.tasks.map((task) => {
        const items = byTask.get(task.id) ?? [];
        const working = !["completed", "failed", "cancelled", "paused", "interrupted"].includes(task.state);
        return (
          <div key={task.id} className="turn">
            <div className="bubble user">{task.request}</div>
            {items.map((item, i) => (
              <div key={i} className={`line ${item.kind} ${item.agent ?? "system"}`}>
                {item.kind === "agent" || item.kind === "activity" ? (
                  <span className="who">{agentLabel(item.agent)}</span>
                ) : null}
                <span className="text">{item.text}</span>
                {item.detail && <div className="detail">{item.detail}</div>}
              </div>
            ))}
            <Operations operations={task.operations} />
            {task.state === "completed" && <div className="line success">Done.</div>}
            {task.state === "failed" && <div className="line error">This didn't finish. Progress is saved.</div>}
            {task.state === "cancelled" && <div className="line info">Stopped by you. Progress is saved.</div>}
            {working && (
              <div className="line info">
                <span className="spinner" /> Working ({task.state.replace(/_/g, " ")})
              </div>
            )}
            {(task.state === "interrupted" || task.state === "paused") && (
              <div className="line warning">
                This task is {task.state}. Its progress is saved.{" "}
                <button className="link" onClick={() => onResume(task.id)}>Resume</button>
              </div>
            )}
          </div>
        );
      })}
      <div ref={end} />
    </div>
  );
}

const SCOPE_LABEL: Record<OperationInfo["scope"], string> = {
  none: "read-only",
  workspace: "project folder only",
  local_system: "this computer",
  external: "outside this computer",
  unknown: "unknown reach",
};

const CERTAINTY_LABEL: Record<OperationInfo["certainty"], string> = {
  confirmed: "finished",
  partial: "failed or stopped part-way",
  unknown: "outcome unknown",
};

/** The operation ledger for one task: anything not plainly finished is listed with its evidence. */
function Operations({ operations }: { operations: OperationInfo[] }) {
  const notable = operations.filter((o) => o.certainty !== "confirmed" || o.scope === "external");
  if (notable.length === 0) return null;
  return (
    <div className="operations">
      <div className="small"><strong>Operations to be aware of</strong></div>
      {notable.map((o) => (
        <details key={o.id} className={o.needs_decision ? "operation needs" : "operation"}>
          <summary>
            <code>{o.subject}</code> · {CERTAINTY_LABEL[o.certainty]} · {SCOPE_LABEL[o.scope]}
            {o.needs_decision && " · needs your check"}
            {o.redo_pending && o.certainty !== "confirmed" && " · its step will be redone"}
          </summary>
          <ul className="small muted">
            {[...o.evidence, ...o.notes].map((line, i) => <li key={i}>{line}</li>)}
            <li>By {o.agent}; lifecycle {o.lifecycle.replace(/_/g, " ")}; authorization {o.authorization.replace(/_/g, " ")}.</li>
          </ul>
        </details>
      ))}
    </div>
  );
}

/**
 * Asks the user to check an operation whose outcome Continuum can't establish.
 * States exactly what "Continue" authorizes, and what it does not prove.
 */
function OperationReviewCard({
  approval,
  operations,
  onAnswered,
}: {
  approval: Approval;
  operations: OperationInfo[];
  onAnswered: () => void;
}) {
  const op = operations.find((o) => o.id === approval.operation_id);
  const answer = (approve: boolean) => void api.answerApproval(approval.request_id, approve, false).then(onAnswered);
  const fallback = approval.rationale.split("\n");
  return (
    <div className="approval review">
      <div>
        <strong>Check this before Continuum goes on</strong>
        {op ? (
          <>
            <div className="review-subject">
              <code>{op.subject}</code>
            </div>
            <div className="small">
              Outcome: <strong>{CERTAINTY_LABEL[op.certainty]}</strong> · Could reach: <strong>{SCOPE_LABEL[op.scope]}</strong> · Run
              by {op.agent}
            </div>
            <div className="small muted">What Continuum knows:</div>
            <ul className="muted small">
              {[...op.evidence, ...op.notes].map((line, i) => <li key={i}>{line}</li>)}
            </ul>
          </>
        ) : (
          <ul className="muted small">
            {fallback.map((line, i) => <li key={i}>{line.replace(/^- /, "")}</li>)}
          </ul>
        )}
        <div className="small">
          <strong>If you continue:</strong>{" "}
          {op?.redo_pending && op.subtask
            ? `the next agent will redo the step "${op.subtask}", which may run this again and repeat whatever it already did.`
            : op?.redo_pending
              ? "the next agent carries on and may run this again."
              : "work carries on. Continuum won't re-run this itself, but an agent may still run something similar."}
        </div>
        <div className="small muted">
          Continuing only records that you checked. It doesn't confirm what actually happened (outside this computer included),
          and it doesn't prevent duplicates. If anything about this operation changes later, you'll be asked again.
        </div>
      </div>
      <div className="row gap">
        <button className="primary" onClick={() => answer(true)}>
          Continue: I've checked the outcome
        </button>
        <button onClick={() => answer(false)}>Keep paused</button>
      </div>
    </div>
  );
}

function ApprovalCard({
  approval,
  operations,
  onAnswered,
}: {
  approval: Approval;
  operations: OperationInfo[];
  onAnswered: () => void;
}) {
  const [remember, setRemember] = useState(approval.reusable);
  if (approval.kind === "operation_review") {
    return <OperationReviewCard approval={approval} operations={operations} onAnswered={onAnswered} />;
  }
  const answer = async (approve: boolean) => {
    await api.answerApproval(approval.request_id, approve, approval.reusable && remember);
    onAnswered();
  };
  return (
    <div className="approval">
      <div>
        <strong>Permission needed:</strong> {approval.action}
        {approval.working_directory && <div className="muted small">in {approval.working_directory}</div>}
        {approval.rationale && <div className="muted small">{approval.rationale}</div>}
      </div>
      {approval.reusable ? (
        <label className="small">
          <input type="checkbox" checked={remember} onChange={(e) => setRemember(e.target.checked)} /> Remember for this
          task, for this exact action by the same agent in the same folder and settings
        </label>
      ) : approval.kind === "retry" ? (
        <div className="muted small">
          This applies only to this interruption. Allowing it lets the next agent redo the step from the start, so anything
          it already did may happen again.
        </div>
      ) : (
        <div className="muted small">
          This decision applies only to this request: Continuum couldn't establish where it would run, so it won't be
          reused.
        </div>
      )}
      <div className="row gap">
        <button className="primary" onClick={() => void answer(true)}>Allow</button>
        <button onClick={() => void answer(false)}>Deny</button>
      </div>
    </div>
  );
}

const KIND_LABEL: Record<string, string> = {
  imported_chat: "Imported chat",
  task_summary: "Finished task",
  external_changes: "Outside work",
  note: "Note",
};

function MemoryPanel(props: {
  projectId: string;
  memory: MemoryItem[];
  onChanged: () => Promise<void>;
  onError: (m: string) => void;
}) {
  const [note, setNote] = useState("");
  const add = async () => {
    try {
      await api.addNote(props.projectId, note);
      setNote("");
      await props.onChanged();
    } catch (e) {
      props.onError(errorText(e));
    }
  };
  return (
    <aside className="memory">
      <h3>Project memory</h3>
      <p className="muted tiny">
        Stored on this Mac. The most relevant entries are given to whichever agent works next.
      </p>
      <div className="note-input">
        <textarea
          value={note}
          placeholder="Add a note: decisions, preferences, rules…"
          onChange={(e) => setNote(e.target.value)}
        />
        <button disabled={!note.trim()} onClick={() => void add()}>Add note</button>
      </div>
      <ul className="memory-list">
        {props.memory.length === 0 && <li className="muted small">Nothing yet.</li>}
        {props.memory.map((m) => (
          <li key={m.id}>
            <div className="row">
              <span className={`kind ${m.kind}`}>
                {KIND_LABEL[m.kind] ?? m.kind}
                {!m.shared && <span className="private"> · private</span>}
              </span>
              <button
                className="link tiny"
                title={m.shared ? "Stop sending this to agents" : "Allow agents to read this"}
                onClick={() =>
                  api
                    .setMemoryShared(props.projectId, m.id, !m.shared)
                    .then(() => props.onChanged())
                    .catch((e) => props.onError(errorText(e)))
                }
              >
                {m.shared ? "Make private" : "Share with agents"}
              </button>
              <button
                className="link tiny"
                title="Forget this"
                onClick={() =>
                  api
                    .deleteMemory(props.projectId, m.id)
                    .then(() => props.onChanged())
                    .catch((e) => props.onError(errorText(e)))
                }
              >
                Forget
              </button>
            </div>
            <div className="memory-title">{m.title}</div>
            <div className="muted tiny preview">{m.preview}</div>
          </li>
        ))}
      </ul>
    </aside>
  );
}
