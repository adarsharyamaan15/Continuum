//! SQLite persistence.
//!
//! Design notes:
//! - One `Store` per application instance, wrapping a single connection in a
//!   mutex. Calls are short; the orchestrator never holds the lock across an
//!   `.await`.
//! - `events`, `task_transitions` and `checkpoints` are append-only. SQLite
//!   triggers reject UPDATE and DELETE so history cannot be rewritten by a bug.
//! - State transitions are compare-and-set (`WHERE state = ?from`) and are
//!   validated against the state machine before they are written.

mod desk;
mod memories;
mod operations;
mod projects;
mod roles;
mod schema;
mod settings;
mod team;

pub use desk::{DeskAction, DeskEvent, DeskTask, TERMINAL_DESK_STATES};
pub use memories::{MemoryContext, MemoryEntry, MemoryQuery, Remembered, MAX_MEMORIES};
pub use operations::{OperationRecord, OperationReport};
pub use projects::{ImportFailure, MemoryRecord, NewMemory, ProjectRecord};
pub use roles::{RoleDraft, Seat, MAX_SEATS};
pub use settings::CustomSkill;
pub use team::{NewStep, TeamRun, TERMINAL_TEAM_STATES};

use continuum_core::{
    generate_id, AgentId, ApprovalId, CheckpointId, Clock, Decision, GrantScope, Millis, ProjectId,
    SubtaskId, TaskId, TaskSpec, TaskState,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("task {0} not found")]
    TaskNotFound(TaskId),
    #[error("project {0} not found")]
    ProjectNotFound(ProjectId),
    /// A project can't be archived while work in it is unfinished.
    #[error("{0}")]
    ProjectBusy(String),
    #[error("illegal state transition {from} -> {to}")]
    InvalidTransition { from: TaskState, to: TaskState },
    #[error("state conflict on task {task}: expected {expected}, found {found}")]
    StateConflict {
        task: TaskId,
        expected: TaskState,
        found: TaskState,
    },
    #[error("corrupt record: {0}")]
    Corrupt(String),
    #[error("store lock poisoned")]
    Poisoned,
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// Where an event came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventSource {
    /// Emitted by an agent adapter.
    Agent,
    /// Emitted by Continuum itself (selection, handoff, verification, …).
    System,
}

impl EventSource {
    fn as_str(self) -> &'static str {
        match self {
            EventSource::Agent => "agent",
            EventSource::System => "system",
        }
    }
}

#[derive(Clone, Debug)]
pub struct TaskRecord {
    pub id: TaskId,
    pub project_id: ProjectId,
    pub project_root: PathBuf,
    pub spec: TaskSpec,
    pub state: TaskState,
    pub current_agent: Option<AgentId>,
    pub handoff_count: u32,
    pub runner: Option<String>,
    pub created_at: Millis,
    pub updated_at: Millis,
}

#[derive(Clone, Debug)]
pub struct TransitionRecord {
    pub from: Option<TaskState>,
    pub to: TaskState,
    pub reason: String,
    pub at: Millis,
}

#[derive(Clone, Debug)]
pub struct StoredEvent {
    pub seq: i64,
    pub task_id: TaskId,
    pub source: EventSource,
    pub agent: Option<AgentId>,
    pub kind: String,
    pub payload: Value,
    pub simulated: bool,
    pub at: Millis,
}

#[derive(Clone, Debug)]
pub struct StoredCheckpoint {
    pub id: CheckpointId,
    pub task_id: TaskId,
    pub reason: String,
    pub payload: Value,
    pub digest: String,
    pub valid: bool,
    pub issues: Value,
    pub at: Millis,
}

#[derive(Clone, Debug)]
pub struct ApprovalRecord {
    pub request_id: ApprovalId,
    pub action: Value,
    pub action_key: String,
    pub decision: Decision,
    pub scope: GrantScope,
    /// `user` when the user decided; `grant` when an earlier task-scoped
    /// decision was applied automatically.
    pub origin: String,
    pub agent: Option<AgentId>,
    pub at: Millis,
    /// Canonical execution context (see `ApprovalContext::key`), if known.
    pub context_key: Option<String>,
}

#[derive(Clone, Debug)]
pub struct QuotaRecord {
    pub agent: AgentId,
    pub signal: Value,
    pub simulated: bool,
    pub at: Millis,
}

pub struct Store {
    conn: Mutex<Connection>,
    clock: Arc<dyn Clock>,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store").finish_non_exhaustive()
    }
}

impl Store {
    pub fn open(path: &Path, clock: Arc<dyn Clock>) -> Result<Self> {
        let conn = Connection::open(path)?;
        Self::init(conn, clock)
    }

    pub fn open_in_memory(clock: Arc<dyn Clock>) -> Result<Self> {
        Self::init(Connection::open_in_memory()?, clock)
    }

    fn init(conn: Connection, clock: Arc<dyn Clock>) -> Result<Self> {
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        // WAL is unavailable for in-memory databases; ignore the result there.
        let _ = conn.pragma_update(None, "journal_mode", "WAL");
        schema::migrate(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            clock,
        })
    }

    pub(crate) fn conn(&self) -> Result<MutexGuard<'_, Connection>> {
        self.conn.lock().map_err(|_| StoreError::Poisoned)
    }

    pub(crate) fn now(&self) -> Millis {
        self.clock.now_ms()
    }

    // ---------------------------------------------------------------- projects

    pub fn create_project(&self, root: &Path) -> Result<ProjectId> {
        let id = ProjectId::new(generate_id("proj"));
        let root = root.to_string_lossy().into_owned();
        self.conn()?.execute(
            "INSERT INTO projects (id, root, created_at) VALUES (?1, ?2, ?3)",
            params![id.as_str(), root, self.now()],
        )?;
        Ok(id)
    }

    pub fn project_root(&self, id: &ProjectId) -> Result<PathBuf> {
        self.conn()?
            .query_row(
                "SELECT root FROM projects WHERE id = ?1",
                params![id.as_str()],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .map(PathBuf::from)
            .ok_or_else(|| StoreError::ProjectNotFound(id.clone()))
    }

    // ------------------------------------------------------------------- tasks

    pub fn create_task(&self, project: &ProjectId, spec: &TaskSpec) -> Result<TaskId> {
        let id = TaskId::new(generate_id("task"));
        let now = self.now();
        let spec_json = serde_json::to_string(spec)?;
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO tasks (id, project_id, objective, spec_json, state, handoff_count, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?6)",
            params![
                id.as_str(),
                project.as_str(),
                spec.objective,
                spec_json,
                TaskState::Queued.as_str(),
                now
            ],
        )?;
        tx.execute(
            "INSERT INTO task_transitions (task_id, from_state, to_state, reason, at)
             VALUES (?1, NULL, ?2, 'task submitted', ?3)",
            params![id.as_str(), TaskState::Queued.as_str(), now],
        )?;
        tx.commit()?;
        Ok(id)
    }

    pub fn task(&self, id: &TaskId) -> Result<TaskRecord> {
        let conn = self.conn()?;
        let row = conn
            .query_row(
                "SELECT t.id, t.project_id, p.root, t.spec_json, t.state, t.current_agent,
                        t.handoff_count, t.runner, t.created_at, t.updated_at
                 FROM tasks t JOIN projects p ON p.id = t.project_id
                 WHERE t.id = ?1",
                params![id.as_str()],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, Option<String>>(5)?,
                        r.get::<_, i64>(6)?,
                        r.get::<_, Option<String>>(7)?,
                        r.get::<_, i64>(8)?,
                        r.get::<_, i64>(9)?,
                    ))
                },
            )
            .optional()?
            .ok_or_else(|| StoreError::TaskNotFound(id.clone()))?;
        let state = parse_state(&row.4)?;
        Ok(TaskRecord {
            id: TaskId::new(row.0),
            project_id: ProjectId::new(row.1),
            project_root: PathBuf::from(row.2),
            spec: serde_json::from_str(&row.3)?,
            state,
            current_agent: row.5.map(AgentId::new),
            handoff_count: u32::try_from(row.6).unwrap_or(u32::MAX),
            runner: row.7,
            created_at: row.8,
            updated_at: row.9,
        })
    }

    /// Validated, compare-and-set state transition, recorded in the same
    /// SQLite transaction as the state change.
    pub fn transition(
        &self,
        id: &TaskId,
        from: TaskState,
        to: TaskState,
        reason: &str,
    ) -> Result<()> {
        if !from.can_transition_to(to) {
            return Err(StoreError::InvalidTransition { from, to });
        }
        let now = self.now();
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let changed = tx.execute(
            "UPDATE tasks SET state = ?1, updated_at = ?2 WHERE id = ?3 AND state = ?4",
            params![to.as_str(), now, id.as_str(), from.as_str()],
        )?;
        if changed != 1 {
            let found: Option<String> = tx
                .query_row(
                    "SELECT state FROM tasks WHERE id = ?1",
                    params![id.as_str()],
                    |r| r.get(0),
                )
                .optional()?;
            return match found {
                None => Err(StoreError::TaskNotFound(id.clone())),
                Some(s) => Err(StoreError::StateConflict {
                    task: id.clone(),
                    expected: from,
                    found: parse_state(&s)?,
                }),
            };
        }
        tx.execute(
            "INSERT INTO task_transitions (task_id, from_state, to_state, reason, at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id.as_str(), from.as_str(), to.as_str(), reason, now],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn transitions(&self, id: &TaskId) -> Result<Vec<TransitionRecord>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT from_state, to_state, reason, at FROM task_transitions
             WHERE task_id = ?1 ORDER BY id",
        )?;
        let rows = stmt.query_map(params![id.as_str()], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (from, to, reason, at) = row?;
            out.push(TransitionRecord {
                from: from.as_deref().map(parse_state).transpose()?,
                to: parse_state(&to)?,
                reason,
                at,
            });
        }
        Ok(out)
    }

    /// Claims exclusive execution of a task for one runner. Returns `false`
    /// when another runner already holds it: this is what prevents the same
    /// task from being executed twice concurrently.
    pub fn claim_runner(&self, id: &TaskId, runner: &str) -> Result<bool> {
        let changed = self.conn()?.execute(
            "UPDATE tasks SET runner = ?1 WHERE id = ?2 AND runner IS NULL",
            params![runner, id.as_str()],
        )?;
        Ok(changed == 1)
    }

    pub fn release_runner(&self, id: &TaskId, runner: &str) -> Result<()> {
        self.conn()?.execute(
            "UPDATE tasks SET runner = NULL WHERE id = ?1 AND runner = ?2",
            params![id.as_str(), runner],
        )?;
        Ok(())
    }

    /// After a restart, claims held by previous application instances are
    /// stale: those processes no longer exist.
    pub fn clear_foreign_runner_claims(&self, current_runner: &str) -> Result<usize> {
        Ok(self.conn()?.execute(
            "UPDATE tasks SET runner = NULL WHERE runner IS NOT NULL AND runner != ?1",
            params![current_runner],
        )?)
    }

    pub fn set_current_agent(&self, id: &TaskId, agent: Option<&AgentId>) -> Result<()> {
        self.conn()?.execute(
            "UPDATE tasks SET current_agent = ?1, updated_at = ?2 WHERE id = ?3",
            params![agent.map(AgentId::as_str), self.now(), id.as_str()],
        )?;
        Ok(())
    }

    pub fn increment_handoff_count(&self, id: &TaskId) -> Result<u32> {
        let conn = self.conn()?;
        conn.execute(
            "UPDATE tasks SET handoff_count = handoff_count + 1 WHERE id = ?1",
            params![id.as_str()],
        )?;
        let n: i64 = conn.query_row(
            "SELECT handoff_count FROM tasks WHERE id = ?1",
            params![id.as_str()],
            |r| r.get(0),
        )?;
        Ok(u32::try_from(n).unwrap_or(u32::MAX))
    }

    pub fn tasks_in_states(&self, states: &[TaskState]) -> Result<Vec<TaskId>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare("SELECT id, state FROM tasks ORDER BY created_at")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = Vec::new();
        for row in rows {
            let (id, state) = row?;
            if states.contains(&parse_state(&state)?) {
                out.push(TaskId::new(id));
            }
        }
        Ok(out)
    }

    // ------------------------------------------------------------------ events

    pub fn append_event(
        &self,
        task: &TaskId,
        source: EventSource,
        agent: Option<&AgentId>,
        kind: &str,
        payload: &Value,
        simulated: bool,
    ) -> Result<i64> {
        // Redact before writing: the event log is append-only.
        let mut payload = payload.clone();
        continuum_core::redact::redact_json(&mut payload);
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO events (task_id, source, agent_id, kind, payload_json, simulated, at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                task.as_str(),
                source.as_str(),
                agent.map(AgentId::as_str),
                kind,
                serde_json::to_string(&payload)?,
                simulated,
                self.now()
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn events(&self, task: &TaskId) -> Result<Vec<StoredEvent>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT seq, task_id, source, agent_id, kind, payload_json, simulated, at
             FROM events WHERE task_id = ?1 ORDER BY seq",
        )?;
        let rows = stmt.query_map(params![task.as_str()], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, bool>(6)?,
                r.get::<_, i64>(7)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (seq, task_id, source, agent, kind, payload, simulated, at) = row?;
            let source = match source.as_str() {
                "agent" => EventSource::Agent,
                "system" => EventSource::System,
                other => return Err(StoreError::Corrupt(format!("unknown event source {other}"))),
            };
            out.push(StoredEvent {
                seq,
                task_id: TaskId::new(task_id),
                source,
                agent: agent.map(AgentId::new),
                kind,
                payload: serde_json::from_str(&payload)?,
                simulated,
                at,
            });
        }
        Ok(out)
    }

    // -------------------------------------------------------------- subtasks

    /// Records that a subtask finished. Returns `false` if it was already
    /// recorded, which the orchestrator treats as a duplicate execution.
    pub fn record_subtask_completion(
        &self,
        task: &TaskId,
        subtask: &SubtaskId,
        agent: &AgentId,
    ) -> Result<bool> {
        let changed = self.conn()?.execute(
            "INSERT OR IGNORE INTO subtask_completions (task_id, subtask_id, agent_id, at)
             VALUES (?1, ?2, ?3, ?4)",
            params![task.as_str(), subtask.as_str(), agent.as_str(), self.now()],
        )?;
        Ok(changed == 1)
    }

    pub fn completed_subtasks(&self, task: &TaskId) -> Result<Vec<(SubtaskId, AgentId)>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT subtask_id, agent_id FROM subtask_completions WHERE task_id = ?1 ORDER BY rowid",
        )?;
        let rows = stmt.query_map(params![task.as_str()], |r| {
            Ok((
                SubtaskId::new(r.get::<_, String>(0)?),
                AgentId::new(r.get::<_, String>(1)?),
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    // ------------------------------------------------------------ checkpoints

    #[allow(clippy::too_many_arguments)]
    pub fn save_checkpoint(
        &self,
        task: &TaskId,
        id: &CheckpointId,
        reason: &str,
        payload: &Value,
        digest: &str,
        valid: bool,
        issues: &Value,
    ) -> Result<()> {
        let mut payload = payload.clone();
        continuum_core::redact::redact_json(&mut payload);
        let payload = &payload;
        self.conn()?.execute(
            "INSERT INTO checkpoints (id, task_id, reason, payload_json, digest, valid, issues_json, at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id.as_str(),
                task.as_str(),
                reason,
                serde_json::to_string(payload)?,
                digest,
                valid,
                serde_json::to_string(issues)?,
                self.now()
            ],
        )?;
        Ok(())
    }

    pub fn checkpoints(&self, task: &TaskId) -> Result<Vec<StoredCheckpoint>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, task_id, reason, payload_json, digest, valid, issues_json, at
             FROM checkpoints WHERE task_id = ?1 ORDER BY rowid",
        )?;
        let rows = stmt.query_map(params![task.as_str()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, bool>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, i64>(7)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, task_id, reason, payload, digest, valid, issues, at) = row?;
            out.push(StoredCheckpoint {
                id: CheckpointId::new(id),
                task_id: TaskId::new(task_id),
                reason,
                payload: serde_json::from_str(&payload)?,
                digest,
                valid,
                issues: serde_json::from_str(&issues)?,
                at,
            });
        }
        Ok(out)
    }

    pub fn latest_checkpoint(
        &self,
        task: &TaskId,
        valid_only: bool,
    ) -> Result<Option<StoredCheckpoint>> {
        Ok(self
            .checkpoints(task)?
            .into_iter()
            .rev()
            .find(|c| !valid_only || c.valid))
    }

    // ------------------------------------------------------------------ quota

    pub fn record_quota_signal(
        &self,
        agent: &AgentId,
        signal: &Value,
        simulated: bool,
    ) -> Result<()> {
        self.conn()?.execute(
            "INSERT INTO quota_signals (agent_id, signal_json, simulated, at) VALUES (?1, ?2, ?3, ?4)",
            params![agent.as_str(), serde_json::to_string(signal)?, simulated, self.now()],
        )?;
        Ok(())
    }

    pub fn quota_signals(&self) -> Result<Vec<QuotaRecord>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT agent_id, signal_json, simulated, at FROM quota_signals ORDER BY id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, bool>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (agent, signal, simulated, at) = row?;
            out.push(QuotaRecord {
                agent: AgentId::new(agent),
                signal: serde_json::from_str(&signal)?,
                simulated,
                at,
            });
        }
        Ok(out)
    }

    // -------------------------------------------------------------- approvals

    #[allow(clippy::too_many_arguments)]
    pub fn record_approval(
        &self,
        task: &TaskId,
        request_id: &ApprovalId,
        action: &Value,
        action_key: &str,
        decision: Decision,
        scope: GrantScope,
        origin: &str,
        agent: Option<&AgentId>,
        context_key: Option<&str>,
    ) -> Result<()> {
        self.conn()?.execute(
            "INSERT INTO approvals (task_id, request_id, action_json, action_key, decision, scope, origin, agent_id, at, context_key)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                task.as_str(),
                request_id.as_str(),
                serde_json::to_string(action)?,
                action_key,
                enum_str(&decision)?,
                enum_str(&scope)?,
                origin,
                agent.map(AgentId::as_str),
                self.now(),
                context_key
            ],
        )?;
        Ok(())
    }

    pub fn approvals(&self, task: &TaskId) -> Result<Vec<ApprovalRecord>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT request_id, action_json, action_key, decision, scope, origin, agent_id, at, context_key
             FROM approvals WHERE task_id = ?1 ORDER BY id",
        )?;
        let rows = stmt.query_map(params![task.as_str()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, Option<String>>(8)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (request_id, action, action_key, decision, scope, origin, agent, at, context_key) =
                row?;
            out.push(ApprovalRecord {
                request_id: ApprovalId::new(request_id),
                action: serde_json::from_str(&action)?,
                action_key,
                decision: serde_json::from_value(Value::String(decision))?,
                scope: serde_json::from_value(Value::String(scope))?,
                origin,
                agent: agent.map(AgentId::new),
                at,
                context_key,
            });
        }
        Ok(out)
    }
}

fn parse_state(value: &str) -> Result<TaskState> {
    TaskState::parse(value)
        .ok_or_else(|| StoreError::Corrupt(format!("unknown task state `{value}`")))
}

fn enum_str<T: serde::Serialize>(value: &T) -> Result<String> {
    match serde_json::to_value(value)? {
        Value::String(s) => Ok(s),
        other => Err(StoreError::Corrupt(format!(
            "expected string enum, got {other}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use continuum_core::{ManualClock, Subtask};

    fn store() -> Store {
        Store::open_in_memory(Arc::new(ManualClock::new(1_000))).expect("store")
    }

    fn spec() -> TaskSpec {
        TaskSpec {
            objective: "demo".into(),
            acceptance_criteria: vec![],
            constraints: vec![],
            subtasks: vec![Subtask {
                id: "s1".into(),
                title: "one".into(),
                idempotent: true,
            }],
            preferred_agents: vec![],
            models: Default::default(),
        }
    }

    fn task(store: &Store) -> TaskId {
        let project = store.create_project(Path::new("/tmp/x")).expect("project");
        store.create_task(&project, &spec()).expect("task")
    }

    #[test]
    fn transitions_are_validated_and_recorded() {
        let s = store();
        let t = task(&s);
        s.transition(&t, TaskState::Queued, TaskState::Preparing, "start")
            .expect("ok");
        let err = s
            .transition(&t, TaskState::Preparing, TaskState::Completed, "skip")
            .expect_err("illegal");
        assert!(matches!(err, StoreError::InvalidTransition { .. }));
        let err = s
            .transition(&t, TaskState::Queued, TaskState::Preparing, "stale")
            .expect_err("conflict");
        assert!(matches!(err, StoreError::StateConflict { .. }));
        assert_eq!(s.task(&t).expect("task").state, TaskState::Preparing);
        assert_eq!(s.transitions(&t).expect("transitions").len(), 2);
    }

    #[test]
    fn events_are_append_only() {
        let s = store();
        let t = task(&s);
        s.append_event(
            &t,
            EventSource::System,
            None,
            "x",
            &serde_json::json!({}),
            false,
        )
        .expect("append");
        let conn = s.conn().expect("conn");
        assert!(conn.execute("UPDATE events SET kind = 'y'", []).is_err());
        assert!(conn.execute("DELETE FROM events", []).is_err());
        assert!(conn.execute("DELETE FROM task_transitions", []).is_err());
    }

    #[test]
    fn secrets_are_redacted_before_they_are_written() {
        let s = store();
        let t = task(&s);
        let payload = serde_json::json!({ "output_excerpt": "OPENAI_API_KEY=sk-proj-abcdefghijklmnopqrstuvwx123456" });
        s.append_event(
            &t,
            EventSource::Agent,
            None,
            "command_executed",
            &payload,
            false,
        )
        .expect("append");
        let raw: String = s
            .conn()
            .expect("conn")
            .query_row("SELECT payload_json FROM events", [], |r| r.get(0))
            .expect("row");
        assert!(!raw.contains("sk-proj-"), "{raw}");
        assert!(raw.contains("[REDACTED:"), "{raw}");
    }

    #[test]
    fn runner_claim_is_exclusive() {
        let s = store();
        let t = task(&s);
        assert!(s.claim_runner(&t, "a").expect("claim"));
        assert!(!s.claim_runner(&t, "b").expect("claim"));
        s.release_runner(&t, "a").expect("release");
        assert!(s.claim_runner(&t, "b").expect("claim"));
        assert_eq!(s.clear_foreign_runner_claims("c").expect("clear"), 1);
    }

    #[test]
    fn subtask_completion_is_recorded_once() {
        let s = store();
        let t = task(&s);
        let a = AgentId::new("a");
        assert!(s
            .record_subtask_completion(&t, &"s1".into(), &a)
            .expect("first"));
        assert!(!s
            .record_subtask_completion(&t, &"s1".into(), &a)
            .expect("dup"));
        assert_eq!(s.completed_subtasks(&t).expect("list").len(), 1);
    }

    #[test]
    fn data_survives_reopen() {
        let dir = tempfile::tempdir().expect("tmp");
        let path = dir.path().join("state.db");
        let clock: Arc<dyn Clock> = Arc::new(ManualClock::new(5));
        let t = {
            let s = Store::open(&path, clock.clone()).expect("open");
            let t = task(&s);
            s.transition(&t, TaskState::Queued, TaskState::Preparing, "start")
                .expect("ok");
            t
        };
        let s = Store::open(&path, clock).expect("reopen");
        assert_eq!(s.task(&t).expect("task").state, TaskState::Preparing);
    }

    /// A database as the published v3 release left it (synthetic data),
    /// upgraded by opening it with the current code.
    #[test]
    fn a_v3_database_upgrades_preserving_tasks_approvals_and_checkpoints() {
        let dir = tempfile::tempdir().expect("tmp");
        let path = dir.path().join("old.db");
        let checkpoint = serde_json::json!({ "schema_version": 1, "checkpoint_id": "cp_old", "objective": "demo" });
        {
            let conn = Connection::open(&path).expect("open");
            schema::migrate_to(&conn, 3).expect("v3");
            let spec = serde_json::to_string(&spec()).expect("spec");
            conn.execute_batch(&format!(
                "INSERT INTO projects (id, root, created_at, name, settings_json) VALUES ('p1', '/tmp/x', 1, 'Old', '{{}}');
                 INSERT INTO tasks (id, project_id, objective, spec_json, state, created_at, updated_at)
                     VALUES ('t1', 'p1', 'demo', '{spec}', 'paused', 1, 2);
                 INSERT INTO task_transitions (task_id, from_state, to_state, reason, at) VALUES ('t1', 'queued', 'preparing', 'start', 1);
                 INSERT INTO approvals (task_id, request_id, action_json, action_key, decision, scope, origin, agent_id, at)
                     VALUES ('t1', 'appr_1', '{{\"kind\":\"run_command\",\"program\":\"cargo\",\"args\":[\"test\"]}}',
                             '{{\"kind\":\"run_command\",\"program\":\"cargo\",\"args\":[\"test\"]}}', 'approve', 'task', 'user', 'codex', 3);
                 INSERT INTO checkpoints (id, task_id, reason, payload_json, digest, valid, issues_json, at)
                     VALUES ('cp_old', 't1', 'blocked', '{checkpoint}', 'abc', 1, '[]', 4);
                 INSERT INTO memory (project_id, kind, title, body, source, at, shared) VALUES ('p1', 'note', 'n', 'b', 'user', 5, 0);"
            ))
            .expect("seed");
        }
        let store = Store::open(&path, Arc::new(ManualClock::new(10))).expect("upgrade");
        let version: i64 = store
            .conn()
            .expect("conn")
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .expect("version");
        assert_eq!(version, i64::try_from(schema::LATEST).expect("fits"));
        let task = TaskId::new("t1");
        assert_eq!(store.task(&task).expect("task").state, TaskState::Paused);
        assert_eq!(store.transitions(&task).expect("transitions").len(), 1);
        let approvals = store.approvals(&task).expect("approvals");
        assert_eq!(approvals.len(), 1);
        assert_eq!(approvals[0].decision, Decision::Approve);
        assert!(
            approvals[0].context_key.is_none(),
            "a legacy approval has no context, so it is never reusable"
        );
        let checkpoints = store.checkpoints(&task).expect("checkpoints");
        assert_eq!(checkpoints[0].payload, checkpoint);
        assert!(
            !store.memory(&ProjectId::new("p1")).expect("memory")[0].shared,
            "sharing choice kept"
        );
        // The new ledger works for the old task, and history stays protected.
        let observation = continuum_core::operation::OperationObservation {
            session: None,
            item: Some("i".into()),
            kind: continuum_core::operation::OperationKind::Command,
            subject: "ls".into(),
            cwd: None,
            sandbox: None,
            hints: vec![],
            paths: vec![],
        };
        store
            .record_operation(OperationReport {
                task: &task,
                run: "r",
                agent: &AgentId::new("codex"),
                subtask: None,
                observation: &observation,
                workspace_root: "/tmp/x",
                context_digest: "d",
                event: &continuum_core::operation::OperationEvent::Started,
            })
            .expect("ledger");
        assert!(store
            .conn()
            .expect("conn")
            .execute("DELETE FROM checkpoints", [])
            .is_err());
        // Opening again is a no-op.
        drop(store);
        Store::open(&path, Arc::new(ManualClock::new(11))).expect("reopen");
    }
}
