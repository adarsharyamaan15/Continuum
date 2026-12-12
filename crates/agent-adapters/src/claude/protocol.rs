//! Claude's control messages stay local; only normalized events reach the UI.
use super::{stream, InvocationEnd};
use continuum_core::operation::{
    FinishStatus, OperationEvent, OperationKind, OperationObservation,
};
use continuum_core::{
    ActionClass, AgentEvent, ApprovalId, ApprovalRequest, Clock, ControlSignal, Decision,
    QuotaSignal, TelemetrySource,
};
use continuum_supervisor::SupervisedProcess;
use serde_json::{json, Value};
use std::{collections::HashMap, path::Path, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{ChildStdin, ChildStdout},
    sync::mpsc,
};

async fn write(stdin: &mut ChildStdin, value: Value) -> std::io::Result<()> {
    let mut bytes = serde_json::to_vec(&value)?;
    bytes.push(b'\n');
    stdin.write_all(&bytes).await?;
    stdin.flush().await
}

fn observation(block: &Value, session: &Option<String>, root: &Path) -> OperationObservation {
    let name = block["name"].as_str().unwrap_or("tool");
    let input = &block["input"];
    let kind = match name {
        "Bash" => OperationKind::Command,
        "Edit" | "Write" | "NotebookEdit" => OperationKind::FileChange,
        _ => OperationKind::ToolCall,
    };
    let subject = if name == "Bash" {
        input["command"].as_str().unwrap_or("Bash").to_owned()
    } else {
        format!("{name} {}", input)
    };
    OperationObservation {
        session: session.clone(),
        item: block["id"].as_str().map(str::to_owned),
        kind,
        subject,
        cwd: Some(root.display().to_string()),
        // No OS sandbox claim: Claude controls its own tool permissions.
        sandbox: None,
        hints: vec![],
        paths: input["file_path"]
            .as_str()
            .map(|p| vec![p.to_owned()])
            .unwrap_or_default(),
    }
}

fn permission_response(id: &str, input: Value, decision: Decision) -> Value {
    let response = match decision {
        Decision::Approve => json!({"behavior":"allow", "updatedInput":input}),
        Decision::Deny => json!({"behavior":"deny", "message":"Denied by the user in Continuum"}),
    };
    json!({"type":"control_response","response":{
        "subtype":"success","request_id":id,"response":response
    }})
}

fn user_message(prompt: &str) -> Value {
    json!({"type":"user","session_id":"","parent_tool_use_id":null,
        "message":{"role":"user","content":prompt}})
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn invocation(
    stdout: ChildStdout,
    mut stdin: ChildStdin,
    process: &mut SupervisedProcess,
    events: &mpsc::Sender<AgentEvent>,
    control: &mut mpsc::Receiver<ControlSignal>,
    clock: &Arc<dyn Clock>,
    session: &mut Option<String>,
    stop_after: &mut bool,
    prompt: &str,
    root: &Path,
    prefix: &str,
) -> InvocationEnd {
    let init_id = format!("{prefix}-initialize");
    if let Err(e) = write(
        &mut stdin,
        json!({"type":"control_request","request_id":init_id,
        "request":{"subtype":"initialize"}}),
    )
    .await
    {
        return InvocationEnd::Failed(format!("Claude initialization failed: {e}"));
    }
    let mut initialized = false;
    let deadline = tokio::time::sleep(Duration::from_secs(30));
    tokio::pin!(deadline);
    let mut lines = BufReader::new(stdout).lines();
    let mut pending: HashMap<String, (String, Value, OperationObservation)> = HashMap::new();
    let mut operations: HashMap<String, OperationObservation> = HashMap::new();
    let mut last_text = String::new();
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            _ = &mut deadline, if !initialized => return InvocationEnd::Failed("Claude control initialization timed out".into()),
            _ = tick.tick() => { let _ = process.refresh(); }
            signal = control.recv() => match signal {
                Some(ControlSignal::Cancel) => return InvocationEnd::Cancelled,
                Some(ControlSignal::RequestGracefulStop) => *stop_after = true,
                Some(ControlSignal::ApprovalDecision { id, decision }) => {
                    if let Some((request_id, input, op)) = pending.remove(id.as_str()) {
                        if let Err(e) = write(&mut stdin, permission_response(&request_id, input, decision)).await {
                            return InvocationEnd::Failed(format!("Could not answer Claude permission request: {e}"));
                        }
                        if decision == Decision::Deny {
                            if let Some(item) = &op.item { operations.remove(item); }
                            let _ = events.send(AgentEvent::Operation {
                                observation: Box::new(op),
                                event: OperationEvent::Finished { status: FinishStatus::Declined, exit_code: None },
                            }).await;
                        }
                    }
                }
                Some(ControlSignal::Ack) => {}
                None => return InvocationEnd::OrchestratorGone,
            },
            line = lines.next_line() => {
                let line = match line {
                    Ok(Some(line)) => line,
                    Ok(None) => return InvocationEnd::Failed("Claude closed its stream without completing the task".into()),
                    Err(e) => return InvocationEnd::Failed(format!("Claude stream error: {e}")),
                };
                let Ok(value) = serde_json::from_str::<Value>(&line) else { continue };
                if value["type"] == "control_response" && value["response"]["request_id"] == init_id && !initialized {
                    if value["response"]["subtype"] != "success" {
                        return InvocationEnd::Failed(format!("Claude rejected initialization: {}", value["response"]["error"]));
                    }
                    initialized = true;
                    if let Err(e) = write(&mut stdin, user_message(prompt)).await {
                        return InvocationEnd::Failed(format!("Could not send prompt to Claude: {e}"));
                    }
                    continue;
                }
                if value["type"] == "control_request" {
                    let Some(request_id) = value["request_id"].as_str() else { continue };
                    let request = &value["request"];
                    if request["subtype"] != "can_use_tool" {
                        if let Err(e) = write(&mut stdin, json!({"type":"control_response","response":{
                            "subtype":"error","request_id":request_id,"error":"Unsupported control request"
                        }})).await { return InvocationEnd::Failed(e.to_string()); }
                        continue;
                    }
                    let id = format!("{prefix}-{request_id}");
                    if pending.contains_key(&id) { continue; }
                    let input = request["input"].clone();
                    let name = request["tool_name"].as_str().unwrap_or("tool");
                    let block = json!({"id":request["tool_use_id"],"name":name,"input":input});
                    let op = observation(&block, session, root);
                    let approval = ApprovalRequest {
                        id: ApprovalId::new(&id),
                        action: ActionClass::UseTool { name: name.into(), input: input.to_string() },
                        rationale: "Claude Code requests permission for this tool call.".into(),
                        // One-shot approvals: no reuse across a changed Claude permission configuration.
                        context: None, operation: Some(Box::new(op.clone())),
                    };
                    pending.insert(id, (request_id.into(), input, op));
                    if events.send(AgentEvent::ApprovalRequested { request: Box::new(approval) }).await.is_err() {
                        return InvocationEnd::OrchestratorGone;
                    }
                    continue;
                }
                if value["type"] == "assistant" {
                    if let Some(blocks) = value["message"]["content"].as_array() {
                        for block in blocks.iter().filter(|b| b["type"] == "tool_use") {
                            let Some(id) = block["id"].as_str() else { continue };
                            let op = observation(block, session, root);
                            if operations.insert(id.into(), op.clone()).is_none() {
                                let _ = events.send(AgentEvent::Operation {
                                    observation: Box::new(op), event: OperationEvent::Started
                                }).await;
                            }
                        }
                    }
                }
                if value["type"] == "user" {
                    if let Some(blocks) = value["message"]["content"].as_array() {
                        for block in blocks.iter().filter(|b| b["type"] == "tool_result") {
                            if let Some(op) = block["tool_use_id"].as_str().and_then(|id| operations.remove(id)) {
                                let failed = block["is_error"].as_bool().unwrap_or(false);
                                let _ = events.send(AgentEvent::Operation {
                                    observation: Box::new(op),
                                    event: OperationEvent::Finished {
                                        status: if failed { FinishStatus::Failed } else { FinishStatus::Completed },
                                        exit_code: None,
                                    },
                                }).await;
                            }
                        }
                    }
                }
                for item in stream::parse_line(&line) {
                    match item {
                        stream::StreamItem::Session(id) => *session = Some(id),
                        stream::StreamItem::Event(event) => {
                            if let AgentEvent::Message { text } = &event { last_text = text.clone(); }
                            if events.send(event).await.is_err() { return InvocationEnd::OrchestratorGone; }
                        }
                        stream::StreamItem::LimitWarning { window } => {
                            let _ = events.send(AgentEvent::Quota { signal: QuotaSignal::Warning {
                                window: window.unwrap_or_else(|| "claude".into()), resets_at: None,
                                source: TelemetrySource::Provider, observed_at: clock.now_ms(),
                            }}).await;
                        }
                        stream::StreamItem::LimitReached { resets_at } => return InvocationEnd::LimitReached { resets_at },
                        stream::StreamItem::Result { limit: true, .. } => return InvocationEnd::LimitReached { resets_at: None },
                        stream::StreamItem::Result { ok: false, text, .. } => return InvocationEnd::Failed(text.unwrap_or_else(|| "Claude reported an error".into())),
                        stream::StreamItem::Result { ok: true, text, .. } => {
                            if !pending.is_empty() { return InvocationEnd::Failed("Claude completed with unanswered permission requests".into()); }
                            if let Some(text) = text.filter(|t| !t.trim().is_empty() && *t != last_text) {
                                let _ = events.send(AgentEvent::Message { text }).await;
                            }
                            return InvocationEnd::Success;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn approvals_preserve_input_and_denials_never_allow() {
        let input = json!({"command":"printf '%s' 'a b'"});
        let allowed = permission_response("request", input.clone(), Decision::Approve);
        assert_eq!(allowed["response"]["response"]["updatedInput"], input);
        let denied = permission_response("request", input, Decision::Deny);
        assert_eq!(denied["response"]["response"]["behavior"], "deny");
        assert!(denied["response"]["response"].get("updatedInput").is_none());
    }
    #[test]
    fn tool_observations_keep_identity_without_claiming_a_sandbox() {
        let op = observation(
            &json!({"id":"tool1","name":"Bash","input":{"command":"pwd"}}),
            &Some("session".into()),
            Path::new("/tmp/test"),
        );
        assert_eq!(op.correlation().as_deref(), Some("session/tool1"));
        assert_eq!(op.subject, "pwd");
        assert!(op.sandbox.is_none());
    }

    // Test the actual bidirectional transport without a provider account/model call.
    #[cfg(unix)]
    async fn exercise_permission(decision: Decision) {
        let script = r#"
read -r init
case "$init" in *initialize*) ;; *) exit 10;; esac
printf '%s\n' '{"type":"control_response","response":{"subtype":"success","request_id":"test-initialize","response":{}}}'
read -r prompt
case "$prompt" in *test-prompt*) ;; *) exit 11;; esac
printf '%s\n' '{"type":"system","subtype":"init","session_id":"session"}'
printf '%s\n' '{"type":"assistant","message":{"content":[{"type":"tool_use","id":"tool","name":"Write","input":{"file_path":"/tmp/example","content":"example"}}]}}'
printf '%s\n' '{"type":"control_request","request_id":"permission","request":{"subtype":"can_use_tool","tool_use_id":"tool","tool_name":"Write","input":{"file_path":"/tmp/example","content":"example"}}}'
read -r answer
case "$answer" in
 *'"behavior":"allow"'*) printf '%s\n' '{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"tool","is_error":false}]}}';;
 *'"behavior":"deny"'*) printf '%s\n' '{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"tool","is_error":true}]}}';;
 *) exit 12;;
esac
printf '%s\n' '{"type":"result","subtype":"success","result":"done"}'
"#;
        let mut command = tokio::process::Command::new("/bin/sh");
        command
            .args(["-c", script])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped());
        let mut process = SupervisedProcess::spawn(&mut command).unwrap();
        let stdout = process.child_mut().stdout.take().unwrap();
        let stdin = process.child_mut().stdin.take().unwrap();
        let (events, mut event_rx) = mpsc::channel(32);
        let (control_tx, mut control) = mpsc::channel(8);
        let handle = tokio::spawn(async move {
            let clock: Arc<dyn Clock> = Arc::new(continuum_core::SystemClock);
            let end = invocation(
                stdout,
                stdin,
                &mut process,
                &events,
                &mut control,
                &clock,
                &mut None,
                &mut false,
                "test-prompt",
                Path::new("/tmp"),
                "test",
            )
            .await;
            process.child_mut().wait().await.unwrap();
            assert!(matches!(end, InvocationEnd::Success));
        });
        let check = async {
            let mut finished = vec![];
            let mut asked = false;
            while let Some(event) = event_rx.recv().await {
                match event {
                    AgentEvent::ApprovalRequested { request } => {
                        asked = true;
                        assert!(request.context.is_none());
                        control_tx
                            .send(ControlSignal::ApprovalDecision {
                                id: request.id,
                                decision,
                            })
                            .await
                            .unwrap();
                    }
                    AgentEvent::Operation {
                        event: OperationEvent::Finished { status, .. },
                        ..
                    } => finished.push(status),
                    _ => {}
                }
            }
            assert!(asked);
            assert_eq!(
                finished,
                vec![if decision == Decision::Approve {
                    FinishStatus::Completed
                } else {
                    FinishStatus::Declined
                }]
            );
            handle.await.unwrap();
        };
        tokio::time::timeout(Duration::from_secs(5), check)
            .await
            .unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn control_transport_routes_approval_and_completion() {
        exercise_permission(Decision::Approve).await;
    }
    #[cfg(unix)]
    #[tokio::test]
    async fn control_transport_preserves_denial_when_tool_error_arrives() {
        exercise_permission(Decision::Deny).await;
    }
}
