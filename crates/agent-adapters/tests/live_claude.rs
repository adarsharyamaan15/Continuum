//! LIVE test against the real Claude Code CLI. It is ignored by default because it
//! uses the developer's own Claude allowance. Run it deliberately:
//!
//! ```text
//! cargo test -p continuum-agents --test live_claude -- --ignored --nocapture
//! ```

#![allow(clippy::unwrap_used)]

use continuum_agents::claude::ClaudeCodeAdapter;
use continuum_agents::{AgentAdapter, Availability, ExecutionRequest};
use continuum_core::{
    AgentEvent, ContextPackage, ControlSignal, StopReason, Subtask, SystemClock, TaskId,
};
use continuum_workspace::Workspace;
use std::sync::Arc;
use std::time::Duration;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "uses the real Claude Code CLI and the developer's Claude allowance"]
async fn claude_completes_a_small_real_task() {
    let adapter = ClaudeCodeAdapter::new(Arc::new(SystemClock));
    assert_eq!(
        adapter.availability().await,
        Availability::Available,
        "claude must be installed and signed in"
    );

    let dir = tempfile::tempdir().expect("tmp");
    std::process::Command::new("git")
        .arg("-C")
        .arg(dir.path())
        .args(["init", "-q"])
        .status()
        .expect("git");
    let ws = Workspace::open(dir.path()).expect("ws");
    let lease = ws.acquire(&"claude".into()).expect("lease");
    let task_id = TaskId::new("live");
    let request = ExecutionRequest {
        task_id: task_id.clone(),
        context: ContextPackage {
            task_id,
            objective: "Smoke test".into(),
            acceptance_criteria: vec![],
            constraints: vec!["Use the Write tool to create only hello.txt. Do not use shell tools.".into()],
            completed_subtasks: vec![],
            pending_subtasks: vec![],
            interrupted_subtask: None,
            decisions: vec![],
            modified_files: vec![],
            known_errors: vec![],
            unresolved_problems: vec![],
            permission_grants: vec![],
            previous_agent: None,
            recommended_next_action: "Create the file".into(),
            project_memory: vec![],
            operations: vec![],
        },
        pending_subtasks: vec![Subtask {
            id: "hello".into(),
            title: "Create a file named hello.txt whose entire content is the single line: hello from claude".into(),
            idempotent: true,
        }],
        writer: ws.writer(lease),
        model: Default::default(),
    };

    let mut run = adapter.start(request).await.expect("start");
    let mut events = Vec::new();
    let stop = tokio::time::timeout(Duration::from_secs(300), async {
        while let Some(event) = run.events.recv().await {
            println!("{}", serde_json::to_string(&event).unwrap_or_default());
            match &event {
                AgentEvent::Quota { .. } => {
                    let _ = run.control.send(ControlSignal::Ack).await;
                }
                AgentEvent::ApprovalRequested { request } => {
                    let _ = run
                        .control
                        .send(ControlSignal::ApprovalDecision {
                            id: request.id.clone(),
                            decision: if matches!(&request.action, continuum_core::ActionClass::UseTool { name, input } if name == "Write" && serde_json::from_str::<serde_json::Value>(input).ok().is_some_and(|v| v["file_path"].as_str().is_some_and(|p| std::path::Path::new(p) == dir.path().canonicalize().unwrap().join("hello.txt")))) { continuum_core::Decision::Approve } else { continuum_core::Decision::Deny },
                        })
                        .await;
                }
                AgentEvent::Stopped { reason } => {
                    let reason = reason.clone();
                    events.push(event);
                    return reason;
                }
                _ => {}
            }
            events.push(event);
        }
        StopReason::Crashed {
            message: "stream ended".into(),
        }
    })
    .await
    .expect("claude took longer than 5 minutes");

    assert_eq!(stop, StopReason::Completed);
    let content = std::fs::read_to_string(dir.path().join("hello.txt")).expect("hello.txt created");
    assert!(content.contains("hello from claude"));
    assert!(events
        .iter()
        .any(|e| matches!(e, AgentEvent::FileWritten { path, .. } if path == "hello.txt")));
    assert!(events
        .iter()
        .any(|e| matches!(e, AgentEvent::SubtaskCompleted { .. })));
}
