import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  api,
  chat,
  errorText,
  type AgentStatus,
  type ChatStart,
  type RestorePoint,
  type Approval,
  type EngineEvent,
  type MemoryItem,
  type OperationInfo,
  type Project,
  type ProjectDetail,
} from "./api";
import { agentLabel, describe, type FeedItem } from "./feed";
import { stillOpen } from "./archive";
import { DeskScreen } from "./desk";
import { AgentsModal, HandoffModal, ImportModal, NewProjectModal, SyncModal } from "./modals";
import { ChangesReview, Checkpoints, SetupLog } from "./workbench";

const LAST_PROJECT = "continuum.project";

type Modal = "agents" | "new" | "import" | "handoff" | "sync" | null;

export default function App() {
  const [agents, setAgents] = useState<AgentStatus[] | null>(null);
  const [projects, setProjects] = useState<Project[]>([]);
  // The open project is remembered: Continuum reopens it at launch, and you
  // stay in it until NEW PROJECT.
  const [selected, setSelectedState] = useState<string | null>(null);
  const setSelected = useCallback((id: string | null) => {
    setSelectedState(id);
    if (id) localStorage.setItem(LAST_PROJECT, id);
    else localStorage.removeItem(LAST_PROJECT);
  }, []);
  // Setup output of projects Continuum is creating, by project.
  const [setup, setSetup] = useState<Record<string, { lines: string[]; running: boolean }>>({});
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
    refreshProjects()
      .then((list) => {
        const last = localStorage.getItem(LAST_PROJECT);
        if (last && list.some((p) => p.id === last)) setSelectedState(last);
        else localStorage.removeItem(LAST_PROJECT);
      })
      .catch((e) => setError(errorText(e)));
  }, [refreshAgents, refreshProjects]);

  useEffect(() => {
    const stop = listen<{ project_id: string; kind: string; text: string }>("continuum-setup", ({ payload }) => {
      setSetup((prev) => {
        const cur = prev[payload.project_id] ?? { lines: [], running: true };
        const lines = payload.text ? [...cur.lines, payload.text].slice(-400) : cur.lines;
        return { ...prev, [payload.project_id]: { lines, running: payload.kind === "line" ? cur.running : false } };
      });
      if (payload.kind === "done") {
        void refreshProjects();
        if (payload.project_id === selectedRef.current) void refreshDetail(payload.project_id);
      }
      if (payload.kind === "failed") setError(payload.text);
    });
    return () => void stop.then((f) => f());
  }, [refreshProjects, refreshDetail]);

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

  const modals = (
    <>
      {modal === "agents" && <AgentsModal onClose={() => setModal(null)} />}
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
    </>
  );

  // The command center fills the whole window, with or without a project.
  const deskProps = {
    agents,
    onRefreshAgents: refreshAgents,
    onNewProject: () => setModal("new" as const),
    onImport: () => setModal("import" as const),
    projects,
    needsYou: projects.filter((p) => approvals.some((a) => a.project_id === p.id)).map((p) => p.id),
    onOpenProject: (id: string) => setSelected(id),
    onStartChat: async (start: ChatStart) => {
      const project = await chat.start(start);
      setSetup((prev) => ({ ...prev, [project.id]: { lines: [], running: true } }));
      await refreshProjects();
      setSelected(project.id);
    },
    onNewChat: () => setSelected(null),
    // A project that was archived (or is gone) is closed.
    onProjectsChanged: () =>
      void refreshProjects()
        .then((list) => {
          if (stillOpen(selectedRef.current, list) !== selectedRef.current) setSelected(null);
        })
        .catch((e) => setError(errorText(e))),
    onConnectedAgents: () => setModal("agents" as const),
    appError: error,
    onDismissAppError: () => setError(null),
  };
  return (
    <>
      {detail ? (
        <ProjectStage
          deskProps={deskProps}
          detail={detail}
          approvals={approvals.filter((a) => a.project_id === detail.project.id)}
          onApprovalAnswered={(id) => setApprovals((prev) => prev.filter((a) => a.request_id !== id))}
          onChanged={() => refreshDetail(detail.project.id)}
          onError={setError}
          onHandoff={() => setModal("handoff")}
          onSync={() => setModal("sync")}
          onClose={() => setSelected(null)}
          setupLog={setup[detail.project.id]}
        />
      ) : (
        <DeskScreen {...deskProps} />
      )}
      {modals}
    </>
  );
}

/** A code project worked on inside the command center. */
function ProjectStage(props: {
  deskProps: Omit<React.ComponentProps<typeof DeskScreen>, "project">;
  detail: ProjectDetail;
  approvals: Approval[];
  onApprovalAnswered: (requestId: string) => void;
  onChanged: () => Promise<void>;
  onError: (message: string) => void;
  onHandoff: () => void;
  onSync: () => void;
  onClose: () => void;
  setupLog?: { lines: string[]; running: boolean };
}) {
  const { detail, approvals } = props;
  const [reviewing, setReviewing] = useState<RestorePoint | null>(null);
  const [cpNotice, setCpNotice] = useState<string | null>(null);
  const { project } = detail;
  const activeTask = [...detail.tasks].reverse().find(
    (t) => !["completed", "failed", "cancelled", "paused", "interrupted"].includes(t.state),
  );
  const busy = detail.running || !!activeTask || !!props.setupLog?.running;
  // Checkpoints reload whenever a turn finishes.
  const finishedTurns = detail.tasks.filter((t) => ["completed", "failed", "cancelled", "paused", "interrupted"].includes(t.state)).length;
  const lastAgent = [...detail.tasks].reverse().find((t) => t.agent)?.agent ?? "auto";
  const main = (
    <>
      {props.setupLog && <SetupLog lines={props.setupLog.lines} running={props.setupLog.running} />}
      <Conversation
        detail={detail}
        onResume={async (taskId) => {
          try {
            await api.resumeTask(taskId);
            await props.onChanged();
          } catch (e) {
            props.onError(errorText(e));
          }
        }}
      />
      {approvals.map((a) => (
        <ApprovalCard
          key={a.request_id}
          approval={a}
          operations={detail.tasks.flatMap((t) => t.operations)}
          onAnswered={() => props.onApprovalAnswered(a.request_id)}
        />
      ))}
      {cpNotice && (
        <div className="md-line info" onClick={() => setCpNotice(null)}>
          ▸ {cpNotice}
        </div>
      )}
      <Checkpoints
        projectId={project.id}
        busy={busy}
        version={finishedTurns + (props.setupLog?.running ? 0 : 1)}
        onReview={setReviewing}
        onNotice={(text) => {
          setCpNotice(text);
          void props.onChanged();
        }}
      />
      {reviewing && (
        <ChangesReview
          projectId={project.id}
          point={reviewing}
          targetLabel={lastAgent === "claude-code" ? "Claude" : lastAgent === "codex" ? "Codex" : "the agent"}
          onClose={() => setReviewing(null)}
          onSend={async (message) => {
            await api.sendMessage(project.id, message, lastAgent, null);
            await props.onChanged();
          }}
        />
      )}
    </>
  );
  const tools = (
    <div className="project-tools">
      <div className="drawer-item static">
        <span className="project-name">{project.name}</span>
        <span className="tiny muted ellipsis" title={project.root}>{project.root}</span>
      </div>
      <div className="drawer-actions">
        <button onClick={props.onHandoff} title="Continue this project yourself in Claude Code, or in the Claude or ChatGPT app">
          CONTINUE ELSEWHERE
        </button>
        <button onClick={props.onSync} title="Tell Continuum about work you did outside it">
          I WORKED OUTSIDE CONTINUUM
        </button>
      </div>
      <label className="check tiny" title="Codex has an OS write sandbox; Claude uses its own permission system. Allowing this lets a task move between them automatically; subscription checks and approvals still apply.">
        <input
          type="checkbox"
          checked={project.allow_mixed_handoffs}
          disabled={busy}
          onChange={(e) =>
            void api
              .setProjectHandoffs(project.id, e.target.checked)
              .then(() => props.onChanged())
              .catch((err) => props.onError(errorText(err)))
          }
        />
        <span>Allow automatic handoffs between Codex and Claude</span>
      </label>
      <MemoryPanel projectId={project.id} memory={detail.memory} onChanged={props.onChanged} onError={props.onError} />
    </div>
  );
  return (
    <DeskScreen
      {...props.deskProps}
      project={{
        id: project.id,
        name: project.name,
        root: project.root,
        main,
        tools,
        busy,
        canStop: !!activeTask,
        // The agents' messages, for READ ALOUD (ids stay stable as events append).
        replies: props.detail.events.flatMap((ev, i) =>
          ev.type === "agent" && ev.event.type === "message"
            ? [{ id: `${ev.task_id}:${i}`, text: String(ev.event.text ?? "") }]
            : [],
        ),
        onSend: async (text, agent, roleId, seatId) => {
          await api.sendMessage(project.id, text, agent, roleId, seatId);
          await props.onChanged();
        },
        onStop: () => {
          if (activeTask) api.cancelTask(activeTask.id).catch((e) => props.onError(errorText(e)));
        },
        onClose: props.onClose,
      }}
    />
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
