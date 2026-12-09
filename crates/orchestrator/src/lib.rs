//! The Continuum orchestration engine.
//!
//! The [`Orchestrator`] owns a task's lifecycle: it picks an agent, records
//! every event, watches quota signals, prepares and performs handoffs, recovers
//! from failures and restarts, and verifies the result. See
//! `docs/ARCHITECTURE.md` for the full lifecycle.

mod engine;
mod permissions;
mod resolver;

pub use engine::{
    Orchestrator, OrchestratorConfig, OrchestratorError, OrchestratorEvent, TaskOutcome,
};
pub use resolver::{ApprovalResolver, ScriptedResolver};
