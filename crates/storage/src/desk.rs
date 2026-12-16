//! General desktop work (ADR 0008): grants, app grants, desk tasks, their
//! events, and the actions Continuum proposes or performs.

use crate::{Result, Store, StoreError};
use continuum_core::generate_id;
use continuum_core::grant::{Access, AppGrant, Grant, GrantKind};
use rusqlite::{params, OptionalExtension, Row};
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeskTask {
    pub id: String,
    pub request: String,
    pub agent: String,
    /// `queued`, `running`, `waiting_agent`, `completed`, `failed`,
    /// `cancelled` or `interrupted`.
    pub state: String,
    pub grant_ids: Vec<i64>,
    pub staging: Option<PathBuf>,
    pub result: Option<String>,
    pub detail: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    /// The command-center seat (screen) that ran it, if any.
    pub seat_id: Option<String>,
    /// The role it ran as, if any.
    pub role_id: Option<String>,
    /// The team run it belongs to, if any.
    pub team_id: Option<String>,
    /// Desk task ids this step waits for.
    pub depends_on: Vec<String>,
    /// The step's key in its team plan (`plan` for the coordinator's step).
    pub plan_key: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DeskEvent {
    pub seq: i64,
    pub task_id: String,
    pub kind: String,
    pub payload: Value,
    pub at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DeskAction {
    pub id: i64,
    pub task_id: String,
    /// `save` or `move`.
    pub kind: String,
    pub payload: Value,
    pub needs_approval: bool,
    /// `proposed`, `applied`, `discarded` or `failed`.
    pub state: String,
    pub outcome: Option<String>,
}

/// `handed_off`: the user sent this request on to the whole team instead.
/// Not terminal: `routing` (the orchestrator is deciding where it goes) and
/// `handoff` (it suggested another screen or the team, and waits for the
/// user's answer).
pub const TERMINAL_DESK_STATES: &[&str] = &[
    "completed",
    "failed",
    "cancelled",
    "interrupted",
    "skipped",
    "handed_off",
];

fn grant_from_row(row: &Row<'_>) -> rusqlite::Result<Grant> {
    let kind: String = row.get(2)?;
    Ok(Grant {
        id: row.get(0)?,
        path: PathBuf::from(row.get::<_, String>(1)?),
        kind: if kind == "file" {
            GrantKind::File
        } else {
            GrantKind::Folder
        },
        access: Access {
            read: row.get::<_, i64>(3)? != 0,
            send: row.get::<_, i64>(4)? != 0,
            modify: row.get::<_, i64>(5)? != 0,
        },
        created_at: row.get(6)?,
        revoked_at: row.get(7)?,
    })
}

fn task_from_row(row: &Row<'_>) -> rusqlite::Result<DeskTask> {
    let ids: String = row.get(4)?;
    Ok(DeskTask {
        id: row.get(0)?,
        request: row.get(1)?,
        agent: row.get(2)?,
        state: row.get(3)?,
        grant_ids: serde_json::from_str(&ids).unwrap_or_default(),
        staging: row.get::<_, Option<String>>(5)?.map(PathBuf::from),
        result: row.get(6)?,
        detail: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
        seat_id: row.get(10)?,
        role_id: row.get(11)?,
        team_id: row.get(12)?,
        depends_on: row
            .get::<_, Option<String>>(13)?
            .and_then(|d| serde_json::from_str(&d).ok())
            .unwrap_or_default(),
        plan_key: row.get(14)?,
    })
}

fn action_from_row(row: &Row<'_>) -> rusqlite::Result<DeskAction> {
    let payload: String = row.get(3)?;
    Ok(DeskAction {
        id: row.get(0)?,
        task_id: row.get(1)?,
        kind: row.get(2)?,
        payload: serde_json::from_str(&payload).unwrap_or(Value::Null),
        needs_approval: row.get::<_, i64>(4)? != 0,
        state: row.get(5)?,
        outcome: row.get(6)?,
    })
}

const TASK_COLUMNS: &str =
    "id, request, agent, state, grant_ids, staging, result, detail, created_at, updated_at, seat_id, role_id, team_id, depends_on, plan_key";
const ACTION_COLUMNS: &str = "id, task_id, kind, payload, needs_approval, state, outcome";

impl Store {
    // ------------------------------------------------------------------ grants

    /// Adds a grant for a canonical path. An active grant for the same path
    /// is updated instead of duplicated.
    pub fn add_grant(&self, path: &Path, kind: GrantKind, access: Access) -> Result<Grant> {
        let access = access.normalized();
        let now = self.now();
        let conn = self.conn()?;
        let path_text = path.to_string_lossy().into_owned();
        let existing: Option<i64> = conn
            .query_row(
                "SELECT id FROM grants WHERE path = ?1 AND revoked_at IS NULL",
                params![path_text],
                |r| r.get(0),
            )
            .optional()?;
        let id = match existing {
            Some(id) => {
                conn.execute(
                    "UPDATE grants SET can_read = ?2, can_send = ?3, can_modify = ?4 WHERE id = ?1",
                    params![id, access.read, access.send, access.modify],
                )?;
                id
            }
            None => {
                conn.execute(
                    "INSERT INTO grants (path, kind, can_read, can_send, can_modify, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        path_text,
                        match kind {
                            GrantKind::File => "file",
                            GrantKind::Folder => "folder",
                        },
                        access.read,
                        access.send,
                        access.modify,
                        now
                    ],
                )?;
                conn.last_insert_rowid()
            }
        };
        drop(conn);
        self.grant(id)
    }

    pub fn grant(&self, id: i64) -> Result<Grant> {
        let conn = self.conn()?;
        conn.query_row(
            "SELECT id, path, kind, can_read, can_send, can_modify, created_at, revoked_at
             FROM grants WHERE id = ?1",
            params![id],
            grant_from_row,
        )
        .optional()?
        .ok_or_else(|| StoreError::Corrupt(format!("grant {id} not found")))
    }

    /// Active grants, oldest first.
    pub fn active_grants(&self) -> Result<Vec<Grant>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, path, kind, can_read, can_send, can_modify, created_at, revoked_at
             FROM grants WHERE revoked_at IS NULL ORDER BY id",
        )?;
        let rows = stmt.query_map([], grant_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_grant_access(&self, id: i64, access: Access) -> Result<bool> {
        let access = access.normalized();
        let n = self.conn()?.execute(
            "UPDATE grants SET can_read = ?2, can_send = ?3, can_modify = ?4
             WHERE id = ?1 AND revoked_at IS NULL",
            params![id, access.read, access.send, access.modify],
        )?;
        Ok(n == 1)
    }

    pub fn revoke_grant(&self, id: i64) -> Result<bool> {
        let now = self.now();
        let n = self.conn()?.execute(
            "UPDATE grants SET revoked_at = ?2 WHERE id = ?1 AND revoked_at IS NULL",
            params![id, now],
        )?;
        Ok(n == 1)
    }

    // -------------------------------------------------------------- app grants

    pub fn add_app_grant(&self, path: &Path, name: &str) -> Result<AppGrant> {
        let now = self.now();
        let conn = self.conn()?;
        let path_text = path.to_string_lossy().into_owned();
        let existing: Option<i64> = conn
            .query_row(
                "SELECT id FROM app_grants WHERE path = ?1 AND revoked_at IS NULL",
                params![path_text],
                |r| r.get(0),
            )
            .optional()?;
        let id = match existing {
            Some(id) => id,
            None => {
                conn.execute(
                    "INSERT INTO app_grants (path, name, created_at) VALUES (?1, ?2, ?3)",
                    params![path_text, name, now],
                )?;
                conn.last_insert_rowid()
            }
        };
        Ok(AppGrant {
            id,
            path: path.to_path_buf(),
            name: name.to_owned(),
            created_at: now,
            revoked_at: None,
        })
    }

    pub fn active_app_grants(&self) -> Result<Vec<AppGrant>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, path, name, created_at, revoked_at FROM app_grants
             WHERE revoked_at IS NULL ORDER BY name",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(AppGrant {
                id: r.get(0)?,
                path: PathBuf::from(r.get::<_, String>(1)?),
                name: r.get(2)?,
                created_at: r.get(3)?,
                revoked_at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn revoke_app_grant(&self, id: i64) -> Result<bool> {
        let now = self.now();
        let n = self.conn()?.execute(
            "UPDATE app_grants SET revoked_at = ?2 WHERE id = ?1 AND revoked_at IS NULL",
            params![id, now],
        )?;
        Ok(n == 1)
    }

    // ------------------------------------------------------------------ tasks

    pub fn create_desk_task(
        &self,
        request: &str,
        agent: &str,
        state: &str,
        grant_ids: &[i64],
        detail: Option<&str>,
    ) -> Result<DeskTask> {
        let id = generate_id("desk");
        let now = self.now();
        self.conn()?.execute(
            "INSERT INTO desk_tasks (id, request, agent, state, grant_ids, detail, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
            params![id, request, agent, state, serde_json::to_string(grant_ids)?, detail, now],
        )?;
        self.desk_task(&id)
    }

    /// Records which seat and role a task runs as. Set once, at submission.
    pub fn set_desk_assignment(
        &self,
        id: &str,
        seat: Option<&str>,
        role: Option<&str>,
    ) -> Result<()> {
        self.conn()?.execute(
            "UPDATE desk_tasks SET seat_id = ?2, role_id = ?3 WHERE id = ?1",
            params![id, seat, role],
        )?;
        Ok(())
    }

    pub fn desk_task(&self, id: &str) -> Result<DeskTask> {
        let conn = self.conn()?;
        conn.query_row(
            &format!("SELECT {TASK_COLUMNS} FROM desk_tasks WHERE id = ?1"),
            params![id],
            task_from_row,
        )
        .optional()?
        .ok_or_else(|| StoreError::Corrupt(format!("desk task {id} not found")))
    }

    pub fn desk_tasks(&self) -> Result<Vec<DeskTask>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(&format!(
            "SELECT {TASK_COLUMNS} FROM desk_tasks ORDER BY created_at, rowid"
        ))?;
        let rows = stmt.query_map([], task_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Desk tasks changed at or after `since` (for watchers that only need
    /// recent work).
    pub fn desk_tasks_updated_since(&self, since: i64) -> Result<Vec<DeskTask>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(&format!(
            "SELECT {TASK_COLUMNS} FROM desk_tasks WHERE updated_at >= ?1 ORDER BY created_at, rowid"
        ))?;
        let rows = stmt.query_map(params![since], task_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Moves a task to `state` unless it has already finished. Returns
    /// whether it changed: a task that was cancelled stays cancelled even if
    /// its process reports completion afterwards.
    pub fn set_desk_state(&self, id: &str, state: &str, detail: Option<&str>) -> Result<bool> {
        let now = self.now();
        let terminal = TERMINAL_DESK_STATES
            .iter()
            .map(|s| format!("'{s}'"))
            .collect::<Vec<_>>()
            .join(",");
        let n = self.conn()?.execute(
            &format!(
                "UPDATE desk_tasks SET state = ?2, detail = COALESCE(?3, detail), updated_at = ?4
                 WHERE id = ?1 AND state NOT IN ({terminal})"
            ),
            params![id, state, detail, now],
        )?;
        Ok(n == 1)
    }

    pub fn set_desk_staging(&self, id: &str, staging: &Path) -> Result<()> {
        self.conn()?.execute(
            "UPDATE desk_tasks SET staging = ?2 WHERE id = ?1",
            params![id, staging.to_string_lossy()],
        )?;
        Ok(())
    }

    pub fn set_desk_result(&self, id: &str, result: &str) -> Result<()> {
        self.conn()?.execute(
            "UPDATE desk_tasks SET result = ?2 WHERE id = ?1",
            params![id, result],
        )?;
        Ok(())
    }

    /// Moves an explicitly assigned task to another agent; only while it is
    /// waiting for its agent.
    pub fn reassign_desk_task(&self, id: &str, agent: &str) -> Result<bool> {
        let now = self.now();
        let n = self.conn()?.execute(
            "UPDATE desk_tasks SET agent = ?2, state = 'queued', detail = NULL, updated_at = ?3
             WHERE id = ?1 AND state = 'waiting_agent'",
            params![id, agent, now],
        )?;
        Ok(n == 1)
    }

    /// Gives a task to a screen (seat, agent and role together) and sets
    /// its state, as the orchestrator or the user's handoff answer decides.
    /// Refused while the task is running, and for finished tasks other than
    /// failed ones (a step that hit a usage limit moves to another agent).
    pub fn route_desk_task(
        &self,
        id: &str,
        seat: &str,
        agent: &str,
        role: Option<&str>,
        state: &str,
    ) -> Result<bool> {
        let now = self.now();
        let n = self.conn()?.execute(
            "UPDATE desk_tasks SET seat_id = ?2, agent = ?3, role_id = ?4, state = ?5, detail = NULL, updated_at = ?6
             WHERE id = ?1 AND state IN ('routing', 'handoff', 'queued', 'waiting_agent', 'blocked', 'failed')",
            params![id, seat, agent, role, state, now],
        )?;
        Ok(n == 1)
    }

    /// Records the tasks whose results this one builds on (a handoff from
    /// one screen to another).
    pub fn set_desk_depends_on(&self, id: &str, depends_on: &[String]) -> Result<()> {
        self.conn()?.execute(
            "UPDATE desk_tasks SET depends_on = ?2 WHERE id = ?1",
            params![id, serde_json::to_string(depends_on)?],
        )?;
        Ok(())
    }

    /// Tasks left `queued` or `running` by a previous run of the app. They
    /// are marked interrupted, never re-run automatically.
    pub fn interrupt_unfinished_desk_tasks(&self) -> Result<Vec<String>> {
        let ids: Vec<String> = {
            let conn = self.conn()?;
            let mut stmt = conn.prepare(
                "SELECT id FROM desk_tasks WHERE state IN ('routing', 'queued', 'running', 'blocked')",
            )?;
            let rows = stmt.query_map([], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for id in &ids {
            self.set_desk_state(
                id,
                "interrupted",
                Some("Continuum closed while this was running. It wasn't restarted, so nothing ran twice."),
            )?;
        }
        Ok(ids)
    }

    // ----------------------------------------------------------------- events

    pub fn append_desk_event(&self, task: &str, kind: &str, payload: &Value) -> Result<()> {
        let now = self.now();
        self.conn()?.execute(
            "INSERT INTO desk_events (task_id, kind, payload, at) VALUES (?1, ?2, ?3, ?4)",
            params![task, kind, serde_json::to_string(payload)?, now],
        )?;
        Ok(())
    }

    pub fn desk_events(&self, task: &str) -> Result<Vec<DeskEvent>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT seq, task_id, kind, payload, at FROM desk_events WHERE task_id = ?1 ORDER BY seq",
        )?;
        let rows = stmt.query_map(params![task], |r| {
            let payload: String = r.get(3)?;
            Ok(DeskEvent {
                seq: r.get(0)?,
                task_id: r.get(1)?,
                kind: r.get(2)?,
                payload: serde_json::from_str(&payload).unwrap_or(Value::Null),
                at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // ---------------------------------------------------------------- actions

    pub fn propose_desk_action(
        &self,
        task: &str,
        kind: &str,
        payload: &Value,
        needs_approval: bool,
    ) -> Result<DeskAction> {
        let now = self.now();
        let id = {
            let conn = self.conn()?;
            conn.execute(
                "INSERT INTO desk_actions (task_id, kind, payload, needs_approval, state, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 'proposed', ?5, ?5)",
                params![task, kind, serde_json::to_string(payload)?, needs_approval, now],
            )?;
            conn.last_insert_rowid()
        };
        self.desk_action(id)
    }

    pub fn desk_action(&self, id: i64) -> Result<DeskAction> {
        let conn = self.conn()?;
        conn.query_row(
            &format!("SELECT {ACTION_COLUMNS} FROM desk_actions WHERE id = ?1"),
            params![id],
            action_from_row,
        )
        .optional()?
        .ok_or_else(|| StoreError::Corrupt(format!("desk action {id} not found")))
    }

    pub fn desk_actions(&self, task: &str) -> Result<Vec<DeskAction>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(&format!(
            "SELECT {ACTION_COLUMNS} FROM desk_actions WHERE task_id = ?1 ORDER BY id"
        ))?;
        let rows = stmt.query_map(params![task], action_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn proposed_desk_actions(&self) -> Result<Vec<DeskAction>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(&format!(
            "SELECT {ACTION_COLUMNS} FROM desk_actions WHERE state = 'proposed' ORDER BY id"
        ))?;
        let rows = stmt.query_map([], action_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Settles a proposed action. Returns false if it was already settled,
    /// so an action can never be applied twice.
    pub fn settle_desk_action(&self, id: i64, state: &str, outcome: &str) -> Result<bool> {
        let now = self.now();
        let n = self.conn()?.execute(
            "UPDATE desk_actions SET state = ?2, outcome = ?3, updated_at = ?4
             WHERE id = ?1 AND state = 'proposed'",
            params![id, state, outcome, now],
        )?;
        Ok(n == 1)
    }
}

/// Token usage reported by past desk and team runs.
impl Store {
    /// The last `limit` finished runs: `(agent, usage)` as each CLI reported
    /// it (see `continuum_core::models::usage_history`).
    pub fn run_usage(&self, limit: usize) -> Result<Vec<(String, serde_json::Value)>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT t.agent, e.payload FROM desk_events e JOIN desk_tasks t ON t.id = e.task_id
             WHERE e.kind = 'finished' ORDER BY e.seq DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![i64::try_from(limit).unwrap_or(i64::MAX)], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (agent, payload) = row?;
            let usage = serde_json::from_str::<serde_json::Value>(&payload)
                .ok()
                .and_then(|v| v.get("usage").cloned())
                .unwrap_or(serde_json::Value::Null);
            out.push((agent, usage));
        }
        Ok(out)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use continuum_core::ManualClock;
    use std::sync::Arc;

    fn store() -> Store {
        Store::open_in_memory(Arc::new(ManualClock::new(1_000))).unwrap()
    }

    #[test]
    fn recent_tasks_only() {
        let clock = Arc::new(ManualClock::new(1_000));
        let s = Store::open_in_memory(clock.clone()).unwrap();
        let old = s
            .create_desk_task("old", "codex", "routing", &[], None)
            .unwrap();
        clock.set(50_000);
        let new = s
            .create_desk_task("new", "codex", "routing", &[], None)
            .unwrap();
        let recent: Vec<String> = s
            .desk_tasks_updated_since(10_000)
            .unwrap()
            .into_iter()
            .map(|t| t.id)
            .collect();
        assert_eq!(recent, vec![new.id.clone()]);
        // Changing the old one brings it back into view.
        s.set_desk_state(&old.id, "running", None).unwrap();
        assert_eq!(s.desk_tasks_updated_since(10_000).unwrap().len(), 2);
    }

    #[test]
    fn routing_moves_a_task_between_screens_but_never_while_it_runs() {
        let s = store();
        let t = s
            .create_desk_task("build the page", "codex", "routing", &[], None)
            .unwrap();
        assert!(s
            .route_desk_task(
                &t.id,
                "seat_b",
                "claude-code",
                Some("builtin:frontend-developer"),
                "handoff"
            )
            .unwrap());
        let moved = s.desk_task(&t.id).unwrap();
        assert_eq!(
            (
                moved.seat_id.as_deref(),
                moved.agent.as_str(),
                moved.state.as_str()
            ),
            (Some("seat_b"), "claude-code", "handoff")
        );
        s.set_desk_state(&t.id, "running", None).unwrap();
        assert!(!s
            .route_desk_task(&t.id, "seat_c", "codex", None, "queued")
            .unwrap());
        s.set_desk_depends_on(&t.id, &["desk_a".to_owned()])
            .unwrap();
        assert_eq!(
            s.desk_task(&t.id).unwrap().depends_on,
            vec!["desk_a".to_owned()]
        );
        // Handing a request to the team ends it; it can't be restarted.
        let u = s
            .create_desk_task("big job", "codex", "handoff", &[], None)
            .unwrap();
        s.set_desk_state(&u.id, "handed_off", Some("Sent to the team."))
            .unwrap();
        assert!(!s.set_desk_state(&u.id, "queued", None).unwrap());
        // A restart interrupts a task the orchestrator was still routing.
        let r = s
            .create_desk_task("x", "codex", "routing", &[], None)
            .unwrap();
        let interrupted = s.interrupt_unfinished_desk_tasks().unwrap();
        assert!(
            interrupted.contains(&r.id) && interrupted.contains(&t.id),
            "routing and running both stop"
        );
        assert!(!interrupted.contains(&u.id));
    }

    #[test]
    fn grants_are_updated_not_duplicated_and_revocation_is_final() {
        let s = store();
        let read = Access {
            read: true,
            ..Access::default()
        };
        let g = s
            .add_grant(Path::new("/u/docs"), GrantKind::Folder, read)
            .unwrap();
        let again = s
            .add_grant(
                Path::new("/u/docs"),
                GrantKind::Folder,
                Access {
                    send: true,
                    ..Access::default()
                },
            )
            .unwrap();
        assert_eq!(g.id, again.id);
        assert!(again.access.send && again.access.read, "send implies read");
        assert!(s.revoke_grant(g.id).unwrap());
        assert!(!s.revoke_grant(g.id).unwrap());
        assert!(s.active_grants().unwrap().is_empty());
        assert!(
            !s.set_grant_access(g.id, read).unwrap(),
            "revoked grants can't be changed"
        );
    }

    #[test]
    fn finished_tasks_stay_finished_and_actions_settle_once() {
        let s = store();
        let t = s
            .create_desk_task("sum", "codex", "running", &[1], None)
            .unwrap();
        assert!(s
            .set_desk_state(&t.id, "cancelled", Some("stopped"))
            .unwrap());
        assert!(!s.set_desk_state(&t.id, "completed", None).unwrap());
        assert_eq!(s.desk_task(&t.id).unwrap().state, "cancelled");
        let a = s
            .propose_desk_action(&t.id, "save", &serde_json::json!({"to": "/u/x"}), false)
            .unwrap();
        assert!(s.settle_desk_action(a.id, "applied", "saved").unwrap());
        assert!(!s.settle_desk_action(a.id, "applied", "again").unwrap());
        assert!(s.proposed_desk_actions().unwrap().is_empty());
    }

    #[test]
    fn unfinished_tasks_are_interrupted_on_restart_and_never_requeued() {
        let s = store();
        let a = s
            .create_desk_task("a", "codex", "running", &[], None)
            .unwrap();
        let b = s
            .create_desk_task("b", "codex", "completed", &[], None)
            .unwrap();
        let c = s
            .create_desk_task("c", "claude-code", "waiting_agent", &[], Some("blocked"))
            .unwrap();
        assert_eq!(
            s.interrupt_unfinished_desk_tasks().unwrap(),
            vec![a.id.clone()]
        );
        assert_eq!(s.desk_task(&a.id).unwrap().state, "interrupted");
        assert_eq!(s.desk_task(&b.id).unwrap().state, "completed");
        assert_eq!(s.desk_task(&c.id).unwrap().state, "waiting_agent");
        assert!(s.reassign_desk_task(&c.id, "codex").unwrap());
        assert!(!s.reassign_desk_task(&b.id, "codex").unwrap());
    }
}
