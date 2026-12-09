//! How approval requests reach the user.
//!
//! The desktop app will implement [`ApprovalResolver`] by showing a prompt and
//! awaiting the click. Tests and the demo use [`ScriptedResolver`].

use async_trait::async_trait;
use continuum_core::{ApprovalRequest, Decision, GrantScope, TaskId, UserDecision};
use std::sync::atomic::{AtomicUsize, Ordering};

#[async_trait]
pub trait ApprovalResolver: Send + Sync {
    async fn resolve(&self, task: &TaskId, request: &ApprovalRequest) -> UserDecision;
}

/// Answers every request with the same decision and counts how often it was
/// asked.
#[derive(Debug)]
pub struct ScriptedResolver {
    decision: UserDecision,
    calls: AtomicUsize,
}

impl ScriptedResolver {
    pub fn new(decision: Decision, scope: GrantScope) -> Self {
        Self {
            decision: UserDecision { decision, scope },
            calls: AtomicUsize::new(0),
        }
    }

    pub fn approve_for_task() -> Self {
        Self::new(Decision::Approve, GrantScope::Task)
    }

    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl ApprovalResolver for ScriptedResolver {
    async fn resolve(&self, _task: &TaskId, _request: &ApprovalRequest) -> UserDecision {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.decision
    }
}
