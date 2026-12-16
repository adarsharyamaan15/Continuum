//! Task lifecycle, handoff and recovery.

use crate::permissions;
use crate::resolver::ApprovalResolver;
use continuum_agents::process::workspace_quiet;
use continuum_agents::{AgentAdapter, AgentRegistry, AgentRun, Availability, ExecutionRequest};
use continuum_checkpoint::{
    self as checkpoint, BuildInput, Checkpoint, CheckpointReason, ObservedEvent, ValidationReport,
};
use continuum_core::operation::{
    needs_resolution, OperationEvent, OperationObservation, OperationSummary,
};
use continuum_core::{
    generate_id, AcceptanceCriterion, ActionClass, AgentEvent, AgentId, ApprovalContext,
    ApprovalId, ApprovalRequest, CheckpointId, Clock, ContextPackage, ControlSignal, Decision,
    ExecutionSafety, GrantScope, MemoryNote, ProjectId, QuotaSignal, StopReason, Subtask,
    SubtaskId, TaskId, TaskSpec, TaskState, TelemetrySource,
};
use continuum_quota::{QuotaAssessment, QuotaConfig, QuotaEngine};
use continuum_storage::{
    EventSource, OperationRecord, OperationReport, Store, StoreError, TaskRecord,
};
use continuum_supervisor::{reap_orphaned_group, ProcessIdentity, TerminationPolicy};
use continuum_workspace::{Workspace, WorkspaceError};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{broadcast, watch};
use tokio::time::Instant;

#[derive(Clone, Debug)]
pub struct OrchestratorConfig {
    pub quota: QuotaConfig,
    /// Upper bound on agent switches per task. Prevents infinite switching.
    pub max_handoffs_per_task: u32,
    /// How long an agent gets to reach a safe boundary after a graceful-stop
    /// request before it is terminated.
    pub stop_timeout: Duration,
    pub cancel_timeout: Duration,
    /// How long an adapter gets, after its run ends, to shut down every
    /// process it started and verify the workspace is quiet. If it doesn't
    /// confirm in time, the execution is treated as unsafe.
    pub termination_timeout: Duration,
}

impl Default for OrchestratorConfig {
    fn default() -> Self {
        Self {
            quota: QuotaConfig::default(),
            max_handoffs_per_task: 4,
            stop_timeout: Duration::from_secs(30),
            cancel_timeout: Duration::from_secs(10),
            termination_timeout: Duration::from_secs(45),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum OrchestratorError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Workspace(#[from] WorkspaceError),
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("task {0} is already being executed")]
    AlreadyRunning(TaskId),
    #[error("invalid task: {0}")]
    InvalidTask(String),
    #[error("internal lock poisoned")]
    Poisoned,
}

pub type Result<T> = std::result::Result<T, OrchestratorError>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskOutcome {
    Completed,
    Paused { reason: String },
    Failed { reason: String },
    Cancelled,
}

/// Live notifications for a UI or a log. Everything here is also persisted.
#[derive(Clone, Debug)]
pub enum OrchestratorEvent {
    StateChanged {
        task: TaskId,
        from: TaskState,
        to: TaskState,
        reason: String,
    },
    Agent {
        task: TaskId,
        agent: AgentId,
        simulated: bool,
        event: AgentEvent,
    },
    System {
        task: TaskId,
        kind: String,
        detail: Value,
    },
    CheckpointSaved {
        task: TaskId,
        checkpoint: CheckpointId,
        reason: String,
        valid: bool,
    },
}

enum Supervision {
    Completed,
    GracefulStop { trigger: String },
    Interrupted { cause: String, exclude: bool },
    Cancelled,
    Blocked { reason: String },
}

#[derive(Serialize)]
struct CandidateReport {
    agent: AgentId,
    verdict: String,
}

struct Selection {
    chosen: Option<Arc<dyn AgentAdapter>>,
    report: Vec<CandidateReport>,
}

impl Selection {
    fn summary(&self) -> String {
        self.report
            .iter()
            .map(|c| format!("{}: {}", c.agent, c.verdict))
            .collect::<Vec<_>>()
            .join("; ")
    }
}

struct RunnerClaim {
    store: Arc<Store>,
    task: TaskId,
    runner: String,
}

impl Drop for RunnerClaim {
    fn drop(&mut self) {
        let _ = self.store.release_runner(&self.task, &self.runner);
    }
}

pub struct Orchestrator {
    instance_id: String,
    store: Arc<Store>,
    registry: AgentRegistry,
    clock: Arc<dyn Clock>,
    resolver: Arc<dyn ApprovalResolver>,
    config: OrchestratorConfig,
    quota: Mutex<QuotaEngine>,
    workspaces: Mutex<HashMap<ProjectId, Arc<Workspace>>>,
    cancels: Mutex<HashMap<TaskId, watch::Sender<bool>>>,
    bus: broadcast::Sender<OrchestratorEvent>,
}

impl Orchestrator {
    pub fn new(
        store: Arc<Store>,
        registry: AgentRegistry,
        clock: Arc<dyn Clock>,
        resolver: Arc<dyn ApprovalResolver>,
        config: OrchestratorConfig,
    ) -> Result<Self> {
        // Rebuild quota knowledge from persisted signals so a restart does not
        // forget that an agent is out of allowance.
        let mut quota = QuotaEngine::new(config.quota.clone());
        for record in store.quota_signals()? {
            if let Ok(signal) = serde_json::from_value::<QuotaSignal>(record.signal) {
                quota.observe(&record.agent, &signal);
            }
        }
        let (bus, _) = broadcast::channel(4096);
        Ok(Self {
            instance_id: generate_id("runner"),
            store,
            registry,
            clock,
            resolver,
            config,
            quota: Mutex::new(quota),
            workspaces: Mutex::new(HashMap::new()),
            cancels: Mutex::new(HashMap::new()),
            bus,
        })
    }

    pub fn store(&self) -> &Arc<Store> {
        &self.store
    }

    pub fn subscribe(&self) -> broadcast::Receiver<OrchestratorEvent> {
        self.bus.subscribe()
    }

    pub fn quota_assessment(&self, agent: &AgentId) -> QuotaAssessment {
        let now = self.clock.now_ms();
        self.quota
            .lock()
            .map(|q| q.assess(agent, now))
            .unwrap_or(QuotaAssessment::Unknown)
    }

    pub fn create_project(&self, root: &Path) -> Result<ProjectId> {
        let root = root.canonicalize().map_err(WorkspaceError::from)?;
        if !root.is_dir() {
            return Err(WorkspaceError::NotADirectory(root.display().to_string()).into());
        }
        Ok(self.store.create_project(&root)?)
    }

    pub fn submit_task(&self, project: &ProjectId, spec: &TaskSpec) -> Result<TaskId> {
        spec.validate().map_err(OrchestratorError::InvalidTask)?;
        self.store.project_root(project)?;
        Ok(self.store.create_task(project, spec)?)
    }

    /// Requests cancellation. A running task stops at the agent's next
    /// opportunity; an idle task is cancelled immediately.
    pub fn cancel(&self, task_id: &TaskId) -> Result<bool> {
        if let Some(tx) = self
            .cancels
            .lock()
            .map_err(|_| OrchestratorError::Poisoned)?
            .get(task_id)
        {
            let _ = tx.send(true);
            return Ok(true);
        }
        let mut state = self.store.task(task_id)?.state;
        if state.can_transition_to(TaskState::Cancelled) {
            self.advance(
                task_id,
                &mut state,
                TaskState::Cancelled,
                "cancelled by user",
            )?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Call once at startup. Any task left in an in-flight state belonged to a
    /// process that no longer exists: mark it interrupted so `run_task` can
    /// recover it from the event log and the workspace.
    pub async fn recover_after_restart(&self) -> Result<Vec<TaskId>> {
        let cleared = self.store.clear_foreign_runner_claims(&self.instance_id)?;
        let in_flight: Vec<TaskState> = TaskState::ALL
            .into_iter()
            .filter(|s| s.is_in_flight())
            .collect();
        for id in self.store.tasks_in_states(&in_flight)? {
            let mut state = self.store.task(&id)?.state;
            let previous = state;
            self.advance(
                &id,
                &mut state,
                TaskState::Interrupted,
                format!("application restarted while task was {previous}"),
            )?;
            self.system_event(
                &id,
                "restart_detected",
                json!({ "previous_state": previous, "stale_runner_claims_cleared": cleared }),
            )?;
            self.close_open_operations(
                &id,
                None,
                "the app restarted before the provider reported this operation finished",
            )?;
        }
        // Agent processes from before the crash may still be running. Find
        // and stop them now rather than waiting for the user to resume.
        let interrupted = self.store.tasks_in_states(&[TaskState::Interrupted])?;
        let mut seen_projects = HashSet::new();
        for id in &interrupted {
            let task = self.store.task(id)?;
            if !seen_projects.insert(task.project_id.clone()) {
                continue;
            }
            let ws = self.workspace_for(&task)?;
            if let ExecutionSafety::Unsafe { reason } =
                self.ensure_environment_safe(&task, &ws).await?
            {
                ws.quarantine(&reason)?;
                self.system_event(id, "execution_unsafe", json!({ "reason": reason }))?;
            }
        }
        Ok(interrupted)
    }

    /// Re-verifies that no process recorded for this project is still
    /// running (stopping any that are) and, if anything was in doubt, that
    /// the workspace is quiet. Clears a quarantine only when safe.
    async fn ensure_environment_safe(
        &self,
        task: &TaskRecord,
        ws: &Arc<Workspace>,
    ) -> Result<ExecutionSafety> {
        let mut verdict = ExecutionSafety::Safe;
        let mut checked = Vec::new();
        for other in self.store.tasks_for_project(&task.project_id)? {
            // Never touch processes of a run that is live right now.
            if other.id != task.id && other.runner.is_some() {
                continue;
            }
            let events = self.store.events(&other.id)?;
            let released_up_to = events
                .iter()
                .filter(|e| e.source == EventSource::System && e.kind == "execution_released")
                .map(|e| e.seq)
                .max()
                .unwrap_or(0);
            let mut unresolved = false;
            for e in events
                .iter()
                .filter(|e| e.kind == "process_started" && e.seq > released_up_to)
            {
                let identity: ProcessIdentity = match serde_json::from_value(e.payload.clone()) {
                    Ok(identity) => identity,
                    Err(_) => {
                        verdict = verdict.and(ExecutionSafety::Unsafe {
                            reason: "an agent process record could not be read".into(),
                        });
                        continue;
                    }
                };
                unresolved = true;
                verdict =
                    verdict.and(reap_orphaned_group(&identity, TerminationPolicy::default()).await);
            }
            if unresolved {
                checked.push(other.id.clone());
            }
        }
        let quarantined = ws.quarantined()?.is_some();
        if quarantined || !checked.is_empty() {
            verdict = verdict.and(workspace_quiet(ws.root()).await);
        }
        if verdict.is_safe() && (quarantined || !checked.is_empty()) {
            for id in &checked {
                self.system_event(
                    id,
                    "execution_released",
                    json!({ "how": "re-verified before starting" }),
                )?;
            }
            ws.clear_quarantine()?;
        }
        Ok(verdict)
    }

    /// Pauses a task because its execution environment is not confirmed
    /// safe. All progress is kept; the user can resume after checking.
    fn halt_unsafe(
        &self,
        task_id: &TaskId,
        state: &mut TaskState,
        reason: &str,
    ) -> Result<TaskOutcome> {
        let message = format!(
            "Stopped for safety: {reason}. Make sure no agent is still working in this folder, then resume."
        );
        self.system_event(task_id, "execution_unsafe", json!({ "reason": reason }))?;
        loop {
            let next = match *state {
                TaskState::Queued => TaskState::Preparing,
                TaskState::Interrupted => TaskState::Recovering,
                TaskState::Running
                | TaskState::HandoffPreparing
                | TaskState::AwaitingApproval
                | TaskState::Verifying => TaskState::Interrupted,
                TaskState::Preparing
                | TaskState::Resuming
                | TaskState::Checkpointing
                | TaskState::Recovering => TaskState::Paused,
                TaskState::Paused
                | TaskState::Completed
                | TaskState::Failed
                | TaskState::Cancelled => break,
            };
            self.advance(task_id, state, next, message.clone())?;
        }
        Ok(TaskOutcome::Paused { reason: message })
    }

    /// Executes a task until it completes, fails, pauses or is cancelled.
    /// Safe to call again on a paused or interrupted task: it resumes from
    /// the recorded state and never repeats completed subtasks.
    pub async fn run_task(&self, task_id: &TaskId) -> Result<TaskOutcome> {
        if !self.store.claim_runner(task_id, &self.instance_id)? {
            return Err(OrchestratorError::AlreadyRunning(task_id.clone()));
        }
        let _claim = RunnerClaim {
            store: Arc::clone(&self.store),
            task: task_id.clone(),
            runner: self.instance_id.clone(),
        };
        let (tx, rx) = watch::channel(false);
        self.cancels
            .lock()
            .map_err(|_| OrchestratorError::Poisoned)?
            .insert(task_id.clone(), tx);
        let result = self.drive(task_id, rx).await;
        if let Ok(mut cancels) = self.cancels.lock() {
            cancels.remove(task_id);
        }
        result
    }

    // ------------------------------------------------------------------ core

    async fn drive(
        &self,
        task_id: &TaskId,
        mut cancel: watch::Receiver<bool>,
    ) -> Result<TaskOutcome> {
        let task = self.store.task(task_id)?;
        let ws = self.workspace_for(&task)?;
        let mut state = task.state;
        if state.is_terminal() {
            return Ok(terminal_outcome(state));
        }
        // Before any agent starts: make sure nothing from an earlier
        // execution (this task or another in the same project, including
        // before an app crash) is still running or writing.
        if let ExecutionSafety::Unsafe { reason } = self.ensure_environment_safe(&task, &ws).await?
        {
            ws.quarantine(&reason)?;
            return self.halt_unsafe(task_id, &mut state, &reason);
        }
        // No run of this task is live (we hold the runner claim), so any
        // operation still open was abandoned: its outcome is unknown.
        self.close_open_operations(
            task_id,
            None,
            "found unfinished when the task resumed; no completion was ever reported",
        )?;

        match state {
            s if s.is_terminal() => return Ok(terminal_outcome(s)),
            TaskState::Queued => self.advance(
                task_id,
                &mut state,
                TaskState::Preparing,
                "execution started",
            )?,
            TaskState::Paused => self.advance(
                task_id,
                &mut state,
                TaskState::Resuming,
                "resuming paused task",
            )?,
            TaskState::Interrupted => {
                let previous_state = self.state_before_interruption(task_id)?;
                let reason = CheckpointReason::CrashRecovery { previous_state };
                if let Some(outcome) = self.recover(task_id, &ws, &mut state, reason).await? {
                    return Ok(outcome);
                }
            }
            other => {
                self.advance(
                    task_id,
                    &mut state,
                    TaskState::Interrupted,
                    format!("found in state {other} with no active runner"),
                )?;
                let reason = CheckpointReason::CrashRecovery {
                    previous_state: other,
                };
                if let Some(outcome) = self.recover(task_id, &ws, &mut state, reason).await? {
                    return Ok(outcome);
                }
            }
        }

        let mut excluded: HashSet<AgentId> = HashSet::new();
        loop {
            if *cancel.borrow() {
                return self.finish_cancelled(task_id, &ws, &mut state);
            }
            let task = self.store.task(task_id)?;
            // Recovery gate (ADR 0007): nothing continues while an operation
            // with an uncertain outcome is unreviewed.
            if let Some(outcome) = self
                .operation_gate(&task, &ws, &mut state, &mut cancel)
                .await?
            {
                return Ok(outcome);
            }
            let pending = self.pending_subtasks(&task)?;
            if pending.is_empty() {
                return self.verify(task_id, &ws, &mut state);
            }

            let selection = self.select_agent(&excluded, None, false, &task).await;
            self.system_event(
                task_id,
                "agent_selection",
                json!({
                    "chosen": selection.chosen.as_ref().map(|a| a.id().clone()),
                    "considered": &selection.report,
                }),
            )?;
            let Some(adapter) = selection.chosen.clone() else {
                let detail = format!("no eligible agent ({})", selection.summary());
                self.save_checkpoint(
                    &task,
                    &ws,
                    state,
                    CheckpointReason::NoEligibleAgent {
                        detail: detail.clone(),
                    },
                    false,
                )?;
                self.advance(task_id, &mut state, TaskState::Paused, detail.clone())?;
                return Ok(TaskOutcome::Paused { reason: detail });
            };

            let agent_id = adapter.id().clone();
            // Selection may have used a cached sign-in/billing check. Re-check
            // with a fresh one immediately before starting, and never start
            // under an assurance that no longer meets the project's rules.
            let fresh = adapter.assurance_fresh(&task.project_root).await;
            let eligibility = continuum_core::capability::evaluate(
                &adapter.descriptor().capabilities,
                &fresh,
                &self.security_requirements(&task),
            );
            if !eligibility.is_eligible() {
                self.system_event(
                    task_id,
                    "eligibility_changed",
                    json!({ "agent": agent_id, "blockers": eligibility.blockers }),
                )?;
                excluded.insert(agent_id);
                continue;
            }
            let context = self.context_for(&task, &ws, state)?;
            let lease = ws.acquire(&agent_id)?;
            let writer = ws.writer(lease.clone());
            self.store.set_current_agent(task_id, Some(&agent_id))?;
            self.advance(
                task_id,
                &mut state,
                TaskState::Running,
                format!(
                    "{} assigned (workspace lease epoch {})",
                    adapter.descriptor().display_name,
                    lease.epoch
                ),
            )?;
            let request = ExecutionRequest {
                task_id: task_id.clone(),
                context,
                pending_subtasks: pending,
                writer,
                model: task
                    .spec
                    .models
                    .get(agent_id.as_str())
                    .cloned()
                    .unwrap_or_default(),
            };

            // Correlates ledger records with this one execution.
            let run_id = generate_id("run");
            self.system_event(
                task_id,
                "run_started",
                json!({ "agent": agent_id, "run": run_id }),
            )?;
            let run = match adapter.start(request).await {
                Ok(run) => run,
                Err(e) => {
                    ws.revoke()?;
                    excluded.insert(agent_id.clone());
                    let cause = format!("{agent_id} failed to start: {e}");
                    self.advance(task_id, &mut state, TaskState::Interrupted, cause.clone())?;
                    let reason = CheckpointReason::ReactiveFailover { cause };
                    if let Some(outcome) = self.recover(task_id, &ws, &mut state, reason).await? {
                        return Ok(outcome);
                    }
                    continue;
                }
            };

            let (outcome, safety) = self
                .supervise(
                    &task,
                    &ws,
                    &adapter,
                    run,
                    &run_id,
                    &mut state,
                    &mut cancel,
                    &excluded,
                )
                .await?;
            // Invariant: no other agent may start until the outgoing
            // execution environment is confirmed safe. If it isn't, the
            // workspace is quarantined and the task pauses.
            if let ExecutionSafety::Unsafe { reason } = safety {
                ws.quarantine(&reason)?;
                ws.revoke()?;
                return self.halt_unsafe(task_id, &mut state, &reason);
            }
            // Confirmed safe. Revoking bumps the fencing epoch so any handle
            // the outgoing agent kept is useless.
            ws.revoke()?;

            match outcome {
                Supervision::Completed => {
                    if state == TaskState::HandoffPreparing {
                        self.advance(
                            task_id,
                            &mut state,
                            TaskState::Checkpointing,
                            "agent finished before reaching the handoff boundary",
                        )?;
                    }
                    // A task is not reported done while an operation it ran
                    // has an unreviewed, uncertain outcome.
                    let task = self.store.task(task_id)?;
                    if let Some(outcome) = self
                        .operation_gate(&task, &ws, &mut state, &mut cancel)
                        .await?
                    {
                        return Ok(outcome);
                    }
                    return self.verify(task_id, &ws, &mut state);
                }
                Supervision::GracefulStop { trigger } => {
                    self.advance(
                        task_id,
                        &mut state,
                        TaskState::Checkpointing,
                        format!("{agent_id} stopped at a safe boundary"),
                    )?;
                    let task = self.store.task(task_id)?;
                    let (cp, report) = self.save_checkpoint(
                        &task,
                        &ws,
                        state,
                        CheckpointReason::ProactiveHandoff {
                            trigger: trigger.clone(),
                        },
                        false,
                    )?;
                    if !report.is_valid() {
                        return self.pause_invalid(task_id, &mut state, &report);
                    }
                    if cp.pending_subtasks.is_empty() {
                        return self.verify(task_id, &ws, &mut state);
                    }
                    if let Some(outcome) = self.count_handoff(task_id, &mut state)? {
                        return Ok(outcome);
                    }
                    self.system_event(
                        task_id,
                        "handoff",
                        json!({
                            "kind": "proactive",
                            "from": agent_id,
                            "why": trigger,
                            "checkpoint": cp.checkpoint_id,
                        }),
                    )?;
                    self.advance(
                        task_id,
                        &mut state,
                        TaskState::Resuming,
                        format!("handing off from {agent_id}: {trigger}"),
                    )?;
                }
                Supervision::Interrupted { cause, exclude } => {
                    if exclude {
                        excluded.insert(agent_id.clone());
                    }
                    self.advance(task_id, &mut state, TaskState::Interrupted, cause.clone())?;
                    self.system_event(
                        task_id,
                        "handoff",
                        json!({ "kind": "reactive", "from": agent_id, "why": cause }),
                    )?;
                    let reason = CheckpointReason::ReactiveFailover { cause };
                    if let Some(outcome) = self.recover(task_id, &ws, &mut state, reason).await? {
                        return Ok(outcome);
                    }
                    if let Some(outcome) = self.count_handoff(task_id, &mut state)? {
                        return Ok(outcome);
                    }
                }
                Supervision::Cancelled => return self.finish_cancelled(task_id, &ws, &mut state),
                Supervision::Blocked { reason } => {
                    let task = self.store.task(task_id)?;
                    self.save_checkpoint(
                        &task,
                        &ws,
                        state,
                        CheckpointReason::Blocked {
                            reason: reason.clone(),
                        },
                        false,
                    )?;
                    self.advance(task_id, &mut state, TaskState::Paused, reason.clone())?;
                    return Ok(TaskOutcome::Paused { reason });
                }
            }
        }
    }

    /// Streams one agent run, reacting to its events until it stops.
    #[allow(clippy::too_many_arguments)]
    async fn supervise(
        &self,
        task: &TaskRecord,
        ws: &Arc<Workspace>,
        adapter: &Arc<dyn AgentAdapter>,
        run: AgentRun,
        run_id: &str,
        state: &mut TaskState,
        cancel: &mut watch::Receiver<bool>,
        excluded: &HashSet<AgentId>,
    ) -> Result<(Supervision, ExecutionSafety)> {
        let AgentRun {
            mut events,
            control,
            mut completion,
        } = run;
        let agent_id = adapter.id().clone();
        let simulated = adapter.descriptor().simulated;
        let mut handoff: Option<(String, Instant)> = None;
        // Which subtask each reported operation belongs to.
        let mut current_subtask: Option<SubtaskId> = None;
        let mut cancel_deadline: Option<Instant> = None;
        let mut cancel_closed = false;
        let mut force_terminate = false;
        let far_future = Instant::now() + Duration::from_secs(60 * 60 * 24 * 365);

        let result = loop {
            let stop_deadline = handoff.as_ref().map_or(far_future, |(_, d)| *d);
            let cancel_by = cancel_deadline.unwrap_or(far_future);
            tokio::select! {
                changed = cancel.changed(), if cancel_deadline.is_none() && !cancel_closed => {
                    match changed {
                        Err(_) => cancel_closed = true,
                        Ok(()) => {
                            if *cancel.borrow() {
                                let _ = control.send(ControlSignal::Cancel).await;
                                cancel_deadline = Some(Instant::now() + self.config.cancel_timeout);
                                self.system_event(&task.id, "cancel_requested", json!({ "agent": agent_id }))?;
                            }
                        }
                    }
                }
                _ = tokio::time::sleep_until(stop_deadline), if handoff.is_some() => {
                    force_terminate = true;
                    let cause = format!(
                        "{agent_id} did not stop within {}ms of a graceful-stop request and was terminated",
                        self.config.stop_timeout.as_millis()
                    );
                    self.system_event(&task.id, "graceful_stop_timeout", json!({ "agent": agent_id }))?;
                    break Supervision::Interrupted { cause, exclude: true };
                }
                _ = tokio::time::sleep_until(cancel_by), if cancel_deadline.is_some() => {
                    force_terminate = true;
                    break Supervision::Cancelled;
                }
                event = events.recv() => {
                    let Some(event) = event else {
                        break if cancel_deadline.is_some() {
                            Supervision::Cancelled
                        } else {
                            Supervision::Interrupted {
                                cause: format!("{agent_id} exited without reporting why"),
                                exclude: true,
                            }
                        };
                    };
                    self.record_agent_event(&task.id, &agent_id, simulated, &event)?;
                    match event {
                        AgentEvent::SubtaskStarted { subtask } => current_subtask = Some(subtask),
                        AgentEvent::SubtaskCompleted { subtask } => {
                            if current_subtask.as_ref() == Some(&subtask) {
                                current_subtask = None;
                            }
                            if !self.store.record_subtask_completion(&task.id, &subtask, &agent_id)? {
                                self.system_event(
                                    &task.id,
                                    "duplicate_completion_ignored",
                                    json!({ "agent": agent_id, "subtask": subtask }),
                                )?;
                            }
                        }
                        AgentEvent::Quota { signal } => {
                            self.store.record_quota_signal(&agent_id, &serde_json::to_value(&signal)?, simulated)?;
                            self.observe_quota(&agent_id, &signal);
                            let reply = self
                                .on_quota_signal(task, ws, &agent_id, state, &mut handoff, cancel_deadline.is_some(), excluded)
                                .await?;
                            let _ = control.send(reply).await;
                        }
                        AgentEvent::Operation { observation, event } => {
                            self.record_operation(task, run_id, &agent_id, current_subtask.as_ref(), &observation, &event)?;
                        }
                        AgentEvent::ApprovalRequested { request } => {
                            let resume_to = *state;
                            // Recorded before the decision, so before it can run.
                            let operation = match &request.operation {
                                Some(o) => Some(self.record_operation(task, run_id, &agent_id, current_subtask.as_ref(), o, &OperationEvent::Requested)?),
                                None => None,
                            };
                            match self.handle_approval(task, &agent_id, &request, state, cancel).await? {
                                Some(decision) => {
                                    if let Some(id) = &operation {
                                        self.store.append_operation_event(id, &OperationEvent::AuthorizationDecided { decision })?;
                                    }
                                    if *state == TaskState::AwaitingApproval {
                                        self.advance(&task.id, state, resume_to, "approval resolved")?;
                                    }
                                    let _ = control
                                        .send(ControlSignal::ApprovalDecision { id: request.id.clone(), decision })
                                        .await;
                                }
                                None => {
                                    let _ = control.send(ControlSignal::Cancel).await;
                                    cancel_deadline = Some(Instant::now() + self.config.cancel_timeout);
                                }
                            }
                        }
                        AgentEvent::Stopped { reason } => {
                            break self.classify_stop(&agent_id, simulated, reason, &handoff, cancel_deadline.is_some());
                        }
                        _ => {}
                    }
                }
            }
        };

        // Confirm the agent is no longer running before anyone else gets the
        // workspace. Closing the channels tells a well-behaved agent to exit.
        drop(control);
        drop(events);
        // The adapter now shuts down every process it started and verifies
        // the workspace is quiet. Only its verdict decides whether anyone
        // else may touch the workspace; a timeout or failure is unsafe.
        let safety =
            match tokio::time::timeout(self.config.termination_timeout, &mut completion).await {
                Ok(Ok(verdict)) => verdict,
                Ok(Err(e)) => ExecutionSafety::Unsafe {
                    reason: format!("the {agent_id} adapter failed while shutting down: {e}"),
                },
                Err(_) => {
                    completion.abort();
                    let _ = (&mut completion).await;
                    ExecutionSafety::Unsafe {
                        reason: format!(
                            "{agent_id} did not confirm shutdown within {}s",
                            self.config.termination_timeout.as_secs()
                        ),
                    }
                }
            };
        if force_terminate {
            self.system_event(&task.id, "agent_terminated", json!({ "agent": agent_id }))?;
        }
        // Whatever the provider never reported as finished has an unknown
        // outcome, however the run ended.
        self.close_open_operations(
            &task.id,
            Some(run_id),
            &format!(
                "the {agent_id} run ended before the provider reported this operation finished"
            ),
        )?;
        if safety.is_safe() {
            self.system_event(&task.id, "execution_released", json!({ "agent": agent_id }))?;
        }
        Ok((result, safety))
    }

    fn classify_stop(
        &self,
        agent: &AgentId,
        simulated: bool,
        reason: StopReason,
        handoff: &Option<(String, Instant)>,
        cancelling: bool,
    ) -> Supervision {
        if cancelling && reason != StopReason::Completed {
            return Supervision::Cancelled;
        }
        match reason {
            StopReason::Completed => Supervision::Completed,
            StopReason::GracefulStop => match handoff {
                Some((trigger, _)) => Supervision::GracefulStop {
                    trigger: trigger.clone(),
                },
                None => Supervision::Interrupted {
                    cause: format!("{agent} stopped without being asked to"),
                    exclude: false,
                },
            },
            StopReason::UsageLimitReached { window, resets_at } => {
                // Some providers only report the refusal as a stop reason.
                if !matches!(
                    self.quota_assessment(agent),
                    QuotaAssessment::Exhausted { .. }
                ) {
                    let source = if simulated {
                        TelemetrySource::Mock
                    } else {
                        TelemetrySource::Provider
                    };
                    self.observe_quota(
                        agent,
                        &QuotaSignal::LimitReached {
                            window: window.clone(),
                            resets_at,
                            source,
                            observed_at: self.clock.now_ms(),
                        },
                    );
                }
                let window = window.map(|w| format!(" ({w} window)")).unwrap_or_default();
                Supervision::Interrupted {
                    cause: format!(
                        "{agent} reached a usage limit{window} without prior warning; failing over"
                    ),
                    exclude: false,
                }
            }
            StopReason::Cancelled => Supervision::Cancelled,
            StopReason::Crashed { message } => Supervision::Interrupted {
                cause: format!("{agent} crashed: {message}"),
                exclude: true,
            },
            StopReason::Blocked { reason } => Supervision::Blocked { reason },
        }
    }

    /// Decides how to answer a quota signal: keep going, or prepare a handoff.
    #[allow(clippy::too_many_arguments)]
    async fn on_quota_signal(
        &self,
        task: &TaskRecord,
        ws: &Arc<Workspace>,
        agent: &AgentId,
        state: &mut TaskState,
        handoff: &mut Option<(String, Instant)>,
        cancelling: bool,
        excluded: &HashSet<AgentId>,
    ) -> Result<ControlSignal> {
        if handoff.is_some() || cancelling {
            return Ok(ControlSignal::Ack);
        }
        let QuotaAssessment::ApproachingLimit { window, basis } = self.quota_assessment(agent)
        else {
            return Ok(ControlSignal::Ack);
        };
        let trigger = basis.describe(&window);
        // Only switch to an agent that is in better shape. Without one,
        // switching would just move the problem (and invite ping-pong).
        let replacement = self.select_agent(excluded, Some(agent), true, task).await;
        let Some(candidate) = replacement.chosen.as_ref() else {
            self.system_event(
                &task.id,
                "handoff_deferred",
                json!({
                    "agent": agent,
                    "why": trigger,
                    "detail": format!("no healthier agent available ({})", replacement.summary()),
                }),
            )?;
            return Ok(ControlSignal::Ack);
        };
        self.advance(
            &task.id,
            state,
            TaskState::HandoffPreparing,
            format!("{trigger}; preparing handoff to {}", candidate.id()),
        )?;
        self.save_checkpoint(
            task,
            ws,
            *state,
            CheckpointReason::ProactiveHandoffPreliminary {
                trigger: trigger.clone(),
            },
            true,
        )?;
        self.system_event(
            &task.id,
            "handoff_preparing",
            json!({ "from": agent, "candidate": candidate.id(), "why": trigger }),
        )?;
        *handoff = Some((trigger, Instant::now() + self.config.stop_timeout));
        Ok(ControlSignal::RequestGracefulStop)
    }

    async fn handle_approval(
        &self,
        task: &TaskRecord,
        agent: &AgentId,
        request: &ApprovalRequest,
        state: &mut TaskState,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<Option<Decision>> {
        // The request as it will be stored and shown: its context completed
        // with the project's policy, or dropped if it can't be trusted.
        let request = &ApprovalRequest {
            context: self.effective_context(task, Some(agent), request),
            ..request.clone()
        };
        if let Some(decision) = self.standing_decision(task, agent, request)? {
            return Ok(Some(decision));
        }
        self.advance(
            &task.id,
            state,
            TaskState::AwaitingApproval,
            format!("{agent} asks to {}", request.action.describe()),
        )?;
        let user = tokio::select! {
            decision = self.resolver.resolve(&task.id, request) => Some(decision),
            _ = wait_for_cancel(cancel) => None,
        };
        let Some(user) = user else {
            return Ok(None);
        };
        self.record_user_decision(task, Some(agent), request, user.decision, user.scope)?;
        Ok(Some(user.decision))
    }

    /// Applies an earlier task-scoped decision, if there is one.
    fn standing_decision(
        &self,
        task: &TaskRecord,
        agent: &AgentId,
        request: &ApprovalRequest,
    ) -> Result<Option<Decision>> {
        let records = self.store.approvals(&task.id)?;
        let context_key = request.context.as_ref().and_then(ApprovalContext::key);
        let Some(decision) =
            permissions::standing_decision(&records, &request.action, context_key.as_deref())
        else {
            return Ok(None);
        };
        self.store.record_approval(
            &task.id,
            &request.id,
            &serde_json::to_value(&request.action)?,
            &request.action.key(),
            decision,
            GrantScope::Once,
            "grant",
            Some(agent),
            context_key.as_deref(),
        )?;
        self.system_event(
            &task.id,
            "approval_auto_resolved",
            json!({
                "agent": agent,
                "request_id": request.id,
                "action": request.action.describe(),
                "decision": decision,
                "why": if decision == Decision::Deny {
                    "you refused this action earlier in this task"
                } else {
                    "you approved this exact action, in this exact context, earlier in this task"
                },
            }),
        )?;
        Ok(Some(decision))
    }

    fn record_user_decision(
        &self,
        task: &TaskRecord,
        agent: Option<&AgentId>,
        request: &ApprovalRequest,
        decision: Decision,
        scope: GrantScope,
    ) -> Result<()> {
        self.store.record_approval(
            &task.id,
            &request.id,
            &serde_json::to_value(&request.action)?,
            &request.action.key(),
            decision,
            scope,
            "user",
            agent,
            request
                .context
                .as_ref()
                .and_then(ApprovalContext::key)
                .as_deref(),
        )?;
        self.system_event(
            &task.id,
            "approval_resolved",
            json!({
                "agent": agent,
                "request_id": request.id,
                "action": request.action.describe(),
                "decision": decision,
                "scope": scope,
            }),
        )
    }

    /// Reconciles state after an interruption and decides whether the task can
    /// resume. Returns `Some(outcome)` if the task must stop here.
    async fn recover(
        &self,
        task_id: &TaskId,
        ws: &Arc<Workspace>,
        state: &mut TaskState,
        reason: CheckpointReason,
    ) -> Result<Option<TaskOutcome>> {
        self.advance(
            task_id,
            state,
            TaskState::Recovering,
            "reconciling workspace with recorded events",
        )?;
        if let Some(holder) = ws.revoke()? {
            self.system_event(task_id, "lease_revoked", json!({ "agent": holder }))?;
        }
        self.advance(
            task_id,
            state,
            TaskState::Checkpointing,
            "building recovery checkpoint",
        )?;
        let task = self.store.task(task_id)?;
        let (cp, report) = self.save_checkpoint(&task, ws, *state, reason, false)?;
        if !report.is_valid() {
            return self.pause_invalid(task_id, state, &report).map(Some);
        }
        if let Some(interrupted) = &cp.interrupted_subtask {
            let idempotent = task.spec.subtask(interrupted).is_some_and(|s| s.idempotent);
            if !idempotent {
                let request = ApprovalRequest {
                    id: ApprovalId::new(generate_id("appr")),
                    action: ActionClass::RetryNonIdempotentSubtask {
                        subtask: interrupted.clone(),
                    },
                    rationale: self.retry_rationale(&task, interrupted)?,
                    context: Some(ApprovalContext {
                        provider: AgentId::new("continuum"),
                        working_directory: task.project_root.display().to_string(),
                        sandbox: "orchestrator".into(),
                        environment: "not-applicable".into(),
                        policy: String::new(),
                    }),
                    operation: None,
                };
                let request = ApprovalRequest {
                    context: self.effective_context(&task, None, &request),
                    ..request
                };
                let decision = match self.standing_decision_without_agent(&task, &request)? {
                    Some(d) => d,
                    None => {
                        let user = self.resolver.resolve(task_id, &request).await;
                        self.record_user_decision(
                            &task,
                            None,
                            &request,
                            user.decision,
                            user.scope,
                        )?;
                        user.decision
                    }
                };
                if decision == Decision::Deny {
                    let reason =
                        format!("retry of interrupted subtask `{interrupted}` was not approved");
                    self.advance(task_id, state, TaskState::Paused, reason.clone())?;
                    return Ok(Some(TaskOutcome::Paused { reason }));
                }
            }
        }
        // The caller's loop runs the operation gate, then either verifies
        // (nothing pending) or starts the next agent.
        self.advance(
            task_id,
            state,
            TaskState::Resuming,
            format!("resuming from checkpoint {}", cp.checkpoint_id),
        )?;
        Ok(None)
    }

    fn standing_decision_without_agent(
        &self,
        task: &TaskRecord,
        request: &ApprovalRequest,
    ) -> Result<Option<Decision>> {
        let records = self.store.approvals(&task.id)?;
        let context_key = request.context.as_ref().and_then(ApprovalContext::key);
        Ok(permissions::standing_decision(
            &records,
            &request.action,
            context_key.as_deref(),
        ))
    }

    /// Completes an approval context with the project's policy digest. Returns
    /// `None` (never reusable) if the request has no context, or if it claims a
    /// provider other than the agent that actually asked.
    fn effective_context(
        &self,
        task: &TaskRecord,
        agent: Option<&AgentId>,
        request: &ApprovalRequest,
    ) -> Option<ApprovalContext> {
        let mut context = request.context.clone()?;
        if let Some(agent) = agent {
            if &context.provider != agent {
                return None;
            }
        }
        context.policy = self.policy_digest(task);
        Some(context)
    }

    /// Records one ledger event. Returns the operation id.
    fn record_operation(
        &self,
        task: &TaskRecord,
        run_id: &str,
        agent: &AgentId,
        subtask: Option<&SubtaskId>,
        observation: &OperationObservation,
        event: &OperationEvent,
    ) -> Result<String> {
        let digest = operation_digest(observation);
        let root = task.project_root.display().to_string();
        let id = self.store.record_operation(OperationReport {
            task: &task.id,
            run: run_id,
            agent,
            subtask: subtask.map(SubtaskId::as_str),
            observation,
            workspace_root: &root,
            context_digest: &digest,
            event,
        })?;
        Ok(id)
    }

    /// Ledger summaries for checkpoints, prompts and the UI, with the same
    /// review rule the recovery gate applies.
    pub fn operation_summaries(&self, task_id: &TaskId) -> Result<Vec<OperationSummary>> {
        let completed = self.completed_subtask_ids(task_id)?;
        Ok(self
            .store
            .operations(task_id)?
            .iter()
            .map(|op| {
                OperationSummary::new(
                    &op.id,
                    op.agent.as_str(),
                    &op.observation,
                    &op.state(),
                    op.subtask.as_deref(),
                    redo_pending(&completed, op),
                )
            })
            .collect())
    }

    fn completed_subtask_ids(&self, task_id: &TaskId) -> Result<HashSet<String>> {
        Ok(self
            .store
            .completed_subtasks(task_id)?
            .into_iter()
            .map(|(id, _)| id.as_str().to_owned())
            .collect())
    }

    /// Closes every still-open operation (of one run, or of the whole task)
    /// as interrupted: no provider report means the outcome is unknown.
    fn close_open_operations(
        &self,
        task_id: &TaskId,
        run: Option<&str>,
        reason: &str,
    ) -> Result<()> {
        for op in self.store.operations(task_id)? {
            if run.is_some_and(|r| r != op.run) || !op.state().lifecycle.is_open() {
                continue;
            }
            self.store.append_operation_event(
                &op.id,
                &OperationEvent::Interrupted {
                    reason: reason.to_owned(),
                },
            )?;
            self.system_event(
                task_id,
                "operation_interrupted",
                json!({ "operation": op.id, "subject": op.observation.subject, "agent": op.agent, "why": reason }),
            )?;
        }
        Ok(())
    }

    /// Why a retry needs approval, listing what the interrupted subtask
    /// already ran (a retry may run it again).
    fn retry_rationale(&self, task: &TaskRecord, subtask: &SubtaskId) -> Result<String> {
        let ran: Vec<String> = self
            .store
            .operations(&task.id)?
            .iter()
            .filter(|op| op.subtask.as_deref() == Some(subtask.as_str()))
            .map(|op| format!("`{}` ({:?})", op.observation.subject, op.state().certainty))
            .collect();
        let mut out = "The subtask was interrupted part-way. Redoing it is not known to be safe: anything it already did may happen again.".to_owned();
        if !ran.is_empty() {
            out.push_str(&format!(" It had already run: {}.", ran.join(", ")));
        }
        Ok(out)
    }

    /// The recovery gate. Every operation whose outcome is uncertain (and
    /// whose scope isn't provably read-only) must be reviewed by the user
    /// before any agent continues. A decision applies to that one operation
    /// only. Returns `Some` if the task must stop here.
    async fn operation_gate(
        &self,
        task: &TaskRecord,
        ws: &Arc<Workspace>,
        state: &mut TaskState,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<Option<TaskOutcome>> {
        let completed = self.completed_subtask_ids(&task.id)?;
        for op in self.store.operations(&task.id)? {
            let op_state = op.state();
            let redo = redo_pending(&completed, &op);
            if !needs_resolution(&op_state, redo) {
                continue;
            }
            let summary = OperationSummary::new(
                &op.id,
                op.agent.as_str(),
                &op.observation,
                &op_state,
                op.subtask.as_deref(),
                redo,
            );
            let redo_subtask = redo
                .then(|| op.subtask.clone().map(SubtaskId::new))
                .flatten();
            let authorizes = match &redo_subtask {
                Some(id) => format!(
                    "Continuing lets the next agent redo subtask `{id}`, which may run this again and duplicate whatever it already did."
                ),
                None if redo => "Continuing lets the next agent carry on, and it may run this again.".to_owned(),
                None => "Continuing lets work carry on. Continuum won't re-run this itself, but an agent may still run something similar.".to_owned(),
            };
            let request = ApprovalRequest {
                id: ApprovalId::new(generate_id("appr")),
                action: ActionClass::ResumeAfterUncertainOperation {
                    operation: op.id.clone(),
                    subject: op.observation.subject.clone(),
                    redo_subtask,
                },
                rationale: format!(
                    "Continuum can't tell whether this finished or what it changed. {authorizes} Your answer records that you checked; it doesn't prove what happened and doesn't prevent duplicates.\n{}",
                    summary.explain()
                ),
                // Bound to this operation's recorded context.
                context: Some(ApprovalContext {
                    provider: AgentId::new("continuum"),
                    working_directory: task.project_root.display().to_string(),
                    sandbox: "orchestrator".into(),
                    environment: op.context_digest.clone(),
                    policy: String::new(),
                }),
                operation: Some(Box::new(op.observation.clone())),
            };
            let request = ApprovalRequest {
                context: self.effective_context(task, None, &request),
                ..request
            };
            self.system_event(
                &task.id,
                "operation_review_requested",
                json!({ "operation": op.id, "subject": op.observation.subject, "certainty": op_state.certainty, "scope": op_state.scope }),
            )?;
            let user = tokio::select! {
                decision = self.resolver.resolve(&task.id, &request) => Some(decision),
                _ = wait_for_cancel(cancel) => None,
            };
            let Some(user) = user else {
                return self.finish_cancelled(&task.id, ws, state).map(Some);
            };
            // Never remembered beyond this operation.
            self.record_user_decision(task, None, &request, user.decision, GrantScope::Once)?;
            self.store.append_operation_event(
                &op.id,
                &OperationEvent::Resolved {
                    decision: user.decision,
                },
            )?;
            if user.decision == Decision::Deny {
                let reason = format!(
                    "paused: `{}` has an uncertain outcome and you chose to check it first",
                    op.observation.subject
                );
                let task = self.store.task(&task.id)?;
                self.save_checkpoint(
                    &task,
                    ws,
                    *state,
                    CheckpointReason::Blocked {
                        reason: reason.clone(),
                    },
                    false,
                )?;
                self.advance(&task.id, state, TaskState::Paused, reason.clone())?;
                return Ok(Some(TaskOutcome::Paused { reason }));
            }
        }
        Ok(None)
    }

    /// Digest of the project's security requirements: changing them
    /// invalidates remembered approvals.
    fn policy_digest(&self, task: &TaskRecord) -> String {
        let requirements = self.security_requirements(task);
        let bytes = serde_json::to_vec(&requirements).unwrap_or_default();
        format!("sha256:{}", continuum_workspace::sha256_hex(&bytes))
    }

    fn count_handoff(
        &self,
        task_id: &TaskId,
        state: &mut TaskState,
    ) -> Result<Option<TaskOutcome>> {
        let count = self.store.increment_handoff_count(task_id)?;
        if count > self.config.max_handoffs_per_task {
            let reason = format!(
                "handoff limit reached ({} switches); pausing to avoid endless switching",
                self.config.max_handoffs_per_task
            );
            self.advance(task_id, state, TaskState::Paused, reason.clone())?;
            return Ok(Some(TaskOutcome::Paused { reason }));
        }
        Ok(None)
    }

    fn pause_invalid(
        &self,
        task_id: &TaskId,
        state: &mut TaskState,
        report: &ValidationReport,
    ) -> Result<TaskOutcome> {
        let errors: Vec<String> = report.errors().map(|i| i.message.clone()).collect();
        let reason = format!(
            "checkpoint validation failed, not handing off: {}",
            errors.join("; ")
        );
        self.advance(task_id, state, TaskState::Paused, reason.clone())?;
        Ok(TaskOutcome::Paused { reason })
    }

    fn finish_cancelled(
        &self,
        task_id: &TaskId,
        ws: &Arc<Workspace>,
        state: &mut TaskState,
    ) -> Result<TaskOutcome> {
        ws.revoke()?;
        let task = self.store.task(task_id)?;
        self.save_checkpoint(&task, ws, *state, CheckpointReason::Cancellation, false)?;
        self.advance(task_id, state, TaskState::Cancelled, "cancelled by user")?;
        Ok(TaskOutcome::Cancelled)
    }

    fn verify(
        &self,
        task_id: &TaskId,
        ws: &Arc<Workspace>,
        state: &mut TaskState,
    ) -> Result<TaskOutcome> {
        self.advance(
            task_id,
            state,
            TaskState::Verifying,
            "checking acceptance criteria",
        )?;
        let task = self.store.task(task_id)?;
        let completed: HashSet<SubtaskId> = self
            .store
            .completed_subtasks(task_id)?
            .into_iter()
            .map(|(s, _)| s)
            .collect();
        let mut results = Vec::new();
        for criterion in &task.spec.acceptance_criteria {
            let passed = match criterion {
                AcceptanceCriterion::FileExists { path } => ws.hash_file(path)?.is_some(),
                AcceptanceCriterion::FileContains { path, needle } => ws
                    .read_to_string(path)?
                    .is_some_and(|text| text.contains(needle.as_str())),
                AcceptanceCriterion::AllSubtasksCompleted => {
                    task.spec.subtasks.iter().all(|s| completed.contains(&s.id))
                }
            };
            results.push((criterion.clone(), passed));
        }
        self.system_event(
            task_id,
            "verification",
            json!(results
                .iter()
                .map(|(c, ok)| json!({ "criterion": c, "passed": ok }))
                .collect::<Vec<_>>()),
        )?;
        self.save_checkpoint(&task, ws, *state, CheckpointReason::Completion, false)?;
        let failed: Vec<String> = results
            .iter()
            .filter(|(_, ok)| !ok)
            .map(|(c, _)| format!("{c:?}"))
            .collect();
        if failed.is_empty() {
            self.record_task_summary(&task)?;
            self.advance(
                task_id,
                state,
                TaskState::Completed,
                "all acceptance criteria passed",
            )?;
            Ok(TaskOutcome::Completed)
        } else {
            let reason = format!("acceptance criteria not met: {}", failed.join(", "));
            self.advance(task_id, state, TaskState::Failed, reason.clone())?;
            Ok(TaskOutcome::Failed { reason })
        }
    }

    // --------------------------------------------------------------- helpers

    async fn select_agent(
        &self,
        excluded: &HashSet<AgentId>,
        current: Option<&AgentId>,
        healthy_only: bool,
        task: &TaskRecord,
    ) -> Selection {
        let preferred = &task.spec.preferred_agents;
        let requirements = self.security_requirements(task);
        let workspace = task.project_root.as_path();
        // The agent whose work is being handed over, if any: a replacement
        // must not have weaker guarantees than it (unless allowed).
        let outgoing = match current.or(task.current_agent.as_ref()) {
            Some(id) if !requirements.allow_weaker_handoff => match self.registry.get(id) {
                Some(adapter) => {
                    let assurance = adapter.assurance(workspace).await;
                    Some((
                        id.clone(),
                        adapter.descriptor().capabilities.clone(),
                        assurance,
                    ))
                }
                None => None,
            },
            _ => None,
        };
        let mut report = Vec::new();
        let mut chosen: Option<Arc<dyn AgentAdapter>> = None;
        let mut fallback: Option<Arc<dyn AgentAdapter>> = None;
        // The user's preference comes first; registry order breaks ties.
        let mut ordered: Vec<&Arc<dyn AgentAdapter>> = self.registry.iter().collect();
        ordered.sort_by_key(|a| {
            preferred
                .iter()
                .position(|p| p == a.id())
                .unwrap_or(usize::MAX)
        });
        for adapter in ordered {
            let id = adapter.id();
            let verdict = if Some(id) == current {
                "current agent".to_owned()
            } else if excluded.contains(id) {
                "excluded after failing earlier in this run".to_owned()
            } else {
                match adapter.availability().await {
                    Availability::Available => {
                        let capabilities = &adapter.descriptor().capabilities;
                        let assurance = adapter.assurance(workspace).await;
                        let mut eligibility = continuum_core::capability::evaluate(
                            capabilities,
                            &assurance,
                            &requirements,
                        );
                        if let Some((outgoing_id, oc, oa)) = &outgoing {
                            if outgoing_id != id {
                                for weakening in continuum_core::capability::weakenings(
                                    (oc, oa),
                                    (capabilities, &assurance),
                                ) {
                                    eligibility
                                    .blockers
                                    .push(format!("handing over from {outgoing_id} would weaken guarantees: {weakening}"));
                                }
                            }
                        }
                        if !eligibility.is_eligible() {
                            format!("not eligible: {}", eligibility.blockers.join("; "))
                        } else {
                            let verdict = match self.quota_assessment(id) {
                                QuotaAssessment::Exhausted {
                                    eligible_at,
                                    reset_time_confirmed,
                                    ..
                                } => format!(
                                    "usage limit reached; eligible again at {eligible_at} ({})",
                                    if reset_time_confirmed {
                                        "provider-reported reset"
                                    } else {
                                        "cooldown policy: provider gave no reset time"
                                    }
                                ),
                                QuotaAssessment::ApproachingLimit { window, basis } => {
                                    if !healthy_only && fallback.is_none() {
                                        fallback = Some(Arc::clone(adapter));
                                    }
                                    format!("near limit: {}", basis.describe(&window))
                                }
                                assessment @ (QuotaAssessment::Healthy
                                | QuotaAssessment::Unknown) => {
                                    let telemetry = if assessment == QuotaAssessment::Healthy {
                                        "confirmed telemetry below threshold"
                                    } else {
                                        "no usage telemetry"
                                    };
                                    if chosen.is_none() {
                                        chosen = Some(Arc::clone(adapter));
                                        format!("selected ({telemetry})")
                                    } else {
                                        format!("eligible, lower preference ({telemetry})")
                                    }
                                }
                            };
                            if eligibility.warnings.is_empty() {
                                verdict
                            } else {
                                format!("{verdict}; note: {}", eligibility.warnings.join("; "))
                            }
                        }
                    }
                    other => other.describe(),
                }
            };
            report.push(CandidateReport {
                agent: id.clone(),
                verdict,
            });
        }
        if chosen.is_none() {
            if let Some(last_resort) = fallback {
                if let Some(entry) = report.iter_mut().find(|r| &r.agent == last_resort.id()) {
                    entry.verdict = format!("selected as last resort; {}", entry.verdict);
                }
                chosen = Some(last_resort);
            }
        }
        Selection { chosen, report }
    }

    /// The project's security requirements (settings key `security`), with
    /// safe defaults for anything not set.
    fn security_requirements(
        &self,
        task: &TaskRecord,
    ) -> continuum_core::capability::SecurityRequirements {
        self.store
            .project(&task.project_id)
            .ok()
            .and_then(|p| p.settings.get("security").cloned())
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default()
    }

    fn pending_subtasks(&self, task: &TaskRecord) -> Result<Vec<Subtask>> {
        let completed: HashSet<SubtaskId> = self
            .store
            .completed_subtasks(&task.id)?
            .into_iter()
            .map(|(s, _)| s)
            .collect();
        Ok(task
            .spec
            .subtasks
            .iter()
            .filter(|s| !completed.contains(&s.id))
            .cloned()
            .collect())
    }

    fn state_before_interruption(&self, task_id: &TaskId) -> Result<TaskState> {
        Ok(self
            .store
            .transitions(task_id)?
            .into_iter()
            .rev()
            .find(|t| t.to == TaskState::Interrupted)
            .and_then(|t| t.from)
            .unwrap_or(TaskState::Interrupted))
    }

    fn workspace_for(&self, task: &TaskRecord) -> Result<Arc<Workspace>> {
        let mut map = self
            .workspaces
            .lock()
            .map_err(|_| OrchestratorError::Poisoned)?;
        if let Some(ws) = map.get(&task.project_id) {
            return Ok(Arc::clone(ws));
        }
        let ws = Workspace::open(&task.project_root)?;
        map.insert(task.project_id.clone(), Arc::clone(&ws));
        Ok(ws)
    }

    fn observe_quota(&self, agent: &AgentId, signal: &QuotaSignal) {
        if let Ok(mut quota) = self.quota.lock() {
            quota.observe(agent, signal);
        }
    }

    fn advance(
        &self,
        task_id: &TaskId,
        state: &mut TaskState,
        to: TaskState,
        reason: impl Into<String>,
    ) -> Result<()> {
        let reason = reason.into();
        self.store.transition(task_id, *state, to, &reason)?;
        let _ = self.bus.send(OrchestratorEvent::StateChanged {
            task: task_id.clone(),
            from: *state,
            to,
            reason,
        });
        *state = to;
        Ok(())
    }

    fn system_event(&self, task_id: &TaskId, kind: &str, mut detail: Value) -> Result<()> {
        continuum_core::redact::redact_json(&mut detail);
        self.store
            .append_event(task_id, EventSource::System, None, kind, &detail, false)?;
        let _ = self.bus.send(OrchestratorEvent::System {
            task: task_id.clone(),
            kind: kind.to_owned(),
            detail,
        });
        Ok(())
    }

    fn record_agent_event(
        &self,
        task_id: &TaskId,
        agent: &AgentId,
        simulated: bool,
        event: &AgentEvent,
    ) -> Result<()> {
        // Secrets are removed before the event is stored or shown anywhere.
        let mut value = serde_json::to_value(event)?;
        continuum_core::redact::redact_json(&mut value);
        self.store.append_event(
            task_id,
            EventSource::Agent,
            Some(agent),
            event.kind(),
            &value,
            simulated,
        )?;
        let shown: AgentEvent = serde_json::from_value(value).unwrap_or_else(|_| event.clone());
        let _ = self.bus.send(OrchestratorEvent::Agent {
            task: task_id.clone(),
            agent: agent.clone(),
            simulated,
            event: shown,
        });
        Ok(())
    }

    fn observed_events(&self, task_id: &TaskId) -> Result<Vec<ObservedEvent>> {
        let mut out = Vec::new();
        for stored in self.store.events(task_id)? {
            if stored.source != EventSource::Agent {
                continue;
            }
            out.push(ObservedEvent {
                seq: stored.seq,
                agent: stored.agent,
                simulated: stored.simulated,
                event: serde_json::from_value(stored.payload)?,
            });
        }
        Ok(out)
    }

    fn build_checkpoint(
        &self,
        task: &TaskRecord,
        ws: &Workspace,
        status: TaskState,
        reason: CheckpointReason,
    ) -> Result<Checkpoint> {
        let events = self.observed_events(&task.id)?;
        let records = self.store.approvals(&task.id)?;
        let resolved: HashSet<ApprovalId> = records.iter().map(|r| r.request_id.clone()).collect();
        let current = self.store.task(&task.id)?;
        Ok(checkpoint::build(BuildInput {
            checkpoint_id: CheckpointId::new(generate_id("cp")),
            project_id: task.project_id.clone(),
            task_id: task.id.clone(),
            spec: &task.spec,
            status,
            reason,
            events: &events,
            grants: permissions::grants(&records),
            resolved_approvals: resolved,
            workspace: ws,
            previous_agent: current.current_agent,
            now: self.clock.now_ms(),
            operations: self.operation_summaries(&task.id)?,
        }))
    }

    fn save_checkpoint(
        &self,
        task: &TaskRecord,
        ws: &Workspace,
        status: TaskState,
        reason: CheckpointReason,
        preliminary: bool,
    ) -> Result<(Checkpoint, ValidationReport)> {
        let cp = self.build_checkpoint(task, ws, status, reason)?;
        let report = if preliminary {
            ValidationReport::preliminary()
        } else {
            checkpoint::validate(&cp, &task.spec, ws)
        };
        self.store.save_checkpoint(
            &task.id,
            &cp.checkpoint_id,
            cp.reason.label(),
            &serde_json::to_value(&cp)?,
            &checkpoint::digest(&cp),
            report.is_valid(),
            &serde_json::to_value(&report)?,
        )?;
        let _ = self.bus.send(OrchestratorEvent::CheckpointSaved {
            task: task.id.clone(),
            checkpoint: cp.checkpoint_id.clone(),
            reason: cp.reason.label().to_owned(),
            valid: report.is_valid(),
        });
        Ok((cp, report))
    }

    fn context_for(
        &self,
        task: &TaskRecord,
        ws: &Workspace,
        status: TaskState,
    ) -> Result<ContextPackage> {
        let cp = self.build_checkpoint(task, ws, status, CheckpointReason::ContextSnapshot)?;
        let mut package = checkpoint::context_package(&cp);
        package.project_memory = self.memory_for(task)?;
        Ok(package)
    }

    /// The most relevant project memory for this task: full-text matches on
    /// the objective plus the latest task summaries. Only entries the user
    /// shares with agents, within a fixed size budget, so imported
    /// transcripts are never forwarded wholesale.
    fn memory_for(&self, task: &TaskRecord) -> Result<Vec<MemoryNote>> {
        const MAX_NOTES: usize = 8;
        const MAX_NOTE_CHARS: usize = 4_000;
        const MAX_TOTAL_CHARS: usize = 16_000;
        let relevant =
            self.store
                .search_shared_memory(&task.project_id, &task.spec.objective, 6)?;
        let recent = self
            .store
            .memory(&task.project_id)?
            .into_iter()
            .filter(|m| m.kind == "task_summary" && m.shared)
            .take(3);
        let mut seen = HashSet::new();
        let mut notes = Vec::new();
        let mut total = 0;
        for record in relevant.into_iter().chain(recent) {
            if notes.len() >= MAX_NOTES || total >= MAX_TOTAL_CHARS {
                break;
            }
            if seen.insert(record.id) {
                let budget = MAX_NOTE_CHARS.min(MAX_TOTAL_CHARS - total);
                // Keep what matters for this request rather than the start.
                let body =
                    continuum_core::tokens::compress(&record.body, &task.spec.objective, budget)
                        .text;
                total += body.chars().count();
                notes.push(MemoryNote {
                    kind: record.kind,
                    title: record.title,
                    body,
                });
            }
        }
        // The universal memory: pinned notes, the best matches, the latest
        // preferences and this project's decisions (its own size budget
        // applies when the prompt is written).
        let model = self.store.token_model();
        let agent = task
            .spec
            .preferred_agents
            .first()
            .map(|a| a.as_str().to_owned())
            .unwrap_or_else(|| "codex".to_owned());
        let effort = task.spec.models.get(&agent).and_then(|m| m.effort.clone());
        let seed = task.spec.objective.len() as u64;
        let context = self.store.memory_context(
            &task.spec.objective,
            Some(task.project_id.as_str()),
            &model,
            &agent,
            effort.as_deref(),
            seed,
        )?;
        for m in context.chosen {
            notes.push(MemoryNote {
                kind: "universal".into(),
                title: format!("{}{}", if m.pinned { "★ " } else { "" }, m.kind),
                body: m.text,
            });
        }
        Ok(notes)
    }

    /// Saves what a finished task did to project memory, so the next agent
    /// (or the user, via a guided handoff) knows about it.
    fn record_task_summary(&self, task: &TaskRecord) -> Result<()> {
        let events = self.observed_events(&task.id)?;
        let last_message = events.iter().rev().find_map(|e| match &e.event {
            AgentEvent::Message { text } => Some(text.clone()),
            _ => None,
        });
        let files: BTreeSet<String> = events
            .iter()
            .filter_map(|e| match &e.event {
                AgentEvent::FileWritten { path, .. } => Some(path.clone()),
                _ => None,
            })
            .collect();
        let mut agents: Vec<String> = Vec::new();
        for (_, agent) in self.store.completed_subtasks(&task.id)? {
            if !agents.contains(&agent.to_string()) {
                agents.push(agent.to_string());
            }
        }
        let files_text = if files.is_empty() {
            "none".to_owned()
        } else {
            files.into_iter().collect::<Vec<_>>().join(", ")
        };
        // What the agent asked Continuum to remember joins the universal
        // memory (preferences everywhere, the rest in this project).
        if let Some(message) = &last_message {
            for note in continuum_core::memory::extract(message) {
                let scope =
                    continuum_core::memory::scope_for(&note.kind, Some(task.project_id.as_str()));
                self.store
                    .remember(&scope, &note.kind, &note.text, &agents.join(","))?;
            }
        }
        let body = format!(
            "Request: {}\nDone by: {}\nFiles changed: {}\n\nAgent's final notes:\n{}",
            task.spec.objective,
            agents.join(", "),
            files_text,
            last_message.unwrap_or_else(|| "(none)".into())
        );
        let title: String = task.spec.objective.chars().take(80).collect();
        self.store.add_memory(
            &task.project_id,
            "task_summary",
            &title,
            &body,
            &agents.join(","),
        )?;
        Ok(())
    }
}

/// Identifies an operation's recorded context (kind, subject, working
/// directory, sandbox evidence). Not an idempotency key for anything external.
fn operation_digest(observation: &OperationObservation) -> String {
    let material = json!({
        "kind": observation.kind,
        "subject": observation.subject,
        "cwd": observation.cwd,
        "sandbox": observation.sandbox,
    });
    let bytes = serde_json::to_vec(&material).unwrap_or_default();
    format!("sha256:{}", continuum_workspace::sha256_hex(&bytes))
}

/// Whether the subtask an operation ran in will be redone: it isn't
/// complete, or the operation isn't attributed to a subtask.
fn redo_pending(completed: &HashSet<String>, op: &OperationRecord) -> bool {
    op.subtask.as_ref().map_or(true, |s| !completed.contains(s))
}

fn terminal_outcome(state: TaskState) -> TaskOutcome {
    match state {
        TaskState::Completed => TaskOutcome::Completed,
        TaskState::Cancelled => TaskOutcome::Cancelled,
        _ => TaskOutcome::Failed {
            reason: "task had already failed".into(),
        },
    }
}

async fn wait_for_cancel(rx: &mut watch::Receiver<bool>) {
    loop {
        if *rx.borrow() {
            return;
        }
        if rx.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}
