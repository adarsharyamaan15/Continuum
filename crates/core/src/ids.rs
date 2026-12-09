//! Strongly typed string identifiers.
//!
//! Distinct newtypes stop a `TaskId` from being passed where an `AgentId` is
//! expected. They serialize as plain strings.

use serde::{Deserialize, Serialize};
use std::fmt;

macro_rules! string_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub fn new(value: impl Into<String>) -> Self {
                Self(value.into())
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                Self(value.to_owned())
            }
        }
    };
}

string_id!(
    /// A workspace (project directory) registered with Continuum.
    ProjectId
);
string_id!(
    /// A user task: one objective, executed by one or more agents over time.
    TaskId
);
string_id!(
    /// A coding agent, e.g. `mock-claude`, `claude-code`, `codex`.
    AgentId
);
string_id!(
    /// A step of a task's plan.
    SubtaskId
);
string_id!(
    /// A persisted execution checkpoint.
    CheckpointId
);
string_id!(
    /// An approval request raised by an agent.
    ApprovalId
);

/// Generates a random identifier with a readable prefix, e.g. `task_3f9a…`.
pub fn generate_id(prefix: &str) -> String {
    format!("{prefix}_{}", uuid::Uuid::new_v4().simple())
}
