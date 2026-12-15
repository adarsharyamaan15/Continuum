//! Task specification and the validated task state machine.

use crate::ids::SubtaskId;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fmt;

/// Lifecycle state of a task. Every change goes through
/// [`TaskState::can_transition_to`] and is persisted before it takes effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    Queued,
    Preparing,
    Running,
    HandoffPreparing,
    Checkpointing,
    Interrupted,
    Recovering,
    Resuming,
    Verifying,
    Completed,
    Failed,
    Paused,
    AwaitingApproval,
    Cancelled,
}

impl TaskState {
    pub const ALL: [TaskState; 14] = [
        TaskState::Queued,
        TaskState::Preparing,
        TaskState::Running,
        TaskState::HandoffPreparing,
        TaskState::Checkpointing,
        TaskState::Interrupted,
        TaskState::Recovering,
        TaskState::Resuming,
        TaskState::Verifying,
        TaskState::Completed,
        TaskState::Failed,
        TaskState::Paused,
        TaskState::AwaitingApproval,
        TaskState::Cancelled,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            TaskState::Queued => "queued",
            TaskState::Preparing => "preparing",
            TaskState::Running => "running",
            TaskState::HandoffPreparing => "handoff_preparing",
            TaskState::Checkpointing => "checkpointing",
            TaskState::Interrupted => "interrupted",
            TaskState::Recovering => "recovering",
            TaskState::Resuming => "resuming",
            TaskState::Verifying => "verifying",
            TaskState::Completed => "completed",
            TaskState::Failed => "failed",
            TaskState::Paused => "paused",
            TaskState::AwaitingApproval => "awaiting_approval",
            TaskState::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Option<TaskState> {
        Self::ALL.into_iter().find(|s| s.as_str() == value)
    }

    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            TaskState::Completed | TaskState::Failed | TaskState::Cancelled
        )
    }

    /// States in which an agent may be executing or the orchestrator is
    /// mid-operation. Finding a task in one of these at startup means the
    /// application stopped unexpectedly.
    pub fn is_in_flight(self) -> bool {
        matches!(
            self,
            TaskState::Preparing
                | TaskState::Running
                | TaskState::HandoffPreparing
                | TaskState::Checkpointing
                | TaskState::Recovering
                | TaskState::Resuming
                | TaskState::Verifying
                | TaskState::AwaitingApproval
        )
    }

    /// The explicit transition table. Anything not listed is rejected.
    pub fn allowed_next(self) -> &'static [TaskState] {
        use TaskState::*;
        match self {
            Queued => &[Preparing, Cancelled],
            Preparing => &[Running, Verifying, Paused, Failed, Cancelled, Interrupted],
            Running => &[
                HandoffPreparing,
                AwaitingApproval,
                Interrupted,
                Verifying,
                Paused,
                Failed,
                Cancelled,
            ],
            HandoffPreparing => &[
                Checkpointing,
                AwaitingApproval,
                Interrupted,
                Failed,
                Cancelled,
            ],
            Checkpointing => &[Resuming, Verifying, Paused, Failed, Cancelled, Interrupted],
            Interrupted => &[Recovering, Cancelled],
            Recovering => &[Checkpointing, Paused, Failed, Cancelled, Interrupted],
            Resuming => &[Running, Verifying, Paused, Failed, Cancelled, Interrupted],
            Verifying => &[Completed, Failed, Cancelled, Interrupted],
            Paused => &[Resuming, Recovering, Cancelled],
            AwaitingApproval => &[
                Running,
                HandoffPreparing,
                Interrupted,
                Paused,
                Failed,
                Cancelled,
            ],
            Completed | Failed | Cancelled => &[],
        }
    }

    pub fn can_transition_to(self, next: TaskState) -> bool {
        self.allowed_next().contains(&next)
    }
}

impl fmt::Display for TaskState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One step of the task plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subtask {
    pub id: SubtaskId,
    pub title: String,
    /// Whether re-running this subtask after a partial execution is safe.
    /// Non-idempotent subtasks (e.g. "publish a package") are never retried
    /// automatically after an interruption.
    pub idempotent: bool,
}

/// A machine-checkable completion condition, evaluated against the workspace.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AcceptanceCriterion {
    FileExists { path: String },
    FileContains { path: String, needle: String },
    AllSubtasksCompleted,
}

/// What the user asked for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskSpec {
    pub objective: String,
    pub acceptance_criteria: Vec<AcceptanceCriterion>,
    /// User instructions and constraints that every agent must honour.
    pub constraints: Vec<String>,
    pub subtasks: Vec<Subtask>,
    /// Agents to try first, in order. Empty means automatic selection.
    #[serde(default)]
    pub preferred_agents: Vec<crate::ids::AgentId>,
    /// The model and effort to run each agent with, by agent id (from the
    /// screen the request came from). Agents not listed use their default.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub models: std::collections::BTreeMap<String, crate::models::ModelPick>,
}

impl TaskSpec {
    pub fn validate(&self) -> Result<(), String> {
        if self.objective.trim().is_empty() {
            return Err("objective must not be empty".into());
        }
        if self.subtasks.is_empty() {
            return Err("a task needs at least one subtask".into());
        }
        let mut seen = HashSet::new();
        for subtask in &self.subtasks {
            if !seen.insert(subtask.id.clone()) {
                return Err(format!("duplicate subtask id `{}`", subtask.id));
            }
        }
        Ok(())
    }

    pub fn subtask(&self, id: &SubtaskId) -> Option<&Subtask> {
        self.subtasks.iter().find(|s| &s.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_states_have_no_exits() {
        for state in TaskState::ALL {
            if state.is_terminal() {
                assert!(state.allowed_next().is_empty(), "{state} must be terminal");
            }
        }
    }

    #[test]
    fn every_non_terminal_state_can_be_cancelled() {
        for state in TaskState::ALL {
            if !state.is_terminal() {
                assert!(
                    state.can_transition_to(TaskState::Cancelled),
                    "{state} cannot be cancelled"
                );
            }
        }
    }

    #[test]
    fn every_in_flight_state_can_be_interrupted() {
        for state in TaskState::ALL.into_iter().filter(|s| s.is_in_flight()) {
            assert!(
                state.can_transition_to(TaskState::Interrupted),
                "{state} cannot be interrupted, so a crash in it could not be recovered"
            );
        }
    }

    #[test]
    fn handoff_path_is_valid() {
        use TaskState::*;
        let path = [
            Queued,
            Preparing,
            Running,
            HandoffPreparing,
            Checkpointing,
            Resuming,
            Running,
            Verifying,
            Completed,
        ];
        for pair in path.windows(2) {
            assert!(
                pair[0].can_transition_to(pair[1]),
                "{} -> {}",
                pair[0],
                pair[1]
            );
        }
    }

    #[test]
    fn illegal_transitions_are_rejected() {
        assert!(!TaskState::Queued.can_transition_to(TaskState::Completed));
        assert!(!TaskState::Running.can_transition_to(TaskState::Resuming));
        assert!(!TaskState::Completed.can_transition_to(TaskState::Running));
    }

    #[test]
    fn state_names_round_trip() {
        for state in TaskState::ALL {
            assert_eq!(TaskState::parse(state.as_str()), Some(state));
        }
    }

    #[test]
    fn spec_rejects_duplicate_subtasks() {
        let s = Subtask {
            id: "a".into(),
            title: "A".into(),
            idempotent: true,
        };
        let spec = TaskSpec {
            objective: "x".into(),
            acceptance_criteria: vec![],
            constraints: vec![],
            subtasks: vec![s.clone(), s],
            preferred_agents: vec![],
            models: Default::default(),
        };
        assert!(spec.validate().is_err());
    }
}
