//! Real OpenAI Codex adapter over `codex app-server` (JSON-RPC 2.0 on stdio).
//!
//! Verified against codex-cli 0.149.1 on 2026-12-09. The user signs in with
//! their own ChatGPT account through Codex itself (`codex login`). Continuum
//! never reads or handles credentials.
//!
//! Mapping:
//! - one Continuum subtask = one Codex turn on a single thread;
//! - safe boundary = `turn/completed`; a graceful stop waits for it;
//! - cancel = `turn/interrupt`, then the process is killed;
//! - usage = `account/rateLimits/read` + `account/rateLimits/updated`
//!   (confirmed percentages for the 5-hour and weekly windows);
//! - limit hit = error code `usageLimitExceeded` → reactive failover;
//! - approvals = server requests answered with the user's decision;
//! - file changes = on-disk snapshot diff after every turn.

pub mod desk;
pub mod mapping;
mod rpc;

use crate::process::{
    finalize_execution, prepare_agent_command, process_started_event, ChangeTracker,
};
use crate::{
    discovery, AdapterError, AgentAdapter, AgentDescriptor, AgentKind, AgentRun, Availability,
    Capabilities, ExecutionRequest,
};
use async_trait::async_trait;
use continuum_core::capability::{
    Assurance, EscalationHandling, ExecutionMode, IntegrationStatus, Interruption, Verification,
    WorkspaceChanges, WriteConfinement,
};
use continuum_core::operation::OperationEvent;
use continuum_core::{
    generate_id, AgentEvent, AgentId, ApprovalId, ApprovalRequest, Clock, ControlSignal, Decision,
    ExecutionSafety, QuotaSignal, StopReason, TelemetryCapability, TelemetrySource,
    UsageWindowReading,
};
use continuum_supervisor::{SupervisedProcess, TerminationPolicy};
use rpc::{Incoming, RpcClient};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::process::Command;
use tokio::sync::mpsc;

pub const CODEX_ID: &str = "codex";

pub struct CodexAdapter {
    descriptor: AgentDescriptor,
    clock: Arc<dyn Clock>,
    /// Last probe result and when it was taken (probing starts a process).
    probe_cache: tokio::sync::Mutex<Option<(std::time::Instant, CodexProbe)>>,
}

/// What a read-only probe of `codex app-server` reports. No model call is
/// made and nothing is written to the user's Codex history.
#[derive(Clone, Debug)]
pub struct CodexProbe {
    pub readings: Vec<UsageWindowReading>,
    pub assurance: Assurance,
    /// The models Codex offers (empty if it didn't say).
    pub models: Vec<continuum_core::models::ModelInfo>,
}

const PROBE_TTL: Duration = Duration::from_secs(30);

impl CodexAdapter {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            descriptor: AgentDescriptor {
                id: AgentId::new(CODEX_ID),
                display_name: "Codex".into(),
                kind: AgentKind::Codex,
                simulated: false,
                capabilities: Self::capabilities(),
            },
            clock,
            probe_cache: tokio::sync::Mutex::new(None),
        }
    }

    fn executable() -> Option<PathBuf> {
        discovery::find_on_path("codex")
    }

    /// Reads current usage without starting any work.
    /// The capability matrix entry for Codex. Evidence: live tests against
    /// codex-cli 0.175.0 and OpenAI's app-server documentation.
    pub fn capabilities() -> Capabilities {
        Capabilities {
            integration: IntegrationStatus::Permitted {
                basis: "OpenAI documents codex app-server for \"a deep integration inside your own product\" \
                        (learn.chatgpt.com/docs/app-server, read 2026-12-09). Continuum drives the user's own \
                        signed-in Codex CLI and never handles tokens."
                    .into(),
            },
            auth_check: "`account/read` (account type) and `account/rateLimits/read` (credits)".into(),
            quota_telemetry: TelemetryCapability::Percentages,
            streaming: true,
            interruption: Interruption::Protocol,
            graceful_stop: true,
            write_confinement: WriteConfinement::OsSandbox,
            escalations: EscalationHandling::RoutedToUser,
            workspace_changes: WorkspaceChanges::AutoApproved,
            execution_modes: vec![ExecutionMode::PersistentSession],
            verification: Verification::Live,
        }
    }

    /// Read-only probe (cached briefly): usage windows plus sign-in and
    /// billing assurance.
    pub async fn probe(&self) -> Result<CodexProbe, String> {
        let mut cache = self.probe_cache.lock().await;
        if let Some((at, probe)) = cache.as_ref() {
            if at.elapsed() < PROBE_TTL {
                return Ok(probe.clone());
            }
        }
        let exe = Self::executable().ok_or("Codex is not installed")?;
        let cwd = std::env::temp_dir();
        let (mut process, rpc, _incoming) = spawn_app_server(&exe, &cwd)?;
        let result = async {
            initialize(&rpc).await?;
            let account = rpc.request("account/read", json!({})).await?;
            let limits = rpc
                .request("account/rateLimits/read", Value::Null)
                .await
                .ok();
            // The model catalog (no model is run).
            let models = rpc.request("model/list", json!({})).await.ok();
            Ok::<_, String>((account, limits, models))
        }
        .await;
        let _ = process.terminate(TerminationPolicy::default()).await;
        let (account, limits, models) = result?;
        let probe = CodexProbe {
            readings: limits
                .as_ref()
                .map(|l| mapping::readings(l, self.clock.now_ms()))
                .unwrap_or_default(),
            assurance: mapping::assurance(&account, limits.as_ref()),
            models: models
                .as_ref()
                .map(continuum_core::models::codex_models)
                .unwrap_or_default(),
        };
        *cache = Some((std::time::Instant::now(), probe.clone()));
        Ok(probe)
    }

    /// Reads current usage without starting any work.
    pub async fn read_usage(&self) -> Result<Vec<UsageWindowReading>, String> {
        self.probe().await.map(|p| p.readings)
    }

    /// The models this Codex offers (its app server's `model/list`).
    pub async fn list_models(&self) -> Result<Vec<continuum_core::models::ModelInfo>, String> {
        self.probe().await.map(|p| p.models)
    }
}

/// Starts `codex app-server` as a supervised process group. Only spawning is
/// done here; once this returns, the caller owns the process and must
/// finalize it.
fn spawn_app_server(
    exe: &Path,
    cwd: &Path,
) -> Result<(SupervisedProcess, Arc<RpcClient>, mpsc::Receiver<Incoming>), String> {
    let mut command = Command::new(exe);
    command
        .arg("app-server")
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    prepare_agent_command(&mut command, exe);
    let mut process = SupervisedProcess::spawn(&mut command)
        .map_err(|e| format!("could not start codex: {e}"))?;
    let stdin = process
        .child_mut()
        .stdin
        .take()
        .ok_or("codex stdin unavailable")?;
    let stdout = process
        .child_mut()
        .stdout
        .take()
        .ok_or("codex stdout unavailable")?;
    let (rpc, incoming) = RpcClient::start(stdin, stdout);
    Ok((process, rpc, incoming))
}

async fn initialize(rpc: &RpcClient) -> Result<(), String> {
    rpc.request(
        "initialize",
        json!({ "clientInfo": { "name": "continuum", "title": "Continuum", "version": env!("CARGO_PKG_VERSION") } }),
    )
    .await?;
    rpc.notify("initialized", None).await
}

#[async_trait]
impl AgentAdapter for CodexAdapter {
    fn descriptor(&self) -> &AgentDescriptor {
        &self.descriptor
    }

    async fn availability(&self) -> Availability {
        let Some(exe) = Self::executable() else {
            return Availability::NotInstalled;
        };
        let mut command = Command::new(&exe);
        command
            .args(["login", "status"])
            .stdin(Stdio::null())
            .kill_on_drop(true);
        prepare_agent_command(&mut command, &exe);
        let status = command.output();
        match tokio::time::timeout(Duration::from_secs(15), status).await {
            Ok(Ok(out)) => {
                let text = format!(
                    "{}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
                if out.status.success() && text.contains("ChatGPT") {
                    Availability::Available
                } else if text.contains("API key") {
                    // Never use per-use API billing.
                    Availability::Unavailable {
                        reason: "signed in with an API key; sign in with ChatGPT instead (`codex login`)".into(),
                    }
                } else {
                    Availability::NotAuthenticated
                }
            }
            Ok(Err(e)) => Availability::Unavailable {
                reason: format!("could not run codex: {e}"),
            },
            Err(_) => Availability::Unavailable {
                reason: "codex did not answer".into(),
            },
        }
    }

    async fn assurance_fresh(&self, workspace: &Path) -> Assurance {
        *self.probe_cache.lock().await = None;
        self.assurance(workspace).await
    }

    async fn assurance(&self, _workspace: &Path) -> Assurance {
        match self.probe().await {
            Ok(probe) => probe.assurance,
            Err(e) => {
                Assurance::unverified(format!("could not ask Codex how it is signed in: {e}"))
            }
        }
    }

    async fn quota_snapshot(&self) -> Vec<QuotaSignal> {
        match self.read_usage().await {
            Ok(readings) => readings
                .into_iter()
                .map(|reading| QuotaSignal::Reading { reading })
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    async fn start(&self, request: ExecutionRequest) -> Result<AgentRun, AdapterError> {
        let exe = Self::executable()
            .ok_or_else(|| AdapterError::Unavailable("Codex is not installed".into()))?;
        let (event_tx, event_rx) = mpsc::channel(256);
        let (control_tx, control_rx) = mpsc::channel(64);
        let clock = Arc::clone(&self.clock);
        let completion = tokio::spawn(run(exe, clock, request, event_tx, control_rx));
        Ok(AgentRun {
            events: event_rx,
            control: control_tx,
            completion,
        })
    }
}

enum TurnEnd {
    Completed,
    Cancelled,
    LimitReached,
    Failed(String),
    ProcessGone,
    OrchestratorGone,
}

struct Session {
    process: SupervisedProcess,
    /// Context for approval requests from this run (provider, workspace,
    /// sandbox, environment digest).
    approval_base: continuum_core::ApprovalContext,
    rpc: Arc<RpcClient>,
    events: mpsc::Sender<AgentEvent>,
    clock: Arc<dyn Clock>,
    approvals: HashMap<ApprovalId, Value>,
    stop_after_turn: bool,
    cancel_requested: bool,
    readings: HashMap<String, UsageWindowReading>,
    /// The sandbox Codex reported for this thread (ledger evidence).
    sandbox: Option<continuum_core::operation::SandboxEvidence>,
}

async fn run(
    exe: PathBuf,
    clock: Arc<dyn Clock>,
    request: ExecutionRequest,
    events: mpsc::Sender<AgentEvent>,
    mut control: mpsc::Receiver<ControlSignal>,
) -> ExecutionSafety {
    let root = request.writer.workspace_root().to_path_buf();
    let mut tracker = ChangeTracker::new(&root);
    let (process, rpc, mut incoming) = match spawn_app_server(&exe, &root) {
        Ok(parts) => parts,
        Err(message) => {
            // Nothing was started, so nothing can still be running.
            let _ = events
                .send(AgentEvent::Stopped {
                    reason: StopReason::Crashed { message },
                })
                .await;
            return ExecutionSafety::Safe;
        }
    };
    let _ = events
        .send(process_started_event(&process, "codex app-server"))
        .await;
    let mut session = Session {
        approval_base: continuum_core::ApprovalContext {
            provider: AgentId::new(CODEX_ID),
            working_directory: root.display().to_string(),
            sandbox: "workspace-write; approvals on-request".into(),
            environment: crate::process::environment_digest(&exe),
            policy: String::new(),
        },
        process,
        rpc,
        events: events.clone(),
        clock,
        approvals: HashMap::new(),
        stop_after_turn: false,
        cancel_requested: false,
        readings: HashMap::new(),
        sandbox: None,
    };
    let reason = session
        .drive(&request, &root, &mut incoming, &mut control, &mut tracker)
        .await;
    // Stop and verify before reporting anything final: the orchestrator must
    // not hand the workspace on while Codex or its commands may still write.
    let safety = finalize_execution(&mut session.process, &root).await;
    tracker.flush(&events).await;
    if let Some(reason) = reason {
        let _ = events.send(AgentEvent::Stopped { reason }).await;
    }
    safety
}

impl Session {
    /// Refuses to run unless Codex is signed in with a ChatGPT account, so
    /// work is never billed per use. Uses the documented `account/read`.
    async fn subscription_problem(&self) -> Option<String> {
        match self.rpc.request("account/read", json!({})).await {
            Ok(v) => match v.pointer("/account/type").and_then(Value::as_str) {
                Some("chatgpt") => None,
                Some(other) => Some(format!(
                    "Codex is signed in with `{other}` rather than a ChatGPT subscription. Continuum will not use it, to avoid per-use charges. Run `codex login` and choose ChatGPT."
                )),
                None => Some("Codex is not signed in. Run `codex login`.".into()),
            },
            Err(e) => Some(format!("could not confirm Codex sign-in: {e}")),
        }
    }

    async fn emit(&self, event: AgentEvent) {
        let _ = self.events.send(event).await;
    }

    async fn emit_readings(&mut self, payload: &Value) {
        for reading in mapping::readings(payload, self.clock.now_ms()) {
            self.readings
                .insert(reading.window.clone(), reading.clone());
            self.emit(AgentEvent::Quota {
                signal: QuotaSignal::Reading { reading },
            })
            .await;
        }
    }

    /// Returns the stop reason, or `None` if the orchestrator went away.
    async fn drive(
        &mut self,
        request: &ExecutionRequest,
        root: &Path,
        incoming: &mut mpsc::Receiver<Incoming>,
        control: &mut mpsc::Receiver<ControlSignal>,
        tracker: &mut ChangeTracker,
    ) -> Option<StopReason> {
        if let Err(message) = initialize(&self.rpc).await {
            return Some(StopReason::Crashed { message });
        }
        if let Some(problem) = self.subscription_problem().await {
            self.emit(AgentEvent::ErrorObserved {
                message: problem.clone(),
            })
            .await;
            return Some(StopReason::Crashed { message: problem });
        }
        if let Ok(limits) = self
            .rpc
            .request("account/rateLimits/read", Value::Null)
            .await
        {
            self.emit_readings(&limits).await;
        }
        let thread = match self
            .rpc
            .request(
                "thread/start",
                json!({
                    "cwd": root.to_string_lossy(),
                    "approvalPolicy": "on-request",
                    "sandbox": "workspace-write",
                    "model": request.model.model,
                }),
            )
            .await
        {
            Ok(v) => v,
            Err(message) => return Some(StopReason::Crashed { message }),
        };
        // A config.toml can point Codex at another model provider (possibly
        // billed per use). Only the OpenAI provider, used with the ChatGPT
        // sign-in checked above, is accepted.
        let provider = thread
            .get("modelProvider")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        if provider != "openai" {
            let message = format!(
                "Codex is configured to use the `{provider}` model provider. Continuum only runs Codex through your ChatGPT plan (provider `openai`)."
            );
            self.emit(AgentEvent::ErrorObserved {
                message: message.clone(),
            })
            .await;
            return Some(StopReason::Crashed { message });
        }
        let Some(thread_id) = thread
            .pointer("/thread/id")
            .and_then(Value::as_str)
            .map(str::to_owned)
        else {
            return Some(StopReason::Crashed {
                message: "codex did not return a thread id".into(),
            });
        };
        // What Codex says it applied, not what was asked for. Missing
        // evidence leaves every operation's scope unknown.
        self.sandbox = mapping::sandbox_evidence(&thread);

        for (index, subtask) in request.pending_subtasks.iter().enumerate() {
            if !self.drain_control(control).await {
                return None;
            }
            if self.cancel_requested {
                return Some(StopReason::Cancelled);
            }
            if self.stop_after_turn {
                return Some(StopReason::GracefulStop);
            }
            self.emit(AgentEvent::SubtaskStarted {
                subtask: subtask.id.clone(),
            })
            .await;
            let prompt = if index == 0 {
                format!(
                    "{}\n\n## Your task now\n{}",
                    request.context.render_prompt(),
                    subtask.title
                )
            } else {
                subtask.title.clone()
            };
            let turn = match self
                .rpc
                .request(
                    "turn/start",
                    turn_params(&thread_id, &prompt, &request.model),
                )
                .await
            {
                Ok(v) => v,
                Err(message) => return Some(StopReason::Crashed { message }),
            };
            let turn_id = turn
                .pointer("/turn/id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let end = self
                .await_turn(&thread_id, &turn_id, incoming, control)
                .await;
            tracker.flush(&self.events).await;
            match end {
                TurnEnd::Completed => {
                    self.emit(AgentEvent::SubtaskCompleted {
                        subtask: subtask.id.clone(),
                    })
                    .await;
                }
                TurnEnd::Cancelled => return Some(StopReason::Cancelled),
                TurnEnd::LimitReached => {
                    let worst = self
                        .readings
                        .values()
                        .max_by(|a, b| {
                            a.used_percent
                                .partial_cmp(&b.used_percent)
                                .unwrap_or(std::cmp::Ordering::Equal)
                        })
                        .cloned();
                    let window = worst.as_ref().map(|r| r.window.clone());
                    let resets_at = worst.and_then(|r| r.resets_at);
                    self.emit(AgentEvent::Quota {
                        signal: QuotaSignal::LimitReached {
                            window: window.clone(),
                            resets_at,
                            source: TelemetrySource::Provider,
                            observed_at: self.clock.now_ms(),
                        },
                    })
                    .await;
                    return Some(StopReason::UsageLimitReached { window, resets_at });
                }
                TurnEnd::Failed(message) => {
                    self.emit(AgentEvent::ErrorObserved {
                        message: message.clone(),
                    })
                    .await;
                    return Some(StopReason::Crashed { message });
                }
                TurnEnd::ProcessGone => {
                    return Some(StopReason::Crashed {
                        message: "codex app-server exited unexpectedly".into(),
                    })
                }
                TurnEnd::OrchestratorGone => return None,
            }
        }
        Some(StopReason::Completed)
    }

    /// Handles queued control messages without blocking. `false` if the
    /// orchestrator has gone away.
    async fn drain_control(&mut self, control: &mut mpsc::Receiver<ControlSignal>) -> bool {
        loop {
            match control.try_recv() {
                Ok(signal) => self.handle_control(signal, None).await,
                Err(mpsc::error::TryRecvError::Empty) => return true,
                Err(mpsc::error::TryRecvError::Disconnected) => return false,
            }
        }
    }

    async fn handle_control(&mut self, signal: ControlSignal, turn: Option<(&str, &str)>) {
        match signal {
            ControlSignal::Ack => {}
            ControlSignal::RequestGracefulStop => self.stop_after_turn = true,
            ControlSignal::Cancel => {
                self.cancel_requested = true;
                if let Some((thread_id, turn_id)) = turn {
                    let _ = self
                        .rpc
                        .request(
                            "turn/interrupt",
                            json!({ "threadId": thread_id, "turnId": turn_id }),
                        )
                        .await;
                }
            }
            ControlSignal::ApprovalDecision { id, decision } => {
                if let Some(rpc_id) = self.approvals.remove(&id) {
                    let answer = match decision {
                        Decision::Approve => "accept",
                        Decision::Deny => "decline",
                    };
                    let _ = self
                        .rpc
                        .respond(rpc_id, json!({ "decision": answer }))
                        .await;
                }
            }
        }
    }

    async fn await_turn(
        &mut self,
        thread_id: &str,
        turn_id: &str,
        incoming: &mut mpsc::Receiver<Incoming>,
        control: &mut mpsc::Receiver<ControlSignal>,
    ) -> TurnEnd {
        let mut limit_seen = false;
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        loop {
            tokio::select! {
                _ = tick.tick() => {
                    // Track descendants (e.g. shell commands) while they run.
                    let _ = self.process.refresh();
                }
                message = incoming.recv() => {
                    let Some(message) = message else { return TurnEnd::ProcessGone };
                    match message {
                        Incoming::Notification { method, params } => match method.as_str() {
                            "item/started" => {
                                if let Some(item) = params.get("item") {
                                    // Observed after Codex began it: Codex
                                    // dispatches sandboxed operations itself.
                                    if let Some(observation) = mapping::operation_for_item(item, thread_id, self.sandbox.as_ref()) {
                                        self.emit(AgentEvent::Operation { observation: Box::new(observation), event: OperationEvent::Started }).await;
                                    }
                                }
                            }
                            "item/completed" => {
                                if let Some(item) = params.get("item") {
                                    if let (Some(observation), Some(event)) = (
                                        mapping::operation_for_item(item, thread_id, self.sandbox.as_ref()),
                                        mapping::finish_for_item(item),
                                    ) {
                                        self.emit(AgentEvent::Operation { observation: Box::new(observation), event }).await;
                                    }
                                    for event in mapping::events_for_item(item) {
                                        self.emit(event).await;
                                    }
                                }
                            }
                            "account/rateLimits/updated" => self.emit_readings(&params).await,
                            "error" => {
                                if params.get("error").is_some_and(mapping::is_usage_limit) {
                                    limit_seen = true;
                                }
                            }
                            "turn/completed" => {
                                let Some(turn) = params.get("turn") else { continue };
                                if turn.get("id").and_then(Value::as_str) != Some(turn_id) {
                                    continue;
                                }
                                let status = turn.get("status").and_then(Value::as_str).unwrap_or_default();
                                let error = turn.get("error").cloned().unwrap_or(Value::Null);
                                return match status {
                                    "completed" => TurnEnd::Completed,
                                    "interrupted" if self.cancel_requested => TurnEnd::Cancelled,
                                    _ if limit_seen || mapping::is_usage_limit(&error) => TurnEnd::LimitReached,
                                    _ => TurnEnd::Failed(
                                        error
                                            .get("message")
                                            .and_then(Value::as_str)
                                            .map(str::to_owned)
                                            .unwrap_or_else(|| format!("turn ended with status `{status}`")),
                                    ),
                                };
                            }
                            _ => {}
                        },
                        Incoming::Request { id, method, params } => {
                            match mapping::approval_action(&method, &params, &self.approval_base) {
                                Some((action, rationale, context)) => {
                                    let approval_id = ApprovalId::new(generate_id("appr"));
                                    self.approvals.insert(approval_id.clone(), id);
                                    self.emit(AgentEvent::ApprovalRequested {
                                        request: Box::new(ApprovalRequest {
                                            id: approval_id,
                                            action,
                                            rationale,
                                            context,
                                            operation: mapping::operation_for_approval(&method, &params, self.sandbox.as_ref()).map(Box::new),
                                        }),
                                    })
                                    .await;
                                }
                                None => {
                                    let _ = self.rpc.respond_error(id, "not supported by Continuum").await;
                                }
                            }
                        }
                    }
                }
                signal = control.recv() => {
                    match signal {
                        Some(signal) => self.handle_control(signal, Some((thread_id, turn_id))).await,
                        None => {
                            let _ = self
                                .rpc
                                .request("turn/interrupt", json!({ "threadId": thread_id, "turnId": turn_id }))
                                .await;
                            return TurnEnd::OrchestratorGone;
                        }
                    }
                }
            }
        }
    }
}

/// `turn/start` parameters: the prompt, plus the screen's reasoning effort
/// when one is set (Codex keeps its own default otherwise).
fn turn_params(thread_id: &str, prompt: &str, model: &continuum_core::models::ModelPick) -> Value {
    let mut params =
        json!({ "threadId": thread_id, "input": [{ "type": "text", "text": prompt }] });
    if let Some(effort) = &model.effort {
        params["effort"] = json!(effort);
    }
    if let Some(m) = &model.model {
        params["model"] = json!(m);
    }
    params
}
