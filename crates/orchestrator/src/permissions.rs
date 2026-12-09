//! Permission engine.
//!
//! Decisions are stored per task in SQLite, keyed by the canonical form of
//! the action. A task-scoped decision applies to every agent that later asks
//! for the identical action: a handoff never resets the user's approvals or
//! denials.

use continuum_checkpoint::PermissionGrant;
use continuum_core::{ActionClass, Decision, GrantScope};
use continuum_storage::ApprovalRecord;

/// The standing decision for `action`, if the user made a task-scoped one.
pub fn standing_decision(records: &[ApprovalRecord], action: &ActionClass) -> Option<Decision> {
    let key = action.key();
    records
        .iter()
        .rev()
        .find(|r| r.origin == "user" && r.scope == GrantScope::Task && r.action_key == key)
        .map(|r| r.decision)
}

/// Decisions the user made, for inclusion in checkpoints.
pub fn grants(records: &[ApprovalRecord]) -> Vec<PermissionGrant> {
    records
        .iter()
        .filter(|r| r.origin == "user")
        .filter_map(|r| {
            let action = serde_json::from_value(r.action.clone()).ok()?;
            Some(PermissionGrant {
                request_id: r.request_id.clone(),
                action,
                decision: r.decision,
                scope: r.scope,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use continuum_core::ApprovalId;

    fn record(
        action: &ActionClass,
        decision: Decision,
        scope: GrantScope,
        origin: &str,
    ) -> ApprovalRecord {
        ApprovalRecord {
            request_id: ApprovalId::new("r"),
            action: serde_json::to_value(action).expect("json"),
            action_key: action.key(),
            decision,
            scope,
            origin: origin.into(),
            agent: None,
            at: 0,
        }
    }

    #[test]
    fn task_scoped_denial_is_preserved() {
        let net = ActionClass::NetworkAccess { host: None };
        let records = vec![record(&net, Decision::Deny, GrantScope::Task, "user")];
        assert_eq!(standing_decision(&records, &net), Some(Decision::Deny));
    }

    #[test]
    fn once_scoped_decision_is_not_reused() {
        let cmd = ActionClass::RunCommand {
            program: "cargo".into(),
            args: vec!["test".into()],
        };
        let records = vec![record(&cmd, Decision::Approve, GrantScope::Once, "user")];
        assert_eq!(standing_decision(&records, &cmd), None);
    }

    #[test]
    fn different_arguments_are_a_different_action() {
        let test = ActionClass::RunCommand {
            program: "cargo".into(),
            args: vec!["test".into()],
        };
        let publish = ActionClass::RunCommand {
            program: "cargo".into(),
            args: vec!["publish".into()],
        };
        let records = vec![record(&test, Decision::Approve, GrantScope::Task, "user")];
        assert_eq!(standing_decision(&records, &publish), None);
    }

    #[test]
    fn latest_user_decision_wins() {
        let net = ActionClass::NetworkAccess { host: None };
        let records = vec![
            record(&net, Decision::Approve, GrantScope::Task, "user"),
            record(&net, Decision::Deny, GrantScope::Task, "user"),
        ];
        assert_eq!(standing_decision(&records, &net), Some(Decision::Deny));
    }
}
