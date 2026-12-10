//! Claude Code adapter. **EXPERIMENTAL and NOT YET VERIFIED.**
//!
//! Drives the user's own, unmodified `claude` CLI in headless mode
//! (`claude -p … --output-format stream-json --verbose`). The user installs
//! Claude Code and signs in through Anthropic's own flow; Continuum never
//! touches credentials and never uses `--bare` or API keys.
//!
//! Policy status (re-checked 2026-12-10): Anthropic's published guidance
//! doesn't permit a third-party app to send requests through a user's Pro or
//! Max plan on their behalf, and the Agent SDK overview says third-party
//! developers may not offer claude.ai login or rate limits for their products
//! "unless previously approved". Execution therefore stays blocked
//! ([`INTEGRATION_BLOCKER`]) pending Anthropic's written approval. See
//! `docs/PROVIDER_INTEGRATIONS.md`.
//!
//! The stream format below follows Anthropic's headless docs. Rate-limit
//! events come from community reports and have not been checked against a
//! live run, because this adapter has never been run against the real CLI.
//!
//! Mapping:
//! - one Continuum subtask = one `claude -p` invocation; later subtasks
//!   continue the same session with `--resume <session_id>`;
//! - safe boundary = the end of an invocation (`result` message);
//! - cancel = SIGINT to the process, then kill;
//! - edits are allowed inside the workspace (`--permission-mode acceptEdits`);
//!   other risky tools are refused by Claude Code's own permission system;
//! - file changes = on-disk snapshot diff after every invocation.

pub mod auth;
pub mod stream;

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
use continuum_core::{
    AgentEvent, AgentId, Clock, ControlSignal, ExecutionSafety, QuotaSignal, StopReason,
    TelemetryCapability, TelemetrySource,
};
use continuum_supervisor::SupervisedProcess;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use stream::StreamItem;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc;

pub const CLAUDE_ID: &str = "claude-code";

/// Prompts beyond this size are trimmed from the context section.
const MAX_PROMPT_CHARS: usize = 120_000;

pub struct ClaudeCodeAdapter {
    descriptor: AgentDescriptor,
    clock: Arc<dyn Clock>,
}

/// Why automatic Claude execution is blocked. Based on Anthropic's legal and
/// compliance page (read 2026-12-10). It allows products to run the
/// unmodified Claude Code binary under the Commercial Terms with each user
/// signing in themselves, but it does not permit third-party developers to
/// route requests through Free, Pro, Max or Ultra plan credentials on their
/// users' behalf, and it points developers (Agent SDK included) to API keys
/// or a cloud provider. Continuum's automatic handoff writes the prompt and
/// sends it to `claude -p` itself, which that page doesn't clearly allow.
/// The manual route ("Copy and open Claude Code") opens the official CLI for
/// the user to drive, and stays available.
pub const INTEGRATION_BLOCKER: &str = "Anthropic doesn't permit apps to send requests through your Pro or Max \
plan on your behalf, so Continuum won't run Claude Code for you until Anthropic confirms it's allowed. You can still \
work in Claude Code yourself: in a project, click \"Continue elsewhere\", then \"Copy and open Claude Code\".";

impl ClaudeCodeAdapter {
    /// The capability matrix entry for Claude Code (from documentation; the
    /// adapter has not been exercised against the real CLI).
    pub fn capabilities() -> Capabilities {
        Capabilities {
            integration: IntegrationStatus::Unconfirmed {
                reason: INTEGRATION_BLOCKER.into(),
            },
            auth_check: "`claude auth status` (authMethod, apiProvider)".into(),
            quota_telemetry: TelemetryCapability::WarningsOnly,
            streaming: true,
            interruption: Interruption::Signal,
            graceful_stop: true,
            // Not an OS sandbox: Claude Code's own permission system.
            write_confinement: WriteConfinement::PermissionSystem,
            // In `-p` mode, actions needing approval are denied (nothing is
            // routed to Continuum yet).
            escalations: EscalationHandling::Denied,
            // `acceptEdits` auto-approves edits and mkdir/touch/rm/rmdir/mv/cp/sed
            // inside the working directory.
            workspace_changes: WorkspaceChanges::AutoApproved,
            execution_modes: vec![ExecutionMode::ResumableInvocations],
            verification: Verification::Documented,
        }
    }

    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            descriptor: AgentDescriptor {
                id: AgentId::new(CLAUDE_ID),
                display_name: "Claude Code (experimental)".into(),
                kind: AgentKind::ClaudeCode,
                simulated: false,
                capabilities: Self::capabilities(),
            },
            clock,
        }
    }

    pub fn executable() -> Option<PathBuf> {
        discovery::find_on_path("claude")
    }
}

#[async_trait]
impl AgentAdapter for ClaudeCodeAdapter {
    fn descriptor(&self) -> &AgentDescriptor {
        &self.descriptor
    }

    async fn availability(&self) -> Availability {
        // Sign-in can only be confirmed by running Claude Code. If it is not
        // signed in, the first run fails and Continuum fails over.
        match Self::executable() {
            Some(_) => Availability::Available,
            None => Availability::NotInstalled,
        }
    }

    async fn quota_snapshot(&self) -> Vec<QuotaSignal> {
        Vec::new()
    }

    /// Runs the documented `claude auth status` (no model call, no usage)
    /// in the project folder with the same environment as real runs.
    async fn assurance(&self, workspace: &Path) -> Assurance {
        let Some(exe) = Self::executable() else {
            return Assurance::unverified("Claude Code is not installed");
        };
        let mut command = Command::new(&exe);
        command
            .args(["auth", "status"])
            .current_dir(workspace)
            .stdin(Stdio::null())
            .kill_on_drop(true);
        prepare_agent_command(&mut command, &exe);
        match tokio::time::timeout(std::time::Duration::from_secs(15), command.output()).await {
            Ok(Ok(out)) => match serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                Ok(json) => auth::assurance_from_auth_status(&json, out.status.success()),
                Err(_) => Assurance::unverified("`claude auth status` did not return JSON"),
            },
            Ok(Err(e)) => Assurance::unverified(format!("could not run `claude auth status`: {e}")),
            Err(_) => Assurance::unverified("`claude auth status` did not answer"),
        }
    }

    async fn start(&self, request: ExecutionRequest) -> Result<AgentRun, AdapterError> {
        // Second line of defence: even if a project's requirements were
        // relaxed, subscription-backed execution stays blocked until the
        // integration is confirmed as permitted.
        if let IntegrationStatus::Unconfirmed { reason }
        | IntegrationStatus::Prohibited { reason } = &self.descriptor.capabilities.integration
        {
            return Err(AdapterError::Unavailable(reason.clone()));
        }
        let exe = Self::executable()
            .ok_or_else(|| AdapterError::Unavailable("Claude Code is not installed".into()))?;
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

enum InvocationEnd {
    Success,
    LimitReached { resets_at: Option<i64> },
    Failed(String),
    Cancelled,
    OrchestratorGone,
}

async fn send(events: &mpsc::Sender<AgentEvent>, event: AgentEvent) {
    let _ = events.send(event).await;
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
    let mut session_id: Option<String> = None;
    let mut stop_after = false;

    for (index, subtask) in request.pending_subtasks.iter().enumerate() {
        // Safe boundary: no process is running here.
        loop {
            match control.try_recv() {
                Ok(ControlSignal::RequestGracefulStop) => stop_after = true,
                Ok(ControlSignal::Cancel) => {
                    send(
                        &events,
                        AgentEvent::Stopped {
                            reason: StopReason::Cancelled,
                        },
                    )
                    .await;
                    return ExecutionSafety::Safe;
                }
                Ok(_) => {}
                Err(mpsc::error::TryRecvError::Empty) => break,
                Err(mpsc::error::TryRecvError::Disconnected) => return ExecutionSafety::Safe,
            }
        }
        if stop_after {
            send(
                &events,
                AgentEvent::Stopped {
                    reason: StopReason::GracefulStop,
                },
            )
            .await;
            return ExecutionSafety::Safe;
        }
        send(
            &events,
            AgentEvent::SubtaskStarted {
                subtask: subtask.id.clone(),
            },
        )
        .await;
        let prompt = if index == 0 {
            let mut context = request.context.render_prompt();
            if context.chars().count() > MAX_PROMPT_CHARS {
                context = context.chars().take(MAX_PROMPT_CHARS).collect();
            }
            format!("{context}\n\n## Your task now\n{}", subtask.title)
        } else {
            subtask.title.clone()
        };

        let mut command = Command::new(&exe);
        command.arg("-p").arg(&prompt).args([
            "--output-format",
            "stream-json",
            "--verbose",
            "--permission-mode",
            "acceptEdits",
        ]);
        if let Some(id) = &session_id {
            command.args(["--resume", id]);
        }
        command
            .current_dir(&root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        prepare_agent_command(&mut command, &exe);
        let mut process = match SupervisedProcess::spawn(&mut command) {
            Ok(p) => p,
            Err(e) => {
                let message = format!("could not start claude: {e}");
                send(
                    &events,
                    AgentEvent::Stopped {
                        reason: StopReason::Crashed { message },
                    },
                )
                .await;
                return ExecutionSafety::Safe;
            }
        };
        send(&events, process_started_event(&process, "claude -p")).await;
        let end = match process.child_mut().stdout.take() {
            Some(stdout) => {
                invocation(
                    stdout,
                    &mut process,
                    &events,
                    &mut control,
                    &clock,
                    &mut session_id,
                    &mut stop_after,
                )
                .await
            }
            None => InvocationEnd::Failed("claude stdout unavailable".into()),
        };

        // Every invocation is fully shut down and verified before anything
        // else happens, including descendants started by Claude's tools.
        let safety = finalize_execution(&mut process, &root).await;
        tracker.flush(&events).await;
        if let ExecutionSafety::Unsafe { reason } = &safety {
            send(
                &events,
                AgentEvent::ErrorObserved {
                    message: reason.clone(),
                },
            )
            .await;
            send(
                &events,
                AgentEvent::Stopped {
                    reason: StopReason::Crashed {
                        message: reason.clone(),
                    },
                },
            )
            .await;
            return safety;
        }
        match end {
            InvocationEnd::Success => {
                send(
                    &events,
                    AgentEvent::SubtaskCompleted {
                        subtask: subtask.id.clone(),
                    },
                )
                .await;
            }
            InvocationEnd::LimitReached { resets_at } => {
                let signal = QuotaSignal::LimitReached {
                    window: None,
                    resets_at,
                    source: TelemetrySource::Provider,
                    observed_at: clock.now_ms(),
                };
                send(&events, AgentEvent::Quota { signal }).await;
                send(
                    &events,
                    AgentEvent::Stopped {
                        reason: StopReason::UsageLimitReached {
                            window: None,
                            resets_at,
                        },
                    },
                )
                .await;
                return safety;
            }
            InvocationEnd::Failed(message) => {
                send(
                    &events,
                    AgentEvent::ErrorObserved {
                        message: message.clone(),
                    },
                )
                .await;
                send(
                    &events,
                    AgentEvent::Stopped {
                        reason: StopReason::Crashed { message },
                    },
                )
                .await;
                return safety;
            }
            InvocationEnd::Cancelled => {
                send(
                    &events,
                    AgentEvent::Stopped {
                        reason: StopReason::Cancelled,
                    },
                )
                .await;
                return safety;
            }
            InvocationEnd::OrchestratorGone => return safety,
        }
    }
    send(
        &events,
        AgentEvent::Stopped {
            reason: StopReason::Completed,
        },
    )
    .await;
    ExecutionSafety::Safe
}

/// Reads one `claude -p` invocation's stream until it ends.
async fn invocation(
    stdout: tokio::process::ChildStdout,
    process: &mut SupervisedProcess,
    events: &mpsc::Sender<AgentEvent>,
    control: &mut mpsc::Receiver<ControlSignal>,
    clock: &Arc<dyn Clock>,
    session_id: &mut Option<String>,
    stop_after: &mut bool,
) -> InvocationEnd {
    let mut lines = BufReader::new(stdout).lines();
    let mut warned = false;
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(1));
    loop {
        tokio::select! {
            _ = tick.tick() => {
                let _ = process.refresh();
            }
            line = lines.next_line() => {
                let Ok(Some(line)) = line else {
                    return InvocationEnd::Failed("claude exited without a result".into());
                };
                for item in stream::parse_line(&line) {
                    match item {
                        StreamItem::Session(id) => *session_id = Some(id),
                        StreamItem::Event(event) => send(events, event).await,
                        StreamItem::LimitWarning { window } => {
                            if !warned {
                                warned = true;
                                let signal = QuotaSignal::Warning {
                                    window: window.unwrap_or_else(|| "claude".into()),
                                    resets_at: None,
                                    source: TelemetrySource::Provider,
                                    observed_at: clock.now_ms(),
                                };
                                send(events, AgentEvent::Quota { signal }).await;
                            }
                        }
                        StreamItem::LimitReached { resets_at } => {
                            return InvocationEnd::LimitReached { resets_at };
                        }
                        StreamItem::Result { limit: true, .. } => {
                            return InvocationEnd::LimitReached { resets_at: None };
                        }
                        StreamItem::Result { ok: true, text, .. } => {
                            if let Some(text) = text.filter(|t| !t.trim().is_empty()) {
                                send(events, AgentEvent::Message { text }).await;
                            }
                            return InvocationEnd::Success;
                        }
                        StreamItem::Result { ok: false, text, .. } => {
                            return InvocationEnd::Failed(
                                text.unwrap_or_else(|| "claude reported an error".into()),
                            );
                        }
                    }
                }
            }
            signal = control.recv() => match signal {
                Some(ControlSignal::RequestGracefulStop) => *stop_after = true,
                // The supervisor's shutdown starts with SIGINT, which lets
                // Claude Code stop cleanly before escalating.
                Some(ControlSignal::Cancel) => return InvocationEnd::Cancelled,
                Some(_) => {}
                None => return InvocationEnd::OrchestratorGone,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use continuum_core::capability::{evaluate, SecurityRequirements};
    use continuum_core::{ContextPackage, SystemClock, TaskId};
    use continuum_workspace::Workspace;

    #[test]
    fn claude_is_blocked_by_the_capability_matrix_even_with_a_verified_subscription() {
        let caps = ClaudeCodeAdapter::capabilities();
        let verified = auth::assurance_from_auth_status(
            &serde_json::json!({ "loggedIn": true, "authMethod": "claude.ai", "apiProvider": "firstParty" }),
            true,
        );
        let e = evaluate(&caps, &verified, &SecurityRequirements::default());
        assert!(!e.is_eligible());
        assert!(e
            .blockers
            .iter()
            .any(|b| b.contains("not confirmed as permitted")));
    }

    #[tokio::test]
    async fn claude_refuses_to_start_while_the_integration_is_unconfirmed() {
        let dir = tempfile::tempdir().expect("tmp");
        let ws = Workspace::open(dir.path()).expect("ws");
        let lease = ws.acquire(&AgentId::new(CLAUDE_ID)).expect("lease");
        let task_id = TaskId::new("t");
        let request = ExecutionRequest {
            task_id: task_id.clone(),
            context: ContextPackage {
                task_id,
                objective: "x".into(),
                acceptance_criteria: vec![],
                constraints: vec![],
                completed_subtasks: vec![],
                pending_subtasks: vec![],
                interrupted_subtask: None,
                decisions: vec![],
                modified_files: vec![],
                known_errors: vec![],
                unresolved_problems: vec![],
                permission_grants: vec![],
                previous_agent: None,
                recommended_next_action: String::new(),
                project_memory: vec![],
                operations: vec![],
            },
            pending_subtasks: vec![],
            writer: ws.writer(lease),
        };
        let adapter = ClaudeCodeAdapter::new(Arc::new(SystemClock));
        match adapter.start(request).await {
            Err(AdapterError::Unavailable(reason)) => {
                assert!(reason.contains("Anthropic"), "{reason}")
            }
            other => panic!("expected refusal, got {:?}", other.map(|_| ())),
        }
    }
}
