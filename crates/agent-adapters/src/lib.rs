//! Agent adapters.
//!
//! Every coding agent — mock, Claude Code, Codex, later Cursor — implements
//! [`AgentAdapter`]. The orchestrator only ever talks to this trait, so adding
//! a provider never touches orchestration logic.
//!
//! An execution is a pair of channels: the adapter streams normalized
//! [`AgentEvent`]s out, and receives [`ControlSignal`]s in. `completion`
//! resolves when the underlying agent (task or OS process) has really ended,
//! which is how the orchestrator confirms an agent is no longer modifying the
//! workspace before handing it to another.

pub mod acp;
pub mod claude;
pub mod codex;
pub mod discovery;
pub mod mock;
pub mod process;
pub mod registry;

pub use registry::AgentRegistry;

use async_trait::async_trait;
use continuum_core::capability::Assurance;
use continuum_core::{
    AgentEvent, AgentId, ContextPackage, ControlSignal, ExecutionSafety, QuotaSignal, Subtask,
    TaskId,
};
use continuum_workspace::GuardedWriter;
use serde::{Deserialize, Serialize};
use std::path::Path;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    Mock,
    Acp,
    ClaudeCode,
    Codex,
}

/// The provider capability matrix entry, declared (not guessed) by each
/// adapter. See `continuum_core::capability`.
pub use continuum_core::capability::ProviderCapabilities as Capabilities;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentDescriptor {
    pub id: AgentId,
    pub display_name: String,
    pub kind: AgentKind,
    /// True for mock agents. Every event they produce is stored as simulated.
    pub simulated: bool,
    pub capabilities: Capabilities,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Availability {
    Available,
    NotInstalled,
    NotAuthenticated,
    Unavailable { reason: String },
}

impl Availability {
    pub fn describe(&self) -> String {
        match self {
            Availability::Available => "available".into(),
            Availability::NotInstalled => "not installed".into(),
            Availability::NotAuthenticated => "not signed in".into(),
            Availability::Unavailable { reason } => format!("unavailable: {reason}"),
        }
    }
}

/// Everything an agent needs to work on a task.
#[derive(Debug)]
pub struct ExecutionRequest {
    pub task_id: TaskId,
    pub context: ContextPackage,
    /// Only the subtasks still to do. Completed ones are never sent.
    pub pending_subtasks: Vec<Subtask>,
    /// The only sanctioned way for in-process agents to modify the workspace.
    pub writer: GuardedWriter,
    /// The model and effort to run with; the default keeps the agent's own.
    pub model: continuum_core::models::ModelPick,
}

#[derive(Debug)]
pub struct AgentRun {
    pub events: mpsc::Receiver<AgentEvent>,
    pub control: mpsc::Sender<ControlSignal>,
    /// Resolves once the execution environment has been shut down, with a
    /// verdict on whether it is confirmed safe to hand the workspace to
    /// another agent. Adapters must not report `Safe` unless every process
    /// they started is confirmed gone and the workspace has stopped changing.
    pub completion: JoinHandle<ExecutionSafety>,
}

#[derive(Debug, thiserror::Error)]
pub enum AdapterError {
    #[error("agent unavailable: {0}")]
    Unavailable(String),
    #[error("failed to start agent: {0}")]
    StartFailed(String),
}

#[async_trait]
pub trait AgentAdapter: Send + Sync {
    fn descriptor(&self) -> &AgentDescriptor;

    fn id(&self) -> &AgentId {
        &self.descriptor().id
    }

    /// Installed, signed in and permitted to run right now?
    async fn availability(&self) -> Availability;

    /// Current usage telemetry, if the provider exposes any. Adapters must
    /// return an empty list or `TelemetryUnavailable` rather than guess.
    async fn quota_snapshot(&self) -> Vec<QuotaSignal>;

    /// How this agent is signed in and would be billed, established through
    /// the provider's supported interfaces (never by reading credentials).
    /// `workspace` matters because project-level settings can change the
    /// sign-in method. Adapters without a supported check must not claim
    /// anything: the default is "unverified", which blocks the agent.
    async fn assurance(&self, _workspace: &Path) -> Assurance {
        Assurance::unverified("this adapter has no supported billing check")
    }

    /// Like [`AgentAdapter::assurance`] but never served from a cache. The
    /// orchestrator calls this immediately before starting work, so execution
    /// never relies on a stale sign-in or billing check.
    async fn assurance_fresh(&self, workspace: &Path) -> Assurance {
        self.assurance(workspace).await
    }

    async fn start(&self, request: ExecutionRequest) -> Result<AgentRun, AdapterError>;
}
