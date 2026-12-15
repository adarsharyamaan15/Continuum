//! LIVE test against the real Codex CLI. It is ignored by default because it
//! uses the developer's own ChatGPT/Codex allowance. Run it deliberately:
//!
//! ```text
//! cargo test -p continuum-agents --test live_codex -- --ignored --nocapture
//! ```

use continuum_agents::codex::CodexAdapter;
use continuum_agents::{AgentAdapter, Availability, ExecutionRequest};
use continuum_core::{
    AgentEvent, ContextPackage, ControlSignal, Provenance, QuotaSignal, StopReason, Subtask,
    SystemClock, TaskId, TelemetrySource,
};
use continuum_workspace::Workspace;
use std::sync::Arc;
use std::time::Duration;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "uses the real Codex CLI and the developer's ChatGPT allowance"]
async fn codex_completes_a_small_real_task() {
    let adapter = CodexAdapter::new(Arc::new(SystemClock));
    assert_eq!(
        adapter.availability().await,
        Availability::Available,
        "codex must be installed and signed in"
    );

    let dir = tempfile::tempdir().expect("tmp");
    std::process::Command::new("git")
        .arg("-C")
        .arg(dir.path())
        .args(["init", "-q"])
        .status()
        .expect("git");
    let ws = Workspace::open(dir.path()).expect("ws");
    let lease = ws.acquire(&"codex".into()).expect("lease");
    let task_id = TaskId::new("live");
    let request = ExecutionRequest {
        task_id: task_id.clone(),
        context: ContextPackage {
            task_id,
            objective: "Smoke test".into(),
            acceptance_criteria: vec![],
            constraints: vec!["Only create the one file asked for.".into()],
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
            title: "Create a file named hello.txt whose entire content is the single line: hello from codex".into(),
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
                            decision: continuum_core::Decision::Deny,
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
    .expect("codex took longer than 5 minutes");

    assert_eq!(stop, StopReason::Completed);
    let content = std::fs::read_to_string(dir.path().join("hello.txt")).expect("hello.txt created");
    assert!(content.contains("hello from codex"));
    assert!(events
        .iter()
        .any(|e| matches!(e, AgentEvent::FileWritten { path, .. } if path == "hello.txt")));
    assert!(events.iter().any(|e| matches!(
        e,
        AgentEvent::Quota { signal: QuotaSignal::Reading { reading } }
            if reading.provenance == Provenance::Confirmed && reading.source == TelemetrySource::Provider
    )));
    assert!(events
        .iter()
        .any(|e| matches!(e, AgentEvent::SubtaskCompleted { .. })));
}
