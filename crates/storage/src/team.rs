//! Team runs: one request planned into steps for several seats. Steps are
//! ordinary desk tasks with a `team_id`, a `plan_key` and the ids of the
//! steps they wait for (`depends_on`).

use crate::desk::DeskTask;
use crate::{Result, Store, StoreError};
use continuum_core::generate_id;
use rusqlite::{params, OptionalExtension, Row};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct TeamRun {
    pub id: String,
    pub request: String,
    pub coordinator_seat: Option<String>,
    /// `planning`, `running`, `completed`, `partial`, `failed`, `cancelled`
    /// or `interrupted`.
    pub state: String,
    pub plan: Option<Value>,
    pub detail: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

pub const TERMINAL_TEAM_STATES: &[&str] =
    &["completed", "partial", "failed", "cancelled", "interrupted"];

/// A new step to create.
pub struct NewStep<'a> {
    pub request: &'a str,
    pub agent: &'a str,
    pub seat_id: Option<&'a str>,
    pub role_id: Option<&'a str>,
    pub grant_ids: &'a [i64],
    pub depends_on: &'a [String],
    pub plan_key: &'a str,
    /// `queued` (ready now) or `blocked` (waiting for prerequisites).
    pub state: &'a str,
}

fn team_from_row(row: &Row<'_>) -> rusqlite::Result<TeamRun> {
    let plan: Option<String> = row.get(4)?;
    Ok(TeamRun {
        id: row.get(0)?,
        request: row.get(1)?,
        coordinator_seat: row.get(2)?,
        state: row.get(3)?,
        plan: plan.and_then(|p| serde_json::from_str(&p).ok()),
        detail: row.get(5)?,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

const TEAM_COLUMNS: &str =
    "id, request, coordinator_seat, state, plan_json, detail, created_at, updated_at";

impl Store {
    pub fn create_team_run(
        &self,
        request: &str,
        coordinator_seat: Option<&str>,
    ) -> Result<TeamRun> {
        let id = generate_id("team");
        let now = self.now();
        self.conn()?.execute(
            "INSERT INTO team_runs (id, request, coordinator_seat, state, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'planning', ?4, ?4)",
            params![id, request, coordinator_seat, now],
        )?;
        self.team_run(&id)
    }

    pub fn team_run(&self, id: &str) -> Result<TeamRun> {
        let conn = self.conn()?;
        conn.query_row(
            &format!("SELECT {TEAM_COLUMNS} FROM team_runs WHERE id = ?1"),
            params![id],
            team_from_row,
        )
        .optional()?
        .ok_or_else(|| StoreError::Corrupt(format!("team run {id} not found")))
    }

    pub fn team_runs(&self) -> Result<Vec<TeamRun>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(&format!(
            "SELECT {TEAM_COLUMNS} FROM team_runs ORDER BY created_at, rowid"
        ))?;
        let rows = stmt.query_map([], team_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Updates a team run's state (and plan, when given). Finished runs stay
    /// finished unless `reopen` is set (an explicit resume by the user).
    pub fn set_team_state(
        &self,
        id: &str,
        state: &str,
        detail: Option<&str>,
        plan: Option<&Value>,
        reopen: bool,
    ) -> Result<bool> {
        let now = self.now();
        let terminal = TERMINAL_TEAM_STATES
            .iter()
            .map(|s| format!("'{s}'"))
            .collect::<Vec<_>>()
            .join(",");
        let guard = if reopen {
            String::new()
        } else {
            format!(" AND state NOT IN ({terminal})")
        };
        let plan = plan.map(serde_json::to_string).transpose()?;
        let n = self.conn()?.execute(
            &format!(
                "UPDATE team_runs SET state = ?2, detail = ?3, plan_json = COALESCE(?4, plan_json), updated_at = ?5
                 WHERE id = ?1{guard}"
            ),
            params![id, state, detail, plan, now],
        )?;
        Ok(n == 1)
    }

    /// Runs left planning or running by a previous run of the app.
    pub fn interrupt_unfinished_team_runs(&self) -> Result<Vec<String>> {
        let ids: Vec<String> = {
            let conn = self.conn()?;
            let mut stmt =
                conn.prepare("SELECT id FROM team_runs WHERE state IN ('planning', 'running')")?;
            let rows = stmt.query_map([], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for id in &ids {
            self.set_team_state(
                id,
                "interrupted",
                Some("Continuum closed while the team was working. Finished steps are kept; resume to run the rest."),
                None,
                false,
            )?;
        }
        Ok(ids)
    }

    /// Creates one step of a team run.
    pub fn create_team_step(&self, team: &str, step: &NewStep<'_>) -> Result<DeskTask> {
        let task =
            self.create_desk_task(step.request, step.agent, step.state, step.grant_ids, None)?;
        self.set_desk_assignment(&task.id, step.seat_id, step.role_id)?;
        self.conn()?.execute(
            "UPDATE desk_tasks SET team_id = ?2, depends_on = ?3, plan_key = ?4 WHERE id = ?1",
            params![
                task.id,
                team,
                serde_json::to_string(step.depends_on)?,
                step.plan_key
            ],
        )?;
        self.desk_task(&task.id)
    }

    pub fn team_steps(&self, team: &str) -> Result<Vec<DeskTask>> {
        Ok(self
            .desk_tasks()?
            .into_iter()
            .filter(|t| t.team_id.as_deref() == Some(team))
            .collect())
    }

    /// Puts an unfinished step back in line, on the user's request: `queued`
    /// or `blocked`. Completed steps are never re-run.
    /// Records which screen the orchestrator chose to plan the run.
    pub fn set_team_coordinator(&self, id: &str, seat: &str) -> Result<()> {
        let now = self.now();
        self.conn()?.execute(
            "UPDATE team_runs SET coordinator_seat = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, seat, now],
        )?;
        Ok(())
    }

    pub fn requeue_team_step(&self, id: &str, state: &str) -> Result<bool> {
        let now = self.now();
        let n = self.conn()?.execute(
            "UPDATE desk_tasks SET state = ?2, detail = NULL, updated_at = ?3
             WHERE id = ?1 AND team_id IS NOT NULL
               AND state IN ('interrupted', 'failed', 'skipped', 'cancelled')",
            params![id, state, now],
        )?;
        Ok(n == 1)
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

    fn step<'a>(key: &'a str, deps: &'a [String], state: &'a str) -> NewStep<'a> {
        NewStep {
            request: "do it",
            agent: "codex",
            seat_id: Some("seat_codex_1"),
            role_id: None,
            grant_ids: &[],
            depends_on: deps,
            plan_key: key,
            state,
        }
    }

    #[test]
    fn steps_record_their_team_dependencies_and_plan_keys() {
        let s = store();
        let team = s
            .create_team_run("Index the reports", Some("seat_codex_1"))
            .unwrap();
        assert_eq!(team.state, "planning");
        let a = s
            .create_team_step(&team.id, &step("organize", &[], "queued"))
            .unwrap();
        let deps = vec![a.id.clone()];
        let b = s
            .create_team_step(&team.id, &step("index", &deps, "blocked"))
            .unwrap();
        assert_eq!(b.depends_on, deps);
        assert_eq!(b.plan_key.as_deref(), Some("index"));
        assert_eq!(b.team_id.as_deref(), Some(team.id.as_str()));
        assert_eq!(b.seat_id.as_deref(), Some("seat_codex_1"));
        assert_eq!(s.team_steps(&team.id).unwrap().len(), 2);
    }

    #[test]
    fn restarts_interrupt_unfinished_steps_and_runs_and_only_unfinished_steps_requeue() {
        let s = store();
        let team = s.create_team_run("x", None).unwrap();
        s.set_team_state(
            &team.id,
            "running",
            None,
            Some(&serde_json::json!({"tasks": []})),
            false,
        )
        .unwrap();
        let done = s
            .create_team_step(&team.id, &step("a", &[], "completed"))
            .unwrap();
        let blocked = s
            .create_team_step(&team.id, &step("b", &[], "blocked"))
            .unwrap();
        s.interrupt_unfinished_desk_tasks().unwrap();
        assert_eq!(
            s.interrupt_unfinished_team_runs().unwrap(),
            vec![team.id.clone()]
        );
        assert_eq!(s.desk_task(&blocked.id).unwrap().state, "interrupted");
        assert_eq!(s.team_run(&team.id).unwrap().state, "interrupted");
        assert!(s.team_run(&team.id).unwrap().plan.is_some());
        // Resume: the unfinished step goes back in line; the finished one can't.
        assert!(s.requeue_team_step(&blocked.id, "queued").unwrap());
        assert!(!s.requeue_team_step(&done.id, "queued").unwrap());
        assert!(!s
            .set_team_state(&team.id, "running", None, None, false)
            .unwrap());
        assert!(s
            .set_team_state(&team.id, "running", None, None, true)
            .unwrap());
    }
}
