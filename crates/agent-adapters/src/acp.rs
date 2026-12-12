//! ACP v1 client for locally installed adapters. The configured adapter is trusted
//! code and owns its native tools. Subscription checks use the corresponding
//! provider's official CLI; arbitrary billing methods are not inferred from ACP.
use crate::process::{
    finalize_execution, prepare_agent_command, process_started_event, ChangeTracker,
};
use crate::{
    AdapterError, AgentAdapter, AgentDescriptor, AgentKind, AgentRun, Availability,
    ExecutionRequest,
};
use async_trait::async_trait;
use continuum_core::capability::{
    Assurance, EscalationHandling, ExecutionMode, IntegrationStatus, Interruption,
    ProviderCapabilities, Verification, WorkspaceChanges, WriteConfinement,
};
use continuum_core::operation::{
    FinishStatus, OperationEvent, OperationKind, OperationObservation,
};
use continuum_core::{
    ActionClass, AgentEvent, AgentId, ApprovalId, ApprovalRequest, Clock, ControlSignal, Decision,
    ExecutionSafety, QuotaSignal, StopReason, TelemetryCapability,
};
use continuum_supervisor::SupervisedProcess;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{ChildStdin, ChildStdout, Command},
    sync::mpsc,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubscriptionProvider {
    ClaudeCode,
    Codex,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AcpConfig {
    pub id: String,
    pub name: String,
    pub command: PathBuf,
    #[serde(default)]
    pub args: Vec<String>,
    pub subscription_provider: SubscriptionProvider,
}

impl AcpConfig {
    pub fn validate(&self) -> Result<(), String> {
        if self.id.is_empty()
            || self.id.len() > 64
            || !self
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err("Agent ID must contain 1–64 letters, digits or hyphens".into());
        }
        if self.name.trim().is_empty() || self.name.len() > 100 {
            return Err("Choose an agent name of at most 100 characters".into());
        }
        if !self.command.is_absolute() {
            return Err("Choose an installed ACP executable using its absolute path".into());
        }
        if self.args.len() > 64 || self.args.iter().any(|a| a.len() > 4096 || a.contains('\0')) {
            return Err("Invalid ACP command arguments".into());
        }
        Ok(())
    }
}

pub struct AcpAdapter {
    config: AcpConfig,
    descriptor: AgentDescriptor,
    auth: Arc<dyn AgentAdapter>,
}

impl AcpAdapter {
    pub fn new(config: AcpConfig, clock: Arc<dyn Clock>) -> Result<Self, String> {
        config.validate()?;
        let auth: Arc<dyn AgentAdapter> = match config.subscription_provider {
            SubscriptionProvider::ClaudeCode => {
                Arc::new(crate::claude::ClaudeCodeAdapter::new(clock))
            }
            SubscriptionProvider::Codex => Arc::new(crate::codex::CodexAdapter::new(clock)),
        };
        let descriptor = AgentDescriptor {
            id: AgentId::new(format!("acp-{}", config.id)),
            display_name: config.name.clone(),
            kind: AgentKind::Acp,
            simulated: false,
            capabilities: ProviderCapabilities {
                integration: IntegrationStatus::Permitted {
                    basis:
                        "User-configured local ACP adapter for the selected subscription provider"
                            .into(),
                },
                auth_check: "Official provider CLI; ACP adapter must use the same account".into(),
                quota_telemetry: TelemetryCapability::WarningsOnly,
                streaming: true,
                interruption: Interruption::Signal,
                graceful_stop: true,
                write_confinement: WriteConfinement::PermissionSystem,
                escalations: EscalationHandling::RoutedToUser,
                workspace_changes: WorkspaceChanges::RoutedToUser,
                execution_modes: vec![ExecutionMode::PersistentSession],
                verification: Verification::Documented,
            },
        };
        Ok(Self {
            config,
            descriptor,
            auth,
        })
    }
}

#[async_trait]
impl AgentAdapter for AcpAdapter {
    fn descriptor(&self) -> &AgentDescriptor {
        &self.descriptor
    }
    async fn availability(&self) -> Availability {
        if self.config.command.is_file() {
            Availability::Available
        } else {
            Availability::NotInstalled
        }
    }
    async fn quota_snapshot(&self) -> Vec<QuotaSignal> {
        vec![]
    }
    async fn assurance(&self, workspace: &Path) -> Assurance {
        let mut assurance = self.auth.assurance_fresh(workspace).await;
        assurance.notes.push("ACP uses the configured adapter's native permissions and account. The provider CLI sign-in is verified, but ACP cannot verify that this adapter uses the same account or billing mode.".into());
        assurance
    }
    async fn start(&self, request: ExecutionRequest) -> Result<AgentRun, AdapterError> {
        let assurance = self.assurance(request.writer.workspace_root()).await;
        let eligibility = continuum_core::capability::evaluate(
            &self.descriptor.capabilities,
            &assurance,
            &Default::default(),
        );
        if !eligibility.is_eligible() {
            return Err(AdapterError::Unavailable(eligibility.blockers.join("; ")));
        }
        let config = self.config.clone();
        let (events, event_rx) = mpsc::channel(256);
        let (control_tx, control) = mpsc::channel(64);
        let completion = tokio::spawn(run(config, request, events, control));
        Ok(AgentRun {
            events: event_rx,
            control: control_tx,
            completion,
        })
    }
}

struct Connection {
    stdin: ChildStdin,
    lines: tokio::io::Lines<BufReader<ChildStdout>>,
    next_id: u64,
}
impl Connection {
    async fn write(&mut self, v: Value) -> Result<(), String> {
        let mut bytes = serde_json::to_vec(&v).map_err(|e| e.to_string())?;
        bytes.push(b'\n');
        self.stdin
            .write_all(&bytes)
            .await
            .map_err(|e| e.to_string())?;
        self.stdin.flush().await.map_err(|e| e.to_string())
    }
    async fn request(&mut self, method: &str, params: Value) -> Result<u64, String> {
        let id = self.next_id;
        self.next_id += 1;
        self.write(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .await?;
        Ok(id)
    }
    async fn read(&mut self) -> Result<Value, String> {
        let line = self
            .lines
            .next_line()
            .await
            .map_err(|e| e.to_string())?
            .ok_or("ACP process closed its stream")?;
        serde_json::from_str(&line).map_err(|e| format!("Invalid ACP JSON: {e}"))
    }
    async fn handshake(
        &mut self,
        method: &str,
        params: Value,
        control: &mut mpsc::Receiver<ControlSignal>,
    ) -> Result<Value, String> {
        let id = self.request(method, params).await?;
        let read = async {
            loop {
                let value = self.read().await?;
                if value["id"] == id && value.get("method").is_none() {
                    if let Some(error) = value.get("error") {
                        return Err(format!("ACP {method}: {error}"));
                    }
                    return value
                        .get("result")
                        .cloned()
                        .ok_or_else(|| "ACP response has no result".into());
                }
                if value.get("method").is_some() && value.get("id").is_some() {
                    self.write(json!({"jsonrpc":"2.0","id":value["id"],"error":{"code":-32601,"message":"Client method unavailable during setup"}})).await?;
                }
            }
        };
        tokio::select! {
            value = tokio::time::timeout(Duration::from_secs(30), read) => value.map_err(|_| format!("ACP {method} timed out"))?,
            _ = control.recv() => Err("ACP setup interrupted".into()),
        }
    }
}

fn permission_option(options: &Value, decision: Decision) -> Option<String> {
    let kind = if decision == Decision::Approve {
        "allow_once"
    } else {
        "reject_once"
    };
    options.as_array()?.iter().find(|o| o["kind"] == kind)?["optionId"]
        .as_str()
        .map(str::to_owned)
}

fn observation(tool: &Value, session: &str, root: &Path) -> OperationObservation {
    OperationObservation {
        session: Some(session.into()),
        item: tool["toolCallId"].as_str().map(str::to_owned),
        kind: match tool["kind"].as_str() {
            Some("execute") => OperationKind::Command,
            Some("edit" | "delete" | "move") => OperationKind::FileChange,
            _ => OperationKind::ToolCall,
        },
        subject: format!(
            "{} {}",
            tool["title"].as_str().unwrap_or("Agent tool"),
            tool["rawInput"]
        ),
        cwd: Some(root.display().to_string()),
        sandbox: None,
        hints: vec![],
        paths: tool["locations"]
            .as_array()
            .map(|xs| {
                xs.iter()
                    .filter_map(|x| x["path"].as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
    }
}

async fn run(
    config: AcpConfig,
    request: ExecutionRequest,
    events: mpsc::Sender<AgentEvent>,
    mut control: mpsc::Receiver<ControlSignal>,
) -> ExecutionSafety {
    let root = request.writer.workspace_root().to_path_buf();
    let mut tracker = ChangeTracker::new(&root);
    let mut command = Command::new(&config.command);
    command
        .args(&config.args)
        .current_dir(&root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    prepare_agent_command(&mut command, &config.command);
    let mut process = match SupervisedProcess::spawn(&mut command) {
        Ok(p) => p,
        Err(e) => {
            let _ = events
                .send(AgentEvent::Stopped {
                    reason: StopReason::Crashed {
                        message: e.to_string(),
                    },
                })
                .await;
            return ExecutionSafety::Safe;
        }
    };
    let _ = events
        .send(process_started_event(&process, "ACP agent"))
        .await;
    let stdin = process.child_mut().stdin.take();
    let stdout = process.child_mut().stdout.take();
    let outcome = match (stdin, stdout) {
        (Some(stdin), Some(stdout)) => {
            let mut conn = Connection {
                stdin,
                lines: BufReader::new(stdout).lines(),
                next_id: 1,
            };
            execute(&mut conn, &mut process, &request, &events, &mut control).await
        }
        _ => Err("ACP communication pipes are unavailable".into()),
    };
    let safety = finalize_execution(&mut process, &root).await;
    tracker.flush(&events).await;
    let reason = match outcome {
        Ok(reason) => reason,
        Err(message) => StopReason::Crashed { message },
    };
    let _ = events.send(AgentEvent::Stopped { reason }).await;
    safety
}

async fn flush_message(text: &mut String, events: &mpsc::Sender<AgentEvent>) -> Result<(), String> {
    if !text.is_empty() {
        events
            .send(AgentEvent::Message {
                text: std::mem::take(text),
            })
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

async fn execute(
    conn: &mut Connection,
    process: &mut SupervisedProcess,
    request: &ExecutionRequest,
    events: &mpsc::Sender<AgentEvent>,
    control: &mut mpsc::Receiver<ControlSignal>,
) -> Result<StopReason, String> {
    let root = request.writer.workspace_root();
    let init = conn.handshake("initialize", json!({"protocolVersion":1,"clientCapabilities":{},"clientInfo":{"name":"continuum","version":"0.1.0"}}), control).await?;
    if init["protocolVersion"] != 1 {
        return Err("ACP protocol version 1 is required".into());
    }
    let session = conn
        .handshake("session/new", json!({"cwd":root,"mcpServers":[]}), control)
        .await?;
    let session = session["sessionId"]
        .as_str()
        .ok_or("ACP returned no session ID")?
        .to_owned();
    let mut stop_after = false;
    for (index, subtask) in request.pending_subtasks.iter().enumerate() {
        if stop_after {
            return Ok(StopReason::GracefulStop);
        }
        events
            .send(AgentEvent::SubtaskStarted {
                subtask: subtask.id.clone(),
            })
            .await
            .map_err(|e| e.to_string())?;
        let prompt = if index == 0 {
            format!("{}\n\n{}", request.context.render_prompt(), subtask.title)
        } else {
            subtask.title.clone()
        };
        let prompt_id = conn
            .request(
                "session/prompt",
                json!({"sessionId":session,"prompt":[{"type":"text","text":prompt}]}),
            )
            .await?;
        let mut message_text = String::new();
        let mut pending: HashMap<String, (Value, Value)> = HashMap::new();
        let mut tools: HashMap<String, Value> = HashMap::new();
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        loop {
            tokio::select! {
                _ = tick.tick() => { let _ = process.refresh(); }
                signal = control.recv() => match signal {
                    Some(ControlSignal::RequestGracefulStop) => stop_after = true,
                    Some(ControlSignal::ApprovalDecision { id, decision }) => {
                        if let Some((rpc_id, options)) = pending.remove(id.as_str()) {
                            let outcome = match permission_option(&options, decision) {
                                Some(option_id) => json!({"outcome":"selected","optionId":option_id}),
                                None => json!({"outcome":"cancelled"}),
                            };
                            conn.write(json!({"jsonrpc":"2.0","id":rpc_id,"result":{"outcome":outcome}})).await?;
                        }
                    }
                    Some(ControlSignal::Ack) => {}
                    Some(ControlSignal::Cancel) | None => {
                        for (_, (id, _)) in pending.drain() {
                            conn.write(json!({"jsonrpc":"2.0","id":id,"result":{"outcome":{"outcome":"cancelled"}}})).await?;
                        }
                        conn.write(json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":session}})).await?;
                        return Ok(StopReason::Cancelled);
                    }
                },
                message = conn.read() => {
                    let value = message?;
                    if value["id"] == prompt_id && value.get("method").is_none() {
                        flush_message(&mut message_text, events).await?;
                        if let Some(error) = value.get("error") { return Err(format!("ACP prompt failed: {error}")); }
                        if !pending.is_empty() { return Err("ACP completed with unanswered permission requests".into()); }
                        match value["result"]["stopReason"].as_str() {
                            Some("end_turn") => break,
                            Some("cancelled") => return Ok(StopReason::Cancelled),
                            reason => return Err(format!("ACP turn stopped before completion: {reason:?}")),
                        }
                    }
                    let params = &value["params"];
                    match value["method"].as_str() {
                        Some("session/request_permission") if params["sessionId"] == session => {
                            flush_message(&mut message_text, events).await?;
                            let Some(rpc_id) = value.get("id") else { continue };
                            let id = format!("{}-{index}-acp-{rpc_id}", request.task_id);
                            let op = observation(&params["toolCall"], &session, root);
                            pending.insert(id.clone(), (rpc_id.clone(), params["options"].clone()));
                            events.send(AgentEvent::ApprovalRequested { request: Box::new(ApprovalRequest {
                                id: ApprovalId::new(id),
                                action: ActionClass::UseTool { name: op.subject.clone(), input: params["toolCall"].to_string() },
                                rationale: "The ACP agent requests permission for this operation.".into(),
                                context: None, operation: Some(Box::new(op)),
                            })}).await.map_err(|e| e.to_string())?;
                        }
                        Some("session/update") if params["sessionId"] == session => {
                            let update = &params["update"];
                            match update["sessionUpdate"].as_str() {
                                Some("agent_message_chunk") => {
                                    if let Some(text) = update["content"]["text"].as_str() {
                                        message_text.push_str(text);
                                        if message_text.ends_with("\n\n") { flush_message(&mut message_text, events).await?; }
                                    }
                                }
                                Some("tool_call" | "tool_call_update") => {
                                    flush_message(&mut message_text, events).await?;
                                    let Some(id) = update["toolCallId"].as_str() else { continue };
                                    let tool = tools.entry(id.into()).or_insert_with(|| json!({}));
                                    if let (Some(dst), Some(src)) = (tool.as_object_mut(), update.as_object()) { dst.extend(src.clone()); }
                                    let event = match tool["status"].as_str() {
                                        Some("completed") => OperationEvent::Finished { status: FinishStatus::Completed, exit_code: None },
                                        Some("failed") => OperationEvent::Finished { status: FinishStatus::Failed, exit_code: None },
                                        Some("in_progress") => OperationEvent::Started,
                                        _ => OperationEvent::Requested,
                                    };
                                    events.send(AgentEvent::Operation { observation: Box::new(observation(tool, &session, root)), event }).await.map_err(|e| e.to_string())?;
                                }
                                _ => {}
                            }
                        }
                        Some(_) if value.get("id").is_some() => {
                            conn.write(json!({"jsonrpc":"2.0","id":value["id"],"error":{"code":-32601,"message":"Continuum does not expose this client capability"}})).await?;
                        }
                        _ => {}
                    }
                }
            }
        }
        events
            .send(AgentEvent::SubtaskCompleted {
                subtask: subtask.id.clone(),
            })
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(StopReason::Completed)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn never_turn_a_single_approval_into_a_persistent_grant() {
        let options = json!([{"kind":"allow_always","optionId":"all"},{"kind":"reject_once","optionId":"no"}]);
        assert_eq!(permission_option(&options, Decision::Approve), None);
        assert_eq!(
            permission_option(&options, Decision::Deny),
            Some("no".into())
        );
    }
    #[test]
    fn sparse_tool_updates_preserve_details() {
        let mut tool = json!({"toolCallId":"t","kind":"execute","title":"Run tests","rawInput":{"command":"cargo test"}});
        tool.as_object_mut()
            .unwrap()
            .extend(json!({"status":"completed"}).as_object().unwrap().clone());
        let op = observation(&tool, "session", Path::new("/tmp/test"));
        assert_eq!(op.kind, OperationKind::Command);
        assert!(op.subject.contains("cargo test"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn handshake_uses_json_rpc_and_rejects_unadvertised_client_methods() {
        let mut child = Command::new("/bin/sh")
            .args([
                "-c",
                r#"
read -r init
case "$init" in *'"method":"initialize"'*) ;; *) exit 10;; esac
printf '%s\n' '{"jsonrpc":"2.0","id":"unexpected","method":"fs/read_text_file","params":{}}'
read -r rejection
case "$rejection" in *'-32601'*) ;; *) exit 11;; esac
printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}'
read -r session
case "$session" in *'"method":"session/new"'*) ;; *) exit 12;; esac
printf '%s\n' '{"jsonrpc":"2.0","id":2,"error":{"code":-32000,"message":"Authentication required"}}'
"#,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut conn = Connection {
            stdin: child.stdin.take().unwrap(),
            lines: BufReader::new(child.stdout.take().unwrap()).lines(),
            next_id: 1,
        };
        let (_sender, mut control) = mpsc::channel(4);
        let result = conn
            .handshake(
                "initialize",
                json!({"protocolVersion":1,"clientCapabilities":{}}),
                &mut control,
            )
            .await
            .unwrap();
        assert_eq!(result["protocolVersion"], 1);
        let error = conn
            .handshake(
                "session/new",
                json!({"cwd":"/tmp","mcpServers":[]}),
                &mut control,
            )
            .await
            .unwrap_err();
        assert!(error.contains("Authentication required"));
        assert!(child.wait().await.unwrap().success());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn handshake_can_be_cancelled_before_the_agent_responds() {
        let mut child = Command::new("/bin/sh")
            .args(["-c", "read -r init; read -r next"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut conn = Connection {
            stdin: child.stdin.take().unwrap(),
            lines: BufReader::new(child.stdout.take().unwrap()).lines(),
            next_id: 1,
        };
        let (sender, mut control) = mpsc::channel(4);
        sender.send(ControlSignal::Cancel).await.unwrap();
        let error = conn
            .handshake("initialize", json!({}), &mut control)
            .await
            .unwrap_err();
        assert!(error.contains("interrupted"));
        child.kill().await.unwrap();
    }
}
