//! Routes agent approval requests to the window and waits for the user.

use async_trait::async_trait;
use continuum_core::{ActionClass, ApprovalRequest, Decision, GrantScope, TaskId, UserDecision};
use continuum_orchestrator::ApprovalResolver;
use continuum_storage::Store;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};
use tokio::sync::oneshot;

pub const APPROVAL_EVENT: &str = "continuum-approval";

#[derive(Serialize, Clone)]
pub struct ApprovalPrompt {
    pub project_id: String,
    pub task_id: String,
    pub request_id: String,
    pub action: String,
    pub rationale: String,
    /// Whether "remember for this task" can apply: only when the execution
    /// context (provider, folder, sandbox, environment, policy) is known.
    pub reusable: bool,
    /// Where the action would run, for display.
    pub working_directory: Option<String>,
    /// `operation_review` (an uncertain outcome to check before resuming),
    /// `retry` (repeat an interrupted request) or `action`.
    pub kind: &'static str,
    /// For `operation_review`: the ledger operation to show.
    pub operation_id: Option<String>,
}

pub struct UiResolver {
    app: AppHandle,
    store: Arc<Store>,
    pending: Mutex<HashMap<String, (ApprovalPrompt, oneshot::Sender<UserDecision>)>>,
}

impl UiResolver {
    pub fn new(app: AppHandle, store: Arc<Store>) -> Self {
        Self {
            app,
            store,
            pending: Mutex::new(HashMap::new()),
        }
    }

    pub fn answer(&self, request_id: &str, decision: UserDecision) -> bool {
        let entry = self
            .pending
            .lock()
            .ok()
            .and_then(|mut p| p.remove(request_id));
        match entry {
            Some((_, tx)) => tx.send(decision).is_ok(),
            None => false,
        }
    }

    /// Prompts still waiting for the user (e.g. after the window reloads).
    pub fn waiting(&self) -> Vec<ApprovalPrompt> {
        self.pending
            .lock()
            .map(|p| p.values().map(|(prompt, _)| prompt.clone()).collect())
            .unwrap_or_default()
    }
}

#[async_trait]
impl ApprovalResolver for UiResolver {
    async fn resolve(&self, task: &TaskId, request: &ApprovalRequest) -> UserDecision {
        let project_id = self
            .store
            .task(task)
            .map(|t| t.project_id.to_string())
            .unwrap_or_default();
        let prompt = ApprovalPrompt {
            project_id,
            task_id: task.to_string(),
            request_id: request.id.to_string(),
            action: request.action.describe(),
            rationale: request.rationale.clone(),
            // Review and retry decisions are bound to one operation or one
            // interruption, never remembered.
            reusable: matches!(
                request.action,
                ActionClass::RunCommand { .. }
                    | ActionClass::NetworkAccess { .. }
                    | ActionClass::InstallDependency { .. }
                    | ActionClass::WriteOutsideWorkspace { .. }
            ) && request.context.as_ref().and_then(|c| c.key()).is_some(),
            operation_id: match &request.action {
                ActionClass::ResumeAfterUncertainOperation { operation, .. } => {
                    Some(operation.clone())
                }
                _ => None,
            },
            kind: match request.action {
                ActionClass::ResumeAfterUncertainOperation { .. } => "operation_review",
                ActionClass::RetryNonIdempotentSubtask { .. } => "retry",
                _ => "action",
            },
            working_directory: request
                .context
                .as_ref()
                .map(|c| c.working_directory.clone()),
        };
        let (tx, rx) = oneshot::channel();
        if let Ok(mut pending) = self.pending.lock() {
            pending.insert(request.id.to_string(), (prompt.clone(), tx));
        }
        let _ = self.app.emit(APPROVAL_EVENT, prompt);
        // If the window goes away without answering, the safe answer is no.
        rx.await.unwrap_or(UserDecision {
            decision: Decision::Deny,
            scope: GrantScope::Once,
        })
    }
}
