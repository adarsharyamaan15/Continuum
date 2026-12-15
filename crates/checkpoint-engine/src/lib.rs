//! Portable execution checkpoints (schema v1).
//!
//! A checkpoint is assembled by the orchestrator from the append-only event
//! log and the workspace on disk. It never contains a provider's private
//! conversation history or hidden reasoning, and it does not depend on the
//! outgoing agent writing a summary: if an agent dies mid-task, the
//! checkpoint can still be built from what Continuum observed.
//!
//! See `docs/CHECKPOINT_PROTOCOL.md` for the field-by-field specification.

use continuum_core::operation::OperationSummary;
use continuum_core::{
    AcceptanceCriterion, ActionClass, AgentEvent, AgentId, ApprovalId, ApprovalRequest,
    CheckpointId, ContextPackage, Decision, GrantScope, Millis, ProjectId, StopReason, Subtask,
    SubtaskId, TaskId, TaskSpec, TaskState,
};
use continuum_workspace::{GitState, Workspace};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

pub const CHECKPOINT_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CheckpointReason {
    /// Written while the outgoing agent is still finishing its current unit.
    ProactiveHandoffPreliminary {
        trigger: String,
    },
    /// Final checkpoint of a proactive handoff, after the agent stopped.
    ProactiveHandoff {
        trigger: String,
    },
    /// The agent stopped without warning (limit hit, crash, forced stop).
    ReactiveFailover {
        cause: String,
    },
    /// The application restarted while the task was in flight.
    CrashRecovery {
        previous_state: TaskState,
    },
    NoEligibleAgent {
        detail: String,
    },
    Blocked {
        reason: String,
    },
    Cancellation,
    Completion,
    /// Built to brief an incoming agent; not persisted.
    ContextSnapshot,
}

impl CheckpointReason {
    pub fn label(&self) -> &'static str {
        match self {
            CheckpointReason::ProactiveHandoffPreliminary { .. } => "proactive_handoff_preliminary",
            CheckpointReason::ProactiveHandoff { .. } => "proactive_handoff",
            CheckpointReason::ReactiveFailover { .. } => "reactive_failover",
            CheckpointReason::CrashRecovery { .. } => "crash_recovery",
            CheckpointReason::NoEligibleAgent { .. } => "no_eligible_agent",
            CheckpointReason::Blocked { .. } => "blocked",
            CheckpointReason::Cancellation => "cancellation",
            CheckpointReason::Completion => "completion",
            CheckpointReason::ContextSnapshot => "context_snapshot",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompletedSubtask {
    pub id: SubtaskId,
    pub title: String,
    pub agent: Option<AgentId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRecord {
    pub path: String,
    /// Hash of the last write Continuum observed.
    pub sha256: String,
    pub last_writer: Option<AgentId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandRecord {
    pub agent: Option<AgentId>,
    pub program: String,
    pub args: Vec<String>,
    pub exit_code: i32,
    pub output_excerpt: String,
    pub external_side_effect: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestRecord {
    pub agent: Option<AgentId>,
    pub suite: String,
    pub passed: u32,
    pub failed: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionGrant {
    pub request_id: ApprovalId,
    pub action: ActionClass,
    pub decision: Decision,
    pub scope: GrantScope,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub schema_version: u32,
    pub checkpoint_id: CheckpointId,
    pub created_at: Millis,
    pub project_id: ProjectId,
    pub task_id: TaskId,
    pub objective: String,
    pub acceptance_criteria: Vec<AcceptanceCriterion>,
    pub constraints: Vec<String>,
    pub status: TaskState,
    pub reason: CheckpointReason,
    pub completed_subtasks: Vec<CompletedSubtask>,
    pub pending_subtasks: Vec<Subtask>,
    /// Started but not completed when the agent stopped.
    pub interrupted_subtask: Option<SubtaskId>,
    pub decisions: Vec<String>,
    pub files: Vec<FileRecord>,
    pub workspace: GitState,
    pub commands: Vec<CommandRecord>,
    pub tests: Vec<TestRecord>,
    pub known_errors: Vec<String>,
    pub unresolved_problems: Vec<String>,
    pub pending_approvals: Vec<ApprovalRequest>,
    pub permission_grants: Vec<PermissionGrant>,
    pub previous_agent: Option<AgentId>,
    pub recommended_next_action: String,
    /// Highest event sequence number reflected in this checkpoint.
    pub last_event_seq: i64,
    /// True if any input came from a mock agent or mock telemetry.
    pub contains_simulated_data: bool,
    /// Operations recorded in the ledger, with their derived state. Those
    /// with `needs_decision` must be reviewed before work resumes.
    ///
    /// Added after schema version 1 was in use, without a version bump: it is
    /// optional when reading (older checkpoints have none) and omitted when
    /// empty, so an older checkpoint re-serializes to identical bytes and
    /// keeps its digest.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub operations: Vec<OperationSummary>,
}

/// An agent event as recorded in the event store.
#[derive(Clone, Debug)]
pub struct ObservedEvent {
    pub seq: i64,
    pub agent: Option<AgentId>,
    pub simulated: bool,
    pub event: AgentEvent,
}

pub struct BuildInput<'a> {
    pub checkpoint_id: CheckpointId,
    pub project_id: ProjectId,
    pub task_id: TaskId,
    pub spec: &'a TaskSpec,
    pub status: TaskState,
    pub reason: CheckpointReason,
    pub events: &'a [ObservedEvent],
    pub grants: Vec<PermissionGrant>,
    /// Approval requests that were answered (by the user or by a grant).
    pub resolved_approvals: HashSet<ApprovalId>,
    pub workspace: &'a Workspace,
    pub previous_agent: Option<AgentId>,
    pub now: Millis,
    /// Operation ledger summaries (ADR 0007), oldest first.
    pub operations: Vec<OperationSummary>,
}

/// Builds a checkpoint purely from observed facts.
pub fn build(input: BuildInput<'_>) -> Checkpoint {
    let mut completed: Vec<CompletedSubtask> = Vec::new();
    let mut completed_ids: HashSet<SubtaskId> = HashSet::new();
    let mut started: Option<SubtaskId> = None;
    let mut files: BTreeMap<String, FileRecord> = BTreeMap::new();
    let mut commands = Vec::new();
    let mut tests = Vec::new();
    let mut decisions = Vec::new();
    let mut known_errors = Vec::new();
    let mut requested: Vec<ApprovalRequest> = Vec::new();
    let mut last_seq = 0;
    let mut simulated = false;

    for observed in input.events {
        last_seq = last_seq.max(observed.seq);
        simulated |= observed.simulated;
        let agent = observed.agent.clone();
        match &observed.event {
            AgentEvent::SubtaskStarted { subtask } => started = Some(subtask.clone()),
            AgentEvent::SubtaskCompleted { subtask } => {
                if completed_ids.insert(subtask.clone()) {
                    let title = input
                        .spec
                        .subtask(subtask)
                        .map(|s| s.title.clone())
                        .unwrap_or_default();
                    completed.push(CompletedSubtask {
                        id: subtask.clone(),
                        title,
                        agent,
                    });
                }
                if started.as_ref() == Some(subtask) {
                    started = None;
                }
            }
            AgentEvent::FileWritten { path, sha256 } => {
                files.insert(
                    path.clone(),
                    FileRecord {
                        path: path.clone(),
                        sha256: sha256.clone(),
                        last_writer: agent,
                    },
                );
            }
            AgentEvent::FileDeleted { path } => {
                files.remove(path);
            }
            AgentEvent::CommandExecuted {
                program,
                args,
                exit_code,
                output_excerpt,
                external_side_effect,
            } => commands.push(CommandRecord {
                agent,
                program: program.clone(),
                args: args.clone(),
                exit_code: *exit_code,
                output_excerpt: output_excerpt.clone(),
                external_side_effect: *external_side_effect,
            }),
            AgentEvent::TestResult {
                suite,
                passed,
                failed,
            } => tests.push(TestRecord {
                agent,
                suite: suite.clone(),
                passed: *passed,
                failed: *failed,
            }),
            AgentEvent::DecisionRecorded { summary } => decisions.push(summary.clone()),
            AgentEvent::ErrorObserved { message } => known_errors.push(message.clone()),
            AgentEvent::ApprovalRequested { request } => requested.push((**request).clone()),
            AgentEvent::Stopped {
                reason: StopReason::Crashed { message },
            } => known_errors.push(format!("agent crashed: {message}")),
            AgentEvent::Stopped { .. }
            | AgentEvent::Message { .. }
            | AgentEvent::Quota { .. }
            | AgentEvent::ProcessStarted { .. }
            // Folded by the operation ledger, which supplies `operations`.
            | AgentEvent::Operation { .. } => {}
        }
    }

    let pending: Vec<Subtask> = input
        .spec
        .subtasks
        .iter()
        .filter(|s| !completed_ids.contains(&s.id))
        .cloned()
        .collect();

    let mut unresolved = Vec::new();
    if let Some(id) = &started {
        // An unknown subtask is never assumed safe to repeat.
        let idempotent = input.spec.subtask(id).is_some_and(|s| s.idempotent);
        unresolved.push(if idempotent {
            format!("subtask `{id}` was interrupted before completion; partial changes may exist")
        } else {
            format!(
                "non-idempotent subtask `{id}` was interrupted; retrying requires user approval"
            )
        });
    }
    let failing_tests: Vec<String> = tests
        .iter()
        .filter(|t| t.failed > 0)
        .map(|t| format!("test suite `{}` reported {} failures", t.suite, t.failed))
        .collect();
    unresolved.extend(failing_tests);
    let undecided: Vec<&OperationSummary> = input
        .operations
        .iter()
        .filter(|o| o.needs_decision)
        .collect();
    for op in &undecided {
        unresolved.push(format!(
            "`{}` ({}): outcome {}; it may have had effects. Verify before continuing; do not repeat it blindly",
            op.subject,
            op.agent,
            op.certainty_label()
        ));
    }

    let pending_approvals: Vec<ApprovalRequest> = requested
        .into_iter()
        .filter(|r| !input.resolved_approvals.contains(&r.id))
        .collect();

    let recommended_next_action = match (&started, pending.first()) {
        _ if !undecided.is_empty() => format!(
            "Check the outcome of {} operation(s) with an uncertain result before doing anything else",
            undecided.len()
        ),
        (Some(id), _) => {
            let title = input
                .spec
                .subtask(id)
                .map(|s| s.title.as_str())
                .unwrap_or("");
            format!("Inspect partial changes, then redo interrupted subtask `{id}`: {title}")
        }
        (None, Some(next)) => format!("Start subtask `{}`: {}", next.id, next.title),
        (None, None) => "Verify the acceptance criteria".into(),
    };

    Checkpoint {
        schema_version: CHECKPOINT_SCHEMA_VERSION,
        checkpoint_id: input.checkpoint_id,
        created_at: input.now,
        project_id: input.project_id,
        task_id: input.task_id,
        objective: input.spec.objective.clone(),
        acceptance_criteria: input.spec.acceptance_criteria.clone(),
        constraints: input.spec.constraints.clone(),
        status: input.status,
        reason: input.reason,
        completed_subtasks: completed,
        pending_subtasks: pending,
        interrupted_subtask: started,
        decisions,
        files: files.into_values().collect(),
        workspace: input.workspace.git_state(),
        commands,
        tests,
        known_errors,
        unresolved_problems: unresolved,
        pending_approvals,
        permission_grants: input.grants,
        previous_agent: input.previous_agent,
        recommended_next_action,
        last_event_seq: last_seq,
        contains_simulated_data: simulated,
        operations: input.operations,
    }
}

/// SHA-256 over the canonical JSON encoding (struct fields serialize in a
/// fixed order).
pub fn digest(checkpoint: &Checkpoint) -> String {
    let bytes = serde_json::to_vec(checkpoint).unwrap_or_default();
    continuum_workspace::sha256_hex(&bytes)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationIssue {
    pub severity: Severity,
    pub code: String,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationReport {
    pub issues: Vec<ValidationIssue>,
}

impl ValidationReport {
    pub fn is_valid(&self) -> bool {
        !self.issues.iter().any(|i| i.severity == Severity::Error)
    }

    /// Report for a preliminary checkpoint written while the agent still runs.
    /// It is never treated as valid for resumption.
    pub fn preliminary() -> Self {
        Self {
            issues: vec![ValidationIssue {
                severity: Severity::Error,
                code: "preliminary".into(),
                message: "outgoing agent still running; checkpoint not reconciled".into(),
            }],
        }
    }

    pub fn errors(&self) -> impl Iterator<Item = &ValidationIssue> {
        self.issues.iter().filter(|i| i.severity == Severity::Error)
    }

    fn push(&mut self, severity: Severity, code: &str, message: String) {
        self.issues.push(ValidationIssue {
            severity,
            code: code.into(),
            message,
        });
    }
}

/// Checks a checkpoint against the task and the workspace on disk.
pub fn validate(
    checkpoint: &Checkpoint,
    spec: &TaskSpec,
    workspace: &Workspace,
) -> ValidationReport {
    let mut report = ValidationReport::default();

    if checkpoint.schema_version != CHECKPOINT_SCHEMA_VERSION {
        report.push(
            Severity::Error,
            "unsupported_schema",
            format!(
                "schema version {} is not supported",
                checkpoint.schema_version
            ),
        );
    }

    let known: HashSet<&SubtaskId> = spec.subtasks.iter().map(|s| &s.id).collect();
    let completed: HashSet<&SubtaskId> = checkpoint
        .completed_subtasks
        .iter()
        .map(|s| &s.id)
        .collect();
    for c in &checkpoint.completed_subtasks {
        if !known.contains(&c.id) {
            report.push(
                Severity::Error,
                "unknown_subtask",
                format!("completed subtask `{}` is not part of the task", c.id),
            );
        }
    }
    for p in &checkpoint.pending_subtasks {
        if completed.contains(&p.id) {
            report.push(
                Severity::Error,
                "subtask_both_completed_and_pending",
                format!("subtask `{}` is listed as both completed and pending", p.id),
            );
        }
    }

    match workspace.holder() {
        Ok(Some(holder)) => report.push(
            Severity::Error,
            "workspace_still_owned",
            format!("{holder} still owns the workspace; outgoing agent not confirmed stopped"),
        ),
        Ok(None) => {}
        Err(e) => report.push(Severity::Error, "workspace_error", e.to_string()),
    }

    for file in &checkpoint.files {
        match workspace.hash_file(&file.path) {
            Ok(Some(actual)) if actual == file.sha256 => {}
            Ok(Some(actual)) => report.push(
                Severity::Error,
                "unobserved_modification",
                format!(
                    "`{}` changed outside observed events (expected {}, found {})",
                    file.path,
                    short(&file.sha256),
                    short(&actual)
                ),
            ),
            Ok(None) => report.push(
                Severity::Error,
                "file_missing",
                format!("`{}` was written but no longer exists", file.path),
            ),
            Err(e) => report.push(
                Severity::Error,
                "file_unreadable",
                format!("`{}`: {e}", file.path),
            ),
        }
    }

    if let GitState::Repository { changed_paths, .. } = &checkpoint.workspace {
        let observed: HashSet<&str> = checkpoint.files.iter().map(|f| f.path.as_str()).collect();
        for path in changed_paths {
            if !observed.contains(path.as_str()) {
                report.push(
                    Severity::Warning,
                    "untracked_change",
                    format!("`{path}` differs from Git HEAD but no agent write was observed"),
                );
            }
        }
    }

    report
}

/// Derives the context package for the incoming agent.
pub fn context_package(checkpoint: &Checkpoint) -> ContextPackage {
    ContextPackage {
        task_id: checkpoint.task_id.clone(),
        objective: checkpoint.objective.clone(),
        acceptance_criteria: checkpoint.acceptance_criteria.clone(),
        constraints: checkpoint.constraints.clone(),
        completed_subtasks: checkpoint
            .completed_subtasks
            .iter()
            .map(|c| (c.id.clone(), c.title.clone()))
            .collect(),
        pending_subtasks: checkpoint.pending_subtasks.clone(),
        interrupted_subtask: checkpoint.interrupted_subtask.clone(),
        decisions: checkpoint.decisions.clone(),
        modified_files: checkpoint
            .files
            .iter()
            .map(|f| (f.path.clone(), Some(f.sha256.clone())))
            .collect(),
        known_errors: checkpoint.known_errors.clone(),
        unresolved_problems: checkpoint.unresolved_problems.clone(),
        permission_grants: checkpoint
            .permission_grants
            .iter()
            .filter(|g| g.scope == GrantScope::Task)
            .map(|g| (g.action.clone(), g.decision))
            .collect(),
        previous_agent: checkpoint.previous_agent.clone(),
        recommended_next_action: checkpoint.recommended_next_action.clone(),
        project_memory: Vec::new(),
        operations: checkpoint.operations.clone(),
    }
}

fn short(hash: &str) -> &str {
    hash.get(..12).unwrap_or(hash)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn spec() -> TaskSpec {
        TaskSpec {
            objective: "obj".into(),
            acceptance_criteria: vec![],
            constraints: vec!["no new deps".into()],
            subtasks: ["s1", "s2", "s3"]
                .iter()
                .map(|id| Subtask {
                    id: (*id).into(),
                    title: format!("do {id}"),
                    idempotent: true,
                })
                .collect(),
            preferred_agents: vec![],
            models: Default::default(),
        }
    }

    fn ev(seq: i64, event: AgentEvent) -> ObservedEvent {
        ObservedEvent {
            seq,
            agent: Some("mock-claude".into()),
            simulated: true,
            event,
        }
    }

    fn input<'a>(
        spec: &'a TaskSpec,
        events: &'a [ObservedEvent],
        ws: &'a Workspace,
    ) -> BuildInput<'a> {
        BuildInput {
            checkpoint_id: "cp".into(),
            project_id: "p".into(),
            task_id: "t".into(),
            spec,
            status: TaskState::Checkpointing,
            reason: CheckpointReason::Cancellation,
            events,
            grants: vec![],
            resolved_approvals: HashSet::new(),
            workspace: ws,
            previous_agent: Some("mock-claude".into()),
            now: 1,
            operations: Vec::new(),
        }
    }

    fn setup() -> (tempfile::TempDir, Arc<Workspace>, String) {
        let dir = tempfile::tempdir().expect("tmp");
        let ws = Workspace::open(dir.path()).expect("ws");
        let w = ws.writer(ws.acquire(&"mock-claude".into()).expect("lease"));
        let sha = w.write("a.txt", b"hello").expect("write");
        ws.revoke().expect("revoke");
        (dir, ws, sha)
    }

    #[test]
    fn builds_progress_from_events_only() {
        let (_d, ws, sha) = setup();
        let spec = spec();
        let events = vec![
            ev(
                1,
                AgentEvent::SubtaskStarted {
                    subtask: "s1".into(),
                },
            ),
            ev(
                2,
                AgentEvent::FileWritten {
                    path: "a.txt".into(),
                    sha256: sha,
                },
            ),
            ev(
                3,
                AgentEvent::SubtaskCompleted {
                    subtask: "s1".into(),
                },
            ),
            ev(
                4,
                AgentEvent::SubtaskStarted {
                    subtask: "s2".into(),
                },
            ),
        ];
        let cp = build(input(&spec, &events, &ws));
        assert_eq!(cp.completed_subtasks.len(), 1);
        assert_eq!(
            cp.pending_subtasks
                .iter()
                .map(|s| s.id.as_str())
                .collect::<Vec<_>>(),
            vec!["s2", "s3"]
        );
        assert_eq!(cp.interrupted_subtask, Some("s2".into()));
        assert!(cp.recommended_next_action.contains("s2"));
        assert!(cp.contains_simulated_data);
        assert!(validate(&cp, &spec, &ws).is_valid());
    }

    #[test]
    fn detects_unobserved_modification() {
        let (dir, ws, sha) = setup();
        let spec = spec();
        let events = vec![ev(
            1,
            AgentEvent::FileWritten {
                path: "a.txt".into(),
                sha256: sha,
            },
        )];
        std::fs::write(dir.path().join("a.txt"), b"tampered").expect("tamper");
        let cp = build(input(&spec, &events, &ws));
        let report = validate(&cp, &spec, &ws);
        assert!(!report.is_valid());
        assert!(report.errors().any(|i| i.code == "unobserved_modification"));
    }

    #[test]
    fn rejects_checkpoint_while_workspace_owned() {
        let (_d, ws, _sha) = setup();
        let spec = spec();
        ws.acquire(&"mock-codex".into()).expect("lease");
        let cp = build(input(&spec, &[], &ws));
        assert!(validate(&cp, &spec, &ws)
            .errors()
            .any(|i| i.code == "workspace_still_owned"));
    }

    #[test]
    fn digest_is_stable() {
        let (_d, ws, _sha) = setup();
        let spec = spec();
        let cp = build(input(&spec, &[], &ws));
        assert_eq!(digest(&cp), digest(&cp.clone()));
        let json = serde_json::to_string(&cp).expect("json");
        let back: Checkpoint = serde_json::from_str(&json).expect("parse");
        assert_eq!(back, cp);
    }

    #[test]
    fn checkpoints_written_before_the_operations_field_still_load_and_keep_their_digest() {
        let (_dir, ws, _) = setup();
        let spec = spec();
        let events = vec![ev(
            1,
            AgentEvent::SubtaskStarted {
                subtask: "s1".into(),
            },
        )];
        let cp = build(input(&spec, &events, &ws));
        assert!(cp.operations.is_empty());
        // An older version wrote the same fields in the same order, without
        // `operations`; with no operations the current form is identical.
        let old_bytes = serde_json::to_vec(&cp).expect("bytes");
        assert!(!String::from_utf8_lossy(&old_bytes).contains("\"operations\""));
        let loaded: Checkpoint = serde_json::from_slice(&old_bytes).expect("old checkpoint loads");
        assert!(loaded.operations.is_empty());
        assert_eq!(
            serde_json::to_vec(&loaded).expect("bytes"),
            old_bytes,
            "identical bytes"
        );
        assert_eq!(digest(&loaded), continuum_workspace::sha256_hex(&old_bytes));
        assert!(context_package(&loaded).operations.is_empty());
        // Summaries written before `subtask` / `redo_pending` existed load too.
        let summary: continuum_core::operation::OperationSummary = serde_json::from_value(serde_json::json!({
            "id": "op_1", "agent": "codex", "kind": "command", "subject": "ls",
            "lifecycle": "completed", "authorization": "not_requested", "certainty": "confirmed",
            "scope": "workspace", "evidence": [], "notes": [], "needs_decision": false
        }))
        .expect("older summary loads");
        assert!(!summary.redo_pending && summary.subtask.is_none());
    }
}
