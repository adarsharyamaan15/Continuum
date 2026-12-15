//! Hosts the unmodified Claude Code CLI using its bidirectional JSON protocol.
//! Authentication stays in Claude Code. Each subtask resumes the provider session,
//! and permission requests are forwarded to Continuum's approval resolver.

pub mod auth;
pub mod desk;
mod protocol;
pub mod stream;
pub mod usage;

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
use tokio::process::Command;
use tokio::sync::mpsc;

pub const CLAUDE_ID: &str = "claude-code";

/// Prompts beyond this size are trimmed from the context section.
const MAX_PROMPT_CHARS: usize = 120_000;

pub struct ClaudeCodeAdapter {
    descriptor: AgentDescriptor,
    clock: Arc<dyn Clock>,
}

impl ClaudeCodeAdapter {
    /// Native permission-system capabilities. Initialization, approvals, writes,
    /// completion and cancellation were exercised live with Claude Code 2.1.341
    /// on a Claude Pro plan (2026-12-12).
    pub fn capabilities() -> Capabilities {
        Capabilities {
            integration: IntegrationStatus::Permitted {
                basis: "Local unmodified Claude Code with provider-owned sign-in. Anthropic documents subscription-backed claude -p usage: https://support.claude.com/en/articles/15036540-use-the-claude-agent-sdk-with-your-claude-plan".into(),
            },
            auth_check: "`claude auth status` (authMethod, apiProvider)".into(),
            // Exact usage from `/usage` and stream `rate_limit_event`s.
            quota_telemetry: TelemetryCapability::Percentages,
            streaming: true,
            interruption: Interruption::Signal,
            graceful_stop: true,
            // Not an OS sandbox: Claude Code's own permission system.
            write_confinement: WriteConfinement::PermissionSystem,
            escalations: EscalationHandling::RoutedToUser,
            workspace_changes: WorkspaceChanges::RoutedToUser,
            execution_modes: vec![ExecutionMode::ResumableInvocations],
            verification: Verification::Live,
        }
    }

    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            descriptor: AgentDescriptor {
                id: AgentId::new(CLAUDE_ID),
                display_name: "Claude Code".into(),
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

    /// The plan's current usage, from Claude Code's own `/usage` command. It
    /// runs locally: no model call, no tokens, no cost (see `usage`).
    pub async fn read_usage(&self) -> Result<Vec<continuum_core::UsageWindowReading>, String> {
        let exe = Self::executable().ok_or("Claude Code is not installed")?;
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let mut command = Command::new(&exe);
        command
            .args(usage::USAGE_ARGS)
            .current_dir(home)
            .stdin(Stdio::null())
            .kill_on_drop(true);
        prepare_agent_command(&mut command, &exe);
        let out = tokio::time::timeout(std::time::Duration::from_secs(20), command.output())
            .await
            .map_err(|_| "`claude /usage` did not answer".to_owned())?
            .map_err(|e| e.to_string())?;
        let json: serde_json::Value = serde_json::from_slice(&out.stdout)
            .map_err(|_| "`claude /usage` did not return JSON")?;
        let text = json
            .get("result")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        Ok(usage::parse_usage_text(text, self.clock.now_ms()))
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
        match self.read_usage().await {
            Ok(readings) => readings
                .into_iter()
                .filter(|r| r.window == "five_hour" || r.window == "weekly")
                .map(|reading| QuotaSignal::Reading { reading })
                .collect(),
            Err(_) => Vec::new(),
        }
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
        let assurance = self.assurance(request.writer.workspace_root()).await;
        let eligibility = continuum_core::capability::evaluate(
            &self.descriptor.capabilities,
            &assurance,
            &continuum_core::capability::SecurityRequirements::default(),
        );
        if !eligibility.is_eligible() {
            return Err(AdapterError::Unavailable(eligibility.blockers.join("; ")));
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
        command.arg("-p").args([
            "--output-format",
            "stream-json",
            "--verbose",
            "--permission-mode",
            "default",
            "--input-format",
            "stream-json",
            "--permission-prompt-tool",
            "stdio",
        ]);
        command.args(crate::claude::desk::model_args(&request.model));
        if let Some(id) = &session_id {
            command.args(["--resume", id]);
        }
        command
            .current_dir(&root)
            .stdin(Stdio::piped())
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
        let stdout = process.child_mut().stdout.take();
        let stdin = process.child_mut().stdin.take();
        let end = match (stdout, stdin) {
            (Some(stdout), Some(stdin)) => {
                protocol::invocation(
                    stdout,
                    stdin,
                    &mut process,
                    &events,
                    &mut control,
                    &clock,
                    &mut session_id,
                    &mut stop_after,
                    &prompt,
                    &root,
                    &format!("{}-{index}", request.task_id),
                )
                .await
            }
            _ => InvocationEnd::Failed("Claude's communication pipes are unavailable".into()),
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

#[cfg(test)]
mod tests {
    use super::*;
    use continuum_core::capability::{evaluate, SecurityRequirements};

    #[test]
    fn signed_in_subscription_is_eligible_but_api_billing_is_not() {
        let caps = ClaudeCodeAdapter::capabilities();
        for (method, eligible) in [("claude.ai", true), ("api_key", false), ("none", false)] {
            let assurance = auth::assurance_from_auth_status(
                &serde_json::json!({"loggedIn": true, "authMethod": method, "apiProvider": "firstParty"}),
                true,
            );
            assert_eq!(
                evaluate(&caps, &assurance, &SecurityRequirements::default()).is_eligible(),
                eligible
            );
        }
        assert_eq!(caps.escalations, EscalationHandling::RoutedToUser);
    }
}
