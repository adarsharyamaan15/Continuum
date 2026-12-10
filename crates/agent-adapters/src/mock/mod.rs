//! Deterministic mock coding agents.
//!
//! **Everything here is simulated.** Mock agents write real files into the
//! workspace (through the lease-checked writer) so that handoff and recovery
//! are exercised against real disk state, but their "intelligence" is a fixed
//! playbook and their usage telemetry is scripted. Every event they produce is
//! stored with `simulated = true`, and every quota signal carries
//! `TelemetrySource::Mock`.
//!
//! Faults (usage warnings, hard limits, crashes, tampering, stalls) are
//! scripted per agent and fire at most once, so a test can model "Claude hits
//! its limit, later its window resets and it works normally again".

pub mod demo;

use crate::{
    AdapterError, AgentAdapter, AgentDescriptor, AgentKind, AgentRun, Availability, Capabilities,
    ExecutionRequest,
};
use async_trait::async_trait;
use continuum_core::{
    generate_id, ActionClass, AgentEvent, AgentId, ApprovalId, ApprovalRequest, Clock,
    ControlSignal, Decision, Provenance, QuotaSignal, StopReason, SubtaskId, TelemetryCapability,
    TelemetrySource, UsageWindowReading,
};
use continuum_workspace::GuardedWriter;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;

pub const MOCK_CLAUDE_ID: &str = "mock-claude";
pub const MOCK_CODEX_ID: &str = "mock-codex";

/// One scripted action of a subtask.
#[derive(Clone, Debug)]
pub enum MockAction {
    Write {
        path: String,
        contents: String,
    },
    Command {
        program: String,
        args: Vec<String>,
        requires_approval: bool,
        external_side_effect: bool,
        exit_code: i32,
        output: String,
    },
    Test {
        suite: String,
        passed: u32,
        failed: u32,
    },
    Decision(String),
    /// Ledger reports about one operation, emitted in the given order (which
    /// may be duplicated, incomplete or out of order on purpose). Combine
    /// with `Write` to model an effect that happened.
    Operation {
        observation: continuum_core::operation::OperationObservation,
        events: Vec<continuum_core::operation::OperationEvent>,
    },
}

/// What each subtask does. Shared by both mock agents: they solve the same
/// task the same way, which makes "no step was repeated" easy to verify.
#[derive(Clone, Debug, Default)]
pub struct MockPlaybook {
    steps: HashMap<SubtaskId, Vec<MockAction>>,
}

impl MockPlaybook {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn step(mut self, id: &str, actions: Vec<MockAction>) -> Self {
        self.steps.insert(SubtaskId::new(id), actions);
        self
    }

    pub fn actions(&self, id: &SubtaskId) -> Option<&[MockAction]> {
        self.steps.get(id).map(Vec::as_slice)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MockTrigger {
    BeforeSubtask(SubtaskId),
    /// After the subtask's first action: the subtask is partially applied.
    DuringSubtask(SubtaskId),
    AfterSubtask(SubtaskId),
}

impl MockTrigger {
    pub fn before(id: &str) -> Self {
        Self::BeforeSubtask(id.into())
    }
    pub fn during(id: &str) -> Self {
        Self::DuringSubtask(id.into())
    }
    pub fn after(id: &str) -> Self {
        Self::AfterSubtask(id.into())
    }
}

#[derive(Clone, Debug)]
pub enum MockFault {
    /// MOCK confirmed usage reading. Waits for the orchestrator's reply.
    UsageReading {
        window: String,
        used_percent: f64,
        resets_in_ms: i64,
    },
    /// MOCK provider warning without a percentage.
    UsageWarning {
        window: String,
        resets_in_ms: Option<i64>,
    },
    /// MOCK hard limit: the agent stops immediately, without prior warning.
    UsageLimitReached {
        window: Option<String>,
        resets_in_ms: Option<i64>,
    },
    /// MOCK statement that no telemetry exists.
    TelemetryUnavailable,
    /// The agent process disappears: no stop event at all.
    Crash,
    /// Writes a file directly, bypassing the lease. Models an agent changing
    /// the workspace in a way Continuum did not observe.
    TamperFile { path: String, contents: String },
    /// Hangs until its control channel closes (i.e. the app died).
    StallUntilKilled,
}

#[derive(Clone, Debug, Default)]
pub struct MockScript {
    pub faults: Vec<(MockTrigger, MockFault)>,
    pub step_delay: Duration,
    pub ignores_graceful_stop: bool,
    pub telemetry: Option<TelemetryCapability>,
    /// Override the declared capabilities (default: simulated in-process).
    pub capabilities: Option<Capabilities>,
    /// Override the reported sign-in/billing assurance (default: simulated).
    pub assurance: Option<continuum_core::capability::Assurance>,
    /// Assurance reported from the second call onwards (to model a sign-in
    /// or billing change between selection and execution).
    pub assurance_later: Option<continuum_core::capability::Assurance>,
}

impl MockScript {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with(mut self, trigger: MockTrigger, fault: MockFault) -> Self {
        self.faults.push((trigger, fault));
        self
    }

    pub fn step_delay(mut self, delay: Duration) -> Self {
        self.step_delay = delay;
        self
    }

    pub fn ignoring_graceful_stop(mut self) -> Self {
        self.ignores_graceful_stop = true;
        self
    }

    pub fn capabilities(mut self, capabilities: Capabilities) -> Self {
        self.capabilities = Some(capabilities);
        self
    }

    pub fn assurance(mut self, assurance: continuum_core::capability::Assurance) -> Self {
        self.assurance = Some(assurance);
        self
    }

    pub fn assurance_changes_to(
        mut self,
        assurance: continuum_core::capability::Assurance,
    ) -> Self {
        self.assurance_later = Some(assurance);
        self
    }

    pub fn telemetry(mut self, capability: TelemetryCapability) -> Self {
        self.telemetry = Some(capability);
        self
    }
}

/// Observations about a mock agent, for assertions.
#[derive(Clone, Debug, Default)]
pub struct MockLog {
    pub runs: u32,
    /// The pending subtasks the agent was given, per run.
    pub received_pending: Vec<Vec<SubtaskId>>,
    pub completed: Vec<SubtaskId>,
    /// Every writer ever handed to this agent. A real agent process could keep
    /// such a handle after being told to stop; tests use these to prove stale
    /// handles are fenced off.
    pub writers: Vec<GuardedWriter>,
    /// The context package each run received.
    pub contexts: Vec<continuum_core::ContextPackage>,
}

#[derive(Debug)]
struct ScriptedFault {
    trigger: MockTrigger,
    fault: MockFault,
    fired: bool,
}

#[derive(Debug)]
struct Shared {
    playbook: Arc<MockPlaybook>,
    faults: Mutex<Vec<ScriptedFault>>,
    step_delay: Duration,
    ignores_graceful_stop: bool,
    clock: Arc<dyn Clock>,
    log: Mutex<MockLog>,
}

impl Shared {
    fn take_faults(&self, trigger: &MockTrigger) -> Vec<MockFault> {
        let Ok(mut faults) = self.faults.lock() else {
            return Vec::new();
        };
        faults
            .iter_mut()
            .filter(|f| !f.fired && &f.trigger == trigger)
            .map(|f| {
                f.fired = true;
                f.fault.clone()
            })
            .collect()
    }

    fn with_log(&self, f: impl FnOnce(&mut MockLog)) {
        if let Ok(mut log) = self.log.lock() {
            f(&mut log);
        }
    }
}

#[derive(Debug)]
pub struct MockAgent {
    descriptor: AgentDescriptor,
    assurance: continuum_core::capability::Assurance,
    assurance_later: Option<continuum_core::capability::Assurance>,
    assurance_calls: std::sync::atomic::AtomicUsize,
    availability: Mutex<Availability>,
    shared: Arc<Shared>,
}

impl MockAgent {
    pub fn new(
        id: &str,
        display_name: &str,
        clock: Arc<dyn Clock>,
        playbook: Arc<MockPlaybook>,
        script: MockScript,
    ) -> Self {
        let telemetry = script.telemetry.unwrap_or(TelemetryCapability::Percentages);
        let faults = script
            .faults
            .into_iter()
            .map(|(trigger, fault)| ScriptedFault {
                trigger,
                fault,
                fired: false,
            })
            .collect();
        let assurance = script
            .assurance
            .clone()
            .unwrap_or_else(continuum_core::capability::Assurance::simulated);
        Self {
            assurance,
            assurance_later: script.assurance_later.clone(),
            assurance_calls: std::sync::atomic::AtomicUsize::new(0),
            descriptor: AgentDescriptor {
                id: AgentId::new(id),
                display_name: display_name.to_owned(),
                kind: AgentKind::Mock,
                simulated: true,
                capabilities: script.capabilities.clone().unwrap_or_else(|| Capabilities {
                    quota_telemetry: telemetry,
                    ..Capabilities::simulated()
                }),
            },
            availability: Mutex::new(Availability::Available),
            shared: Arc::new(Shared {
                playbook,
                faults: Mutex::new(faults),
                step_delay: script.step_delay,
                ignores_graceful_stop: script.ignores_graceful_stop,
                clock,
                log: Mutex::new(MockLog::default()),
            }),
        }
    }

    /// "Mock Claude": a simulated agent standing in for Claude Code.
    pub fn claude(clock: Arc<dyn Clock>, script: MockScript) -> Self {
        Self::new(
            MOCK_CLAUDE_ID,
            "Mock Claude (simulated)",
            clock,
            Arc::new(demo::playbook()),
            script,
        )
    }

    /// "Mock Codex": a simulated agent standing in for OpenAI Codex.
    pub fn codex(clock: Arc<dyn Clock>, script: MockScript) -> Self {
        Self::new(
            MOCK_CODEX_ID,
            "Mock Codex (simulated)",
            clock,
            Arc::new(demo::playbook()),
            script,
        )
    }

    pub fn set_availability(&self, availability: Availability) {
        if let Ok(mut a) = self.availability.lock() {
            *a = availability;
        }
    }

    pub fn log(&self) -> MockLog {
        self.shared
            .log
            .lock()
            .map(|l| l.clone())
            .unwrap_or_default()
    }
}

#[async_trait]
impl AgentAdapter for MockAgent {
    fn descriptor(&self) -> &AgentDescriptor {
        &self.descriptor
    }

    async fn availability(&self) -> Availability {
        self.availability
            .lock()
            .map(|a| a.clone())
            .unwrap_or(Availability::Unavailable {
                reason: "mock state poisoned".into(),
            })
    }

    async fn quota_snapshot(&self) -> Vec<QuotaSignal> {
        // Mock telemetry is only produced by scripted faults during a run.
        Vec::new()
    }

    async fn assurance(
        &self,
        _workspace: &std::path::Path,
    ) -> continuum_core::capability::Assurance {
        let call = self
            .assurance_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        match (&self.assurance_later, call) {
            (Some(later), n) if n > 0 => later.clone(),
            _ => self.assurance.clone(),
        }
    }

    async fn start(&self, request: ExecutionRequest) -> Result<AgentRun, AdapterError> {
        let availability = self.availability().await;
        if availability != Availability::Available {
            return Err(AdapterError::Unavailable(availability.describe()));
        }
        let (event_tx, event_rx) = mpsc::channel(64);
        let (control_tx, control_rx) = mpsc::channel(16);
        self.shared.with_log(|log| {
            log.runs += 1;
            log.received_pending.push(
                request
                    .pending_subtasks
                    .iter()
                    .map(|s| s.id.clone())
                    .collect(),
            );
            log.writers.push(request.writer.clone());
            log.contexts.push(request.context.clone());
        });
        let runner = Runner {
            agent_id: self.descriptor.id.clone(),
            shared: Arc::clone(&self.shared),
            events: event_tx,
            control: control_rx,
            writer: request.writer.clone(),
        };
        // Mock agents run in-process and can only write through the fenced
        // writer, so once their task has ended nothing else can touch the
        // workspace.
        let completion = tokio::spawn(async move {
            runner.run(request).await;
            continuum_core::ExecutionSafety::Safe
        });
        Ok(AgentRun {
            events: event_rx,
            control: control_tx,
            completion,
        })
    }
}

enum Boundary {
    Proceed,
    Stop,
    Cancel,
    Gone,
}

struct Runner {
    agent_id: AgentId,
    shared: Arc<Shared>,
    events: mpsc::Sender<AgentEvent>,
    control: mpsc::Receiver<ControlSignal>,
    writer: GuardedWriter,
}

impl Runner {
    async fn run(mut self, request: ExecutionRequest) {
        for subtask in &request.pending_subtasks {
            match self.boundary() {
                Boundary::Proceed => {}
                Boundary::Stop => {
                    self.stop(StopReason::GracefulStop).await;
                    return;
                }
                Boundary::Cancel => {
                    self.stop(StopReason::Cancelled).await;
                    return;
                }
                Boundary::Gone => return,
            }
            if !self
                .fire(&MockTrigger::BeforeSubtask(subtask.id.clone()))
                .await
            {
                return;
            }
            if !self
                .emit(AgentEvent::SubtaskStarted {
                    subtask: subtask.id.clone(),
                })
                .await
            {
                return;
            }
            let Some(actions) = self.shared.playbook.actions(&subtask.id).map(<[_]>::to_vec) else {
                let message = format!("[MOCK] no playbook entry for subtask `{}`", subtask.id);
                self.emit(AgentEvent::ErrorObserved {
                    message: message.clone(),
                })
                .await;
                self.stop(StopReason::Crashed { message }).await;
                return;
            };
            for (index, action) in actions.iter().enumerate() {
                if !self.perform(action).await {
                    return;
                }
                if index == 0
                    && !self
                        .fire(&MockTrigger::DuringSubtask(subtask.id.clone()))
                        .await
                {
                    return;
                }
            }
            if !self
                .emit(AgentEvent::SubtaskCompleted {
                    subtask: subtask.id.clone(),
                })
                .await
            {
                return;
            }
            self.shared
                .with_log(|log| log.completed.push(subtask.id.clone()));
            if !self
                .fire(&MockTrigger::AfterSubtask(subtask.id.clone()))
                .await
            {
                return;
            }
            if !self.shared.step_delay.is_zero() {
                tokio::time::sleep(self.shared.step_delay).await;
            }
        }
        self.stop(StopReason::Completed).await;
    }

    async fn emit(&self, event: AgentEvent) -> bool {
        self.events.send(event).await.is_ok()
    }

    async fn stop(&self, reason: StopReason) {
        let _ = self.events.send(AgentEvent::Stopped { reason }).await;
    }

    /// Drains pending control messages at a safe boundary.
    fn boundary(&mut self) -> Boundary {
        let mut outcome = Boundary::Proceed;
        loop {
            match self.control.try_recv() {
                Ok(ControlSignal::RequestGracefulStop) if !self.shared.ignores_graceful_stop => {
                    outcome = Boundary::Stop;
                }
                Ok(ControlSignal::Cancel) => return Boundary::Cancel,
                Ok(_) => {}
                Err(mpsc::error::TryRecvError::Empty) => return outcome,
                Err(mpsc::error::TryRecvError::Disconnected) => return Boundary::Gone,
            }
        }
    }

    /// Waits for the orchestrator's reply to a quota signal.
    async fn await_reply(&mut self) -> bool {
        loop {
            match self.control.recv().await {
                Some(ControlSignal::Ack) => return true,
                Some(ControlSignal::RequestGracefulStop) => {
                    if self.shared.ignores_graceful_stop {
                        return true;
                    }
                    self.stop(StopReason::GracefulStop).await;
                    return false;
                }
                Some(ControlSignal::Cancel) => {
                    self.stop(StopReason::Cancelled).await;
                    return false;
                }
                Some(ControlSignal::ApprovalDecision { .. }) => {}
                None => return false,
            }
        }
    }

    async fn fire(&mut self, trigger: &MockTrigger) -> bool {
        for fault in self.shared.take_faults(trigger) {
            if !self.apply(fault).await {
                return false;
            }
        }
        true
    }

    async fn apply(&mut self, fault: MockFault) -> bool {
        let now = self.shared.clock.now_ms();
        match fault {
            MockFault::UsageReading {
                window,
                used_percent,
                resets_in_ms,
            } => {
                let reading = UsageWindowReading {
                    window,
                    used_percent: Some(used_percent),
                    window_minutes: None,
                    resets_at: Some(now + resets_in_ms),
                    provenance: Provenance::Confirmed,
                    source: TelemetrySource::Mock,
                    observed_at: now,
                };
                let signal = QuotaSignal::Reading { reading };
                self.emit(AgentEvent::Quota { signal }).await && self.await_reply().await
            }
            MockFault::UsageWarning {
                window,
                resets_in_ms,
            } => {
                let signal = QuotaSignal::Warning {
                    window,
                    resets_at: resets_in_ms.map(|d| now + d),
                    source: TelemetrySource::Mock,
                    observed_at: now,
                };
                self.emit(AgentEvent::Quota { signal }).await && self.await_reply().await
            }
            MockFault::TelemetryUnavailable => {
                let signal = QuotaSignal::TelemetryUnavailable {
                    source: TelemetrySource::Mock,
                    observed_at: now,
                };
                self.emit(AgentEvent::Quota { signal }).await && self.await_reply().await
            }
            MockFault::UsageLimitReached {
                window,
                resets_in_ms,
            } => {
                let resets_at = resets_in_ms.map(|d| now + d);
                let signal = QuotaSignal::LimitReached {
                    window: window.clone(),
                    resets_at,
                    source: TelemetrySource::Mock,
                    observed_at: now,
                };
                self.emit(AgentEvent::Quota { signal }).await;
                self.stop(StopReason::UsageLimitReached { window, resets_at })
                    .await;
                false
            }
            MockFault::Crash => false,
            MockFault::TamperFile { path, contents } => {
                let target = self.writer.workspace_root().join(path);
                if let Err(e) = std::fs::write(&target, contents) {
                    self.emit(AgentEvent::ErrorObserved {
                        message: format!("[MOCK] tamper failed: {e}"),
                    })
                    .await;
                }
                true
            }
            MockFault::StallUntilKilled => loop {
                match self.control.recv().await {
                    Some(ControlSignal::Cancel) => {
                        self.stop(StopReason::Cancelled).await;
                        return false;
                    }
                    Some(_) => {}
                    None => return false,
                }
            },
        }
    }

    async fn perform(&mut self, action: &MockAction) -> bool {
        match action {
            MockAction::Write { path, contents } => {
                match self.writer.write(path, contents.as_bytes()) {
                    Ok(sha256) => {
                        self.emit(AgentEvent::FileWritten {
                            path: path.clone(),
                            sha256,
                        })
                        .await
                    }
                    Err(e) => {
                        let message = format!("write to `{path}` rejected: {e}");
                        self.emit(AgentEvent::ErrorObserved {
                            message: message.clone(),
                        })
                        .await;
                        self.stop(StopReason::Crashed { message }).await;
                        false
                    }
                }
            }
            MockAction::Command {
                program,
                args,
                requires_approval,
                external_side_effect,
                exit_code,
                output,
            } => {
                if *requires_approval {
                    let id = ApprovalId::new(generate_id("appr"));
                    let request = ApprovalRequest {
                        id: id.clone(),
                        action: ActionClass::RunCommand {
                            program: program.clone(),
                            args: args.clone(),
                        },
                        rationale: "[MOCK] verify the change compiles and tests pass".into(),
                        // Mocks run in-process: their context is the workspace and a
                        // fixed "simulated" environment.
                        context: Some(continuum_core::ApprovalContext {
                            provider: self.agent_id.clone(),
                            working_directory: self.writer.workspace_root().display().to_string(),
                            sandbox: "in-process".into(),
                            environment: "simulated".into(),
                            policy: String::new(),
                        }),
                        operation: None,
                    };
                    if !self
                        .emit(AgentEvent::ApprovalRequested {
                            request: Box::new(request),
                        })
                        .await
                    {
                        return false;
                    }
                    if !self.await_approval(&id, program).await {
                        return false;
                    }
                }
                self.emit(AgentEvent::CommandExecuted {
                    program: program.clone(),
                    args: args.clone(),
                    exit_code: *exit_code,
                    output_excerpt: format!("[MOCK] {output}"),
                    external_side_effect: *external_side_effect,
                })
                .await
            }
            MockAction::Test {
                suite,
                passed,
                failed,
            } => {
                self.emit(AgentEvent::TestResult {
                    suite: suite.clone(),
                    passed: *passed,
                    failed: *failed,
                })
                .await
            }
            MockAction::Operation {
                observation,
                events,
            } => {
                for event in events {
                    if !self
                        .emit(AgentEvent::Operation {
                            observation: Box::new(observation.clone()),
                            event: event.clone(),
                        })
                        .await
                    {
                        return false;
                    }
                }
                true
            }
            MockAction::Decision(summary) => {
                self.emit(AgentEvent::DecisionRecorded {
                    summary: summary.clone(),
                })
                .await
            }
        }
    }

    async fn await_approval(&mut self, id: &ApprovalId, program: &str) -> bool {
        loop {
            match self.control.recv().await {
                Some(ControlSignal::ApprovalDecision { id: got, decision }) if &got == id => {
                    return match decision {
                        Decision::Approve => true,
                        Decision::Deny => {
                            self.stop(StopReason::Blocked {
                                reason: format!("user denied running `{program}`"),
                            })
                            .await;
                            false
                        }
                    };
                }
                Some(ControlSignal::RequestGracefulStop) if !self.shared.ignores_graceful_stop => {
                    self.stop(StopReason::GracefulStop).await;
                    return false;
                }
                Some(ControlSignal::Cancel) => {
                    self.stop(StopReason::Cancelled).await;
                    return false;
                }
                Some(_) => {}
                None => return false,
            }
        }
    }
}
