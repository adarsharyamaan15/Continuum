//! Permission and approval types.
//!
//! Approvals belong to the user and the task, not to an agent. A decision the
//! user made while Claude was running still applies after Codex takes over.

use crate::ids::{ApprovalId, SubtaskId};
use serde::{Deserialize, Serialize};

/// A class of action that may need user approval.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ActionClass {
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
                format!("retry interrupted non-idempotent subtask `{subtask}`")
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalRequest {
    pub id: ApprovalId,
    pub action: ActionClass,
    pub rationale: String,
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
    /// Every identical action for the rest of this task, whichever agent asks.
    Task,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserDecision {
    pub decision: Decision,
    pub scope: GrantScope,
}
