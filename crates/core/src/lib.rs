//! Shared domain types for Continuum.
//!
//! This crate has no I/O. It defines the vocabulary every other crate speaks:
//! identifiers, the task state machine, the normalized agent event protocol,
//! quota telemetry signals, permission types and the context package handed to
//! an incoming agent.

pub mod capability;
pub mod clock;
pub mod context;
pub mod event;
pub mod grant;
pub mod ids;
pub mod memory;
pub mod models;
pub mod operation;
pub mod permission;
pub mod quota;
pub mod redact;
pub mod role;
pub mod router;
pub mod skills;
pub mod stack;
pub mod task;
pub mod team;
pub mod team_builder;
pub mod tokens;

pub use clock::{Clock, ManualClock, Millis, SystemClock};
pub use context::{ContextPackage, MemoryNote};
pub use event::{AgentEvent, ControlSignal, ExecutionSafety, StopReason};
pub use ids::{generate_id, AgentId, ApprovalId, CheckpointId, ProjectId, SubtaskId, TaskId};
pub use permission::{
    ActionClass, ApprovalContext, ApprovalRequest, Decision, GrantScope, UserDecision,
};
pub use quota::{
    Provenance, QuotaSignal, TelemetryCapability, TelemetrySource, UsageWindowReading,
};
pub use task::{AcceptanceCriterion, Subtask, TaskSpec, TaskState};
