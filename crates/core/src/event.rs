//! The normalized agent event protocol.
//!
//! Every adapter (mock, Claude Code, Codex, …) translates its native stream
//! into these events. The orchestrator records each one in the append-only
//! event store, which is why checkpoints can be rebuilt from observed facts
//! instead of relying on an agent's own summary.

use crate::ids::{ApprovalId, SubtaskId};
use crate::operation::{OperationEvent, OperationObservation};
use crate::permission::{ApprovalRequest, Decision};
use crate::quota::QuotaSignal;
use crate::Millis;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentEvent {
    Message {
        text: String,
    },
    SubtaskStarted {
        subtask: SubtaskId,
    },
    FileWritten {
        path: String,
        sha256: String,
    },
    FileDeleted {
        path: String,
    },
    CommandExecuted {
        program: String,
        args: Vec<String>,
        exit_code: i32,
        output_excerpt: String,
        /// True when the command affects something outside the workspace
        /// (deploys, publishes, sends messages). Such commands are never
        /// repeated automatically after a handoff.
        external_side_effect: bool,
    },
    TestResult {
        suite: String,
        passed: u32,
        failed: u32,
    },
    DecisionRecorded {
        summary: String,
    },
    ErrorObserved {
        message: String,
    },
    SubtaskCompleted {
        subtask: SubtaskId,
    },
    Quota {
        signal: QuotaSignal,
    },
    ApprovalRequested {
        // Boxed: keeps `AgentEvent` small.
        request: Box<ApprovalRequest>,
    },
    Stopped {
        reason: StopReason,
    },
    /// A supervised OS process group was started for this execution. Kept in
    /// the event log so that, after an application crash, Continuum can find
    /// and stop the processes before any other agent touches the workspace.
    ProcessStarted {
        pid: i32,
        pgid: i32,
        /// Start time as reported by the OS; guards against PID reuse.
        started: String,
        command: String,
    },
    /// A lifecycle report about one significant operation (command, file
    /// change, tool call), recorded in the operation ledger (ADR 0007).
    Operation {
        // Boxed: keeps `AgentEvent` small.
        observation: Box<OperationObservation>,
        event: OperationEvent,
    },
}

impl AgentEvent {
    /// Stable name used as the `kind` column in the event store.
    pub fn kind(&self) -> &'static str {
        match self {
            AgentEvent::Message { .. } => "message",
            AgentEvent::SubtaskStarted { .. } => "subtask_started",
            AgentEvent::FileWritten { .. } => "file_written",
            AgentEvent::FileDeleted { .. } => "file_deleted",
            AgentEvent::CommandExecuted { .. } => "command_executed",
            AgentEvent::TestResult { .. } => "test_result",
            AgentEvent::DecisionRecorded { .. } => "decision_recorded",
            AgentEvent::ErrorObserved { .. } => "error_observed",
            AgentEvent::SubtaskCompleted { .. } => "subtask_completed",
            AgentEvent::Quota { .. } => "quota",
            AgentEvent::ApprovalRequested { .. } => "approval_requested",
            AgentEvent::Stopped { .. } => "stopped",
            AgentEvent::ProcessStarted { .. } => "process_started",
            AgentEvent::Operation { .. } => "operation",
        }
    }
}

/// Why an agent run ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StopReason {
    /// The agent believes it finished every subtask it was given.
    Completed,
    /// The agent honoured a graceful-stop request at a safe boundary.
    GracefulStop,
    /// The provider refused further work (confirmed limit event).
    UsageLimitReached {
        window: Option<String>,
        resets_at: Option<Millis>,
    },
    Cancelled,
    Crashed {
        message: String,
    },
    /// The agent cannot proceed without something the user denied.
    Blocked {
        reason: String,
    },
}

/// Messages from the orchestrator to a running agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ControlSignal {
    /// Finish the current safe unit of work, then stop.
    RequestGracefulStop,
    /// Stop as soon as possible.
    Cancel,
    ApprovalDecision {
        id: ApprovalId,
        decision: Decision,
    },
    /// Acknowledges a quota signal without asking the agent to stop. Real
    /// adapters ignore it; mock agents use it as a deterministic sync point.
    Ack,
}

/// Whether an execution environment is confirmed safe to hand to another
/// agent: every process it started has exited and the workspace has stopped
/// changing. Anything uncertain is `Unsafe` (fail closed).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ExecutionSafety {
    Safe,
    Unsafe { reason: String },
}

impl ExecutionSafety {
    pub fn is_safe(&self) -> bool {
        matches!(self, ExecutionSafety::Safe)
    }

    /// Combines two verdicts; any unsafe part makes the whole unsafe.
    pub fn and(self, other: ExecutionSafety) -> ExecutionSafety {
        match (self, other) {
            (ExecutionSafety::Safe, ExecutionSafety::Safe) => ExecutionSafety::Safe,
            (ExecutionSafety::Unsafe { reason: a }, ExecutionSafety::Unsafe { reason: b }) => {
                ExecutionSafety::Unsafe {
                    reason: format!("{a}; {b}"),
                }
            }
            (unsafe_one @ ExecutionSafety::Unsafe { .. }, _) | (_, unsafe_one) => unsafe_one,
        }
    }
}
