//! Operation ledger storage (ADR 0007).
//!
//! `operations` rows are immutable; `operation_events` is append-only. Both
//! are protected by triggers. The current state of an operation is derived
//! with `continuum_core::operation::derive`, never stored.

use crate::{Result, Store, StoreError};
use continuum_core::operation::{derive, OperationEvent, OperationObservation, OperationState};
use continuum_core::{generate_id, AgentId, Millis, TaskId};
use rusqlite::{params, OptionalExtension};

#[derive(Clone, Debug)]
pub struct OperationRecord {
    pub id: String,
    pub task: TaskId,
    pub run: String,
    pub agent: AgentId,
    pub observation: OperationObservation,
    pub workspace_root: String,
    /// Identifies the recorded context (kind, subject, cwd, sandbox). It is
    /// not an idempotency key for any external system.
    pub context_digest: String,
    pub events: Vec<OperationEvent>,
    pub at: Millis,
    /// The subtask in progress when it was first reported.
    pub subtask: Option<String>,
    /// An earlier run's operation that reported the same provider ids.
    pub prior_operation: Option<String>,
}

impl OperationRecord {
    pub fn state(&self) -> OperationState {
        derive(&self.observation, &self.workspace_root, &self.events)
    }
}

/// One report to record.
#[derive(Clone, Copy, Debug)]
pub struct OperationReport<'a> {
    pub task: &'a TaskId,
    pub run: &'a str,
    pub agent: &'a AgentId,
    pub subtask: Option<&'a str>,
    pub observation: &'a OperationObservation,
    pub workspace_root: &'a str,
    pub context_digest: &'a str,
    pub event: &'a OperationEvent,
}

impl Store {
    /// Records an operation event and returns the operation id.
    ///
    /// Identity: reports with the same provider identifiers (session and
    /// item) **in the same run** of the same agent land on one record, so
    /// duplicates and out-of-order reports never create a second operation.
    /// A report from another run is always a new operation, even if the
    /// provider reused its identifiers (it is linked via `prior_operation`),
    /// so it can neither erase the earlier one's uncertainty nor inherit its
    /// review. A same-run report whose details differ materially is kept as
    /// an `ObservationChanged` event, which invalidates any review.
    ///
    /// Secrets in the observation are redacted before anything is written.
    pub fn record_operation(&self, report: OperationReport<'_>) -> Result<String> {
        let mut observation_value = serde_json::to_value(report.observation)?;
        continuum_core::redact::redact_json(&mut observation_value);
        let redacted: OperationObservation = serde_json::from_value(observation_value.clone())?;
        let correlation = report.observation.correlation();
        let now = self.now();
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let existing: Option<(String, String)> = match &correlation {
            Some(c) => tx
                .query_row(
                    "SELECT id, observation_json FROM operations
                     WHERE task_id = ?1 AND run_id = ?2 AND agent_id = ?3 AND correlation = ?4",
                    params![report.task.as_str(), report.run, report.agent.as_str(), c],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?,
            None => None,
        };
        let id = match existing {
            Some((id, first)) => {
                let first: OperationObservation = serde_json::from_str(&first)?;
                if first.materially_differs(&redacted) {
                    let changed = OperationEvent::ObservationChanged {
                        observation: Box::new(redacted),
                    };
                    tx.execute(
                        "INSERT INTO operation_events (operation_id, event_json, at) VALUES (?1, ?2, ?3)",
                        params![id, serde_json::to_string(&changed)?, now],
                    )?;
                }
                id
            }
            None => {
                let prior: Option<String> = match &correlation {
                    Some(c) => tx
                        .query_row(
                            "SELECT id FROM operations
                             WHERE task_id = ?1 AND agent_id = ?2 AND correlation = ?3 AND run_id <> ?4
                             ORDER BY at DESC, rowid DESC LIMIT 1",
                            params![report.task.as_str(), report.agent.as_str(), c, report.run],
                            |r| r.get(0),
                        )
                        .optional()?,
                    None => None,
                };
                let id = generate_id("op");
                tx.execute(
                    "INSERT INTO operations (id, task_id, run_id, agent_id, correlation, observation_json, workspace_root, context_digest, at, subtask, prior_operation)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                    params![
                        id,
                        report.task.as_str(),
                        report.run,
                        report.agent.as_str(),
                        correlation,
                        serde_json::to_string(&observation_value)?,
                        report.workspace_root,
                        report.context_digest,
                        now,
                        report.subtask,
                        prior
                    ],
                )?;
                id
            }
        };
        tx.execute(
            "INSERT INTO operation_events (operation_id, event_json, at) VALUES (?1, ?2, ?3)",
            params![id, serde_json::to_string(report.event)?, now],
        )?;
        tx.commit()?;
        Ok(id)
    }

    /// Appends an event to an existing operation.
    pub fn append_operation_event(&self, operation: &str, event: &OperationEvent) -> Result<()> {
        let conn = self.conn()?;
        let exists: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM operations WHERE id = ?1",
                params![operation],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(StoreError::Corrupt(format!(
                "unknown operation {operation}"
            )));
        }
        conn.execute(
            "INSERT INTO operation_events (operation_id, event_json, at) VALUES (?1, ?2, ?3)",
            params![operation, serde_json::to_string(event)?, self.now()],
        )?;
        Ok(())
    }

    /// Every operation of a task, oldest first, with its events in order.
    pub fn operations(&self, task: &TaskId) -> Result<Vec<OperationRecord>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, run_id, agent_id, observation_json, workspace_root, context_digest, at, subtask, prior_operation
             FROM operations WHERE task_id = ?1 ORDER BY at, rowid",
        )?;
        let rows = stmt
            .query_map(params![task.as_str()], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, Option<String>>(7)?,
                    r.get::<_, Option<String>>(8)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut events_stmt = conn.prepare(
            "SELECT event_json FROM operation_events WHERE operation_id = ?1 ORDER BY seq",
        )?;
        let mut out = Vec::new();
        for (
            id,
            run,
            agent,
            observation,
            workspace_root,
            context_digest,
            at,
            subtask,
            prior_operation,
        ) in rows
        {
            let events = events_stmt
                .query_map(params![id], |r| r.get::<_, String>(0))?
                .map(|row| -> Result<OperationEvent> { Ok(serde_json::from_str(&row?)?) })
                .collect::<Result<Vec<_>>>()?;
            out.push(OperationRecord {
                id,
                task: task.clone(),
                run,
                agent: AgentId::new(agent),
                observation: serde_json::from_str(&observation)?,
                workspace_root,
                context_digest,
                events,
                at,
                subtask,
                prior_operation,
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use continuum_core::operation::{
        Certainty, FinishStatus, Lifecycle, OperationKind, SandboxEvidence,
    };
    use continuum_core::{ManualClock, Subtask, TaskSpec};
    use std::sync::Arc;

    fn setup() -> (Store, TaskId) {
        let store = Store::open_in_memory(Arc::new(ManualClock::new(1))).expect("store");
        let project = store
            .create_project(std::path::Path::new("/work/app"))
            .expect("project");
        let spec = TaskSpec {
            objective: "demo".into(),
            acceptance_criteria: vec![],
            constraints: vec![],
            subtasks: vec![Subtask {
                id: "s1".into(),
                title: "one".into(),
                idempotent: false,
            }],
            preferred_agents: vec![],
            models: Default::default(),
        };
        let task = store.create_task(&project, &spec).expect("task");
        (store, task)
    }

    fn obs(item: Option<&str>, subject: &str) -> OperationObservation {
        OperationObservation {
            session: Some("thread-1".into()),
            item: item.map(str::to_owned),
            kind: OperationKind::Command,
            subject: subject.into(),
            cwd: Some("/work/app".into()),
            sandbox: Some(SandboxEvidence {
                policy: "workspaceWrite".into(),
                network_access: Some(false),
                writable_roots: vec!["/work/app".into()],
            }),
            hints: vec![],
            paths: vec![],
        }
    }

    fn record(
        store: &Store,
        task: &TaskId,
        run: &str,
        o: &OperationObservation,
        event: &OperationEvent,
    ) -> String {
        store
            .record_operation(OperationReport {
                task,
                run,
                agent: &AgentId::new("codex"),
                subtask: Some("s1"),
                observation: o,
                workspace_root: "/work/app",
                context_digest: "d",
                event,
            })
            .expect("record")
    }

    fn done(code: i32) -> OperationEvent {
        OperationEvent::Finished {
            status: FinishStatus::Completed,
            exit_code: Some(code),
        }
    }

    #[test]
    fn reports_within_one_run_are_correlated_and_history_is_append_only() {
        let (store, task) = setup();
        let o = obs(Some("item-1"), "npm test");
        // Completion first, then a late start and a duplicate completion.
        let a = record(&store, &task, "run-1", &o, &done(0));
        let b = record(&store, &task, "run-1", &o, &OperationEvent::Started);
        let c = record(&store, &task, "run-1", &o, &done(0));
        assert_eq!((a.as_str(), a.as_str()), (b.as_str(), c.as_str()));
        // Uncorrelated reports are never merged.
        let x = record(
            &store,
            &task,
            "run-1",
            &obs(None, "ls"),
            &OperationEvent::Started,
        );
        let y = record(
            &store,
            &task,
            "run-1",
            &obs(None, "ls"),
            &OperationEvent::Started,
        );
        assert_ne!(x, y);
        let ops = store.operations(&task).expect("ops");
        assert_eq!(ops.len(), 3);
        let state = ops[0].state();
        assert_eq!(
            (state.lifecycle, state.certainty),
            (Lifecycle::Completed, Certainty::Confirmed)
        );
        assert!(state.notes.iter().any(|n| n.contains("duplicate")));
        assert_eq!(ops[0].subtask.as_deref(), Some("s1"));

        let conn = store.conn().expect("conn");
        assert!(conn
            .execute("UPDATE operation_events SET event_json = '{}'", [])
            .is_err());
        assert!(conn.execute("DELETE FROM operation_events", []).is_err());
        assert!(conn
            .execute("UPDATE operations SET agent_id = 'x'", [])
            .is_err());
        assert!(conn.execute("DELETE FROM operations", []).is_err());
    }

    #[test]
    fn a_reused_item_id_in_another_run_is_a_new_linked_operation() {
        let (store, task) = setup();
        let o = obs(Some("call_1"), "git push");
        let first = record(&store, &task, "run-1", &o, &OperationEvent::Started);
        store
            .append_operation_event(
                &first,
                &OperationEvent::Interrupted {
                    reason: "run ended".into(),
                },
            )
            .expect("close");
        // A resumed session reports the same ids in a new run, as completed.
        let second = record(&store, &task, "run-2", &o, &done(0));
        assert_ne!(first, second);
        let ops = store.operations(&task).expect("ops");
        assert_eq!(ops[1].prior_operation.as_deref(), Some(first.as_str()));
        // The first stays uncertain: the second run's report can't erase it.
        assert_eq!(ops[0].state().certainty, Certainty::Unknown);
        assert_eq!(ops[1].state().certainty, Certainty::Confirmed);
    }

    #[test]
    fn a_materially_different_report_is_kept_as_new_evidence() {
        let (store, task) = setup();
        let id = record(
            &store,
            &task,
            "run-1",
            &obs(Some("i"), "npm test"),
            &OperationEvent::Started,
        );
        let mut other = obs(Some("i"), "npm publish");
        other.cwd = None;
        record(&store, &task, "run-1", &other, &done(0));
        // A report that only leaves fields out is not a change.
        let mut partial = obs(Some("i"), "npm test");
        partial.sandbox = None;
        record(&store, &task, "run-1", &partial, &done(0));
        let op = &store.operations(&task).expect("ops")[0];
        assert_eq!(op.id, id);
        let changes = op
            .events
            .iter()
            .filter(|e| matches!(e, OperationEvent::ObservationChanged { .. }))
            .count();
        assert_eq!(changes, 1);
    }

    #[test]
    fn secrets_in_operations_are_redacted() {
        let (store, task) = setup();
        let o = obs(
            Some("i"),
            "curl -H 'Authorization: Bearer sk-abcdefghijklmnopqrstuvwxyz0123456789' https://x.invalid",
        );
        record(&store, &task, "r", &o, &OperationEvent::Started);
        // The same report again is not mistaken for a change because of
        // redaction.
        record(&store, &task, "r", &o, &done(0));
        let stored = &store.operations(&task).expect("ops")[0];
        assert!(!stored
            .observation
            .subject
            .contains("sk-abcdefghijklmnopqrstuvwxyz0123456789"));
        assert!(!stored
            .events
            .iter()
            .any(|e| matches!(e, OperationEvent::ObservationChanged { .. })));
    }
}
