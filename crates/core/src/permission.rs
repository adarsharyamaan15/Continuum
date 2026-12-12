//! Permission and approval types.
//!
//! Approvals belong to the user and the task. A remembered **approval** is
//! reused only for the identical action in an identical context (same
//! provider, folder, sandbox, environment and policy); a remembered
//! **denial** applies to the identical action in any context.

use crate::ids::{AgentId, ApprovalId, SubtaskId};
use crate::operation::OperationObservation;
use serde::{Deserialize, Serialize};

/// A class of action that may need user approval.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ActionClass {
    UseTool {
        name: String,
        input: String,
    },
    RunCommand {
        program: String,
        args: Vec<String>,
    },
    NetworkAccess {
        host: Option<String>,
    },
    InstallDependency {
        name: String,
    },
    WriteOutsideWorkspace {
        path: String,
    },
    /// Re-running a non-idempotent subtask that was interrupted part-way.
    RetryNonIdempotentSubtask {
        subtask: SubtaskId,
    },
    /// Resuming after an operation whose outcome is unknown or partial
    /// (ADR 0007). Bound to one operation id.
    ResumeAfterUncertainOperation {
        operation: String,
        subject: String,
        /// The subtask the next agent would redo (and so may repeat it).
        #[serde(default)]
        redo_subtask: Option<SubtaskId>,
    },
}

impl ActionClass {
    /// Canonical key used to match an action against earlier decisions.
    pub fn key(&self) -> String {
        // Serialization of these plain enums cannot fail; fall back to Debug
        // formatting rather than panicking if that ever changes.
        serde_json::to_string(self).unwrap_or_else(|_| format!("{self:?}"))
    }

    pub fn describe(&self) -> String {
        match self {
            ActionClass::UseTool { name, input } => format!("use {name}: {input}"),
            ActionClass::RunCommand { program, args } => {
                format!("run `{} {}`", program, args.join(" "))
            }
            ActionClass::NetworkAccess { host } => match host {
                Some(h) => format!("access the network ({h})"),
                None => "access the network".into(),
            },
            ActionClass::InstallDependency { name } => format!("install dependency `{name}`"),
            ActionClass::WriteOutsideWorkspace { path } => {
                format!("write outside the workspace ({path})")
            }
            ActionClass::RetryNonIdempotentSubtask { subtask } => {
                format!("retry interrupted subtask `{subtask}`, which is not known to be safe to repeat")
            }
            ActionClass::ResumeAfterUncertainOperation {
                subject,
                redo_subtask,
                ..
            } => match redo_subtask {
                Some(id) => format!(
                    "continue after `{subject}` (outcome uncertain) and allow redoing subtask `{id}`, which may run it again"
                ),
                None => format!("continue after `{subject}`, whose outcome is uncertain"),
            },
        }
    }
}

/// The execution context an approval was given in. A remembered approval is
/// reused only for the identical action **in an identical context**: same
/// provider, working directory, sandbox mode, environment and project
/// security policy. Contains no secrets: the environment and policy are
/// represented by digests only.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ApprovalContext {
    pub provider: AgentId,
    pub working_directory: String,
    pub sandbox: String,
    /// Digest of the agent's process environment (names plus value hashes).
    pub environment: String,
    /// Digest of the project's security requirements; filled in by the
    /// orchestrator.
    #[serde(default)]
    pub policy: String,
}

impl ApprovalContext {
    /// Stable comparison key, or `None` when any part is unknown. Without a
    /// key a decision is never reused (fail closed).
    pub fn key(&self) -> Option<String> {
        let complete = !self.provider.as_str().is_empty()
            && !self.working_directory.is_empty()
            && !self.sandbox.is_empty()
            && !self.environment.is_empty()
            && !self.policy.is_empty();
        if !complete {
            return None;
        }
        serde_json::to_string(self).ok()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalRequest {
    pub id: ApprovalId,
    pub action: ActionClass,
    pub rationale: String,
    /// Where the action would run. `None` means unknown: the user can still
    /// decide, but the decision is never reused automatically.
    #[serde(default)]
    pub context: Option<ApprovalContext>,
    /// The operation this request would authorize, when the provider
    /// identifies it before it runs. Recorded in the operation ledger before
    /// the decision is made.
    #[serde(default)]
    pub operation: Option<Box<OperationObservation>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Approve,
    Deny,
}

/// How long a user's decision lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GrantScope {
    /// Only this request.
    Once,
    /// The identical action for the rest of this task, in the identical
    /// context (an approval) or in any context (a denial).
    Task,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserDecision {
    pub decision: Decision,
    pub scope: GrantScope,
}
