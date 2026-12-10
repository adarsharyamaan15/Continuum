//! Permission engine.
//!
//! Decisions are stored per task in SQLite with the action's canonical key
//! and the execution context they were given in (see `ApprovalContext`).
//!
//! Reuse rules (the most recent matching user decision wins):
//! - A remembered **approval** is reused only for the identical action in an
//!   **identical context**: same provider, working directory, sandbox mode,
//!   environment digest and project security policy. If either side's
//!   context is unknown, it is never reused (fail closed).
//! - A remembered **denial** applies to the identical action in any context.
//!   Reusing a refusal can never authorize anything.
//! - "Once" decisions are never reused.
//! - Actions are compared exactly. Commands are not normalized, so
//!   `git push` and `git push --force` stay distinct.

use continuum_checkpoint::PermissionGrant;
use continuum_core::{ActionClass, Decision, GrantScope};
use continuum_storage::ApprovalRecord;

/// The standing decision for `action` in the given context, if any.
pub fn standing_decision(
    records: &[ApprovalRecord],
    action: &ActionClass,
    context_key: Option<&str>,
) -> Option<Decision> {
    let key = action.key();
    for record in records.iter().rev() {
        if record.origin != "user" || record.scope != GrantScope::Task || record.action_key != key {
            continue;
        }
        match record.decision {
            Decision::Deny => return Some(Decision::Deny),
            Decision::Approve => {
                if let (Some(now), Some(then)) = (context_key, record.context_key.as_deref()) {
                    if now == then {
                        return Some(Decision::Approve);
                    }
                }
                // Approved elsewhere or in an unknown context: keep looking
                // (an older denial would still apply), never reuse this one.
            }
        }
    }
    None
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
    use continuum_core::{AgentId, ApprovalContext, ApprovalId};

    fn ctx(provider: &str, dir: &str, env: &str, policy: &str) -> ApprovalContext {
        ApprovalContext {
            provider: AgentId::new(provider),
            working_directory: dir.into(),
            sandbox: "workspace-write".into(),
            environment: env.into(),
            policy: policy.into(),
        }
    }

    fn base() -> ApprovalContext {
        ctx("codex", "/work/app", "env-1", "policy-1")
    }

    fn cmd(command: &str) -> ActionClass {
        ActionClass::RunCommand {
            program: command.into(),
            args: vec![],
        }
    }

    fn record(
        action: &ActionClass,
        decision: Decision,
        scope: GrantScope,
        context: Option<&ApprovalContext>,
    ) -> ApprovalRecord {
        ApprovalRecord {
            request_id: ApprovalId::new("r"),
            action: serde_json::to_value(action).expect("json"),
            action_key: action.key(),
            decision,
            scope,
            origin: "user".into(),
            agent: None,
            at: 0,
            context_key: context.and_then(ApprovalContext::key),
        }
    }

    fn lookup(
        records: &[ApprovalRecord],
        action: &ActionClass,
        context: &ApprovalContext,
    ) -> Option<Decision> {
        standing_decision(records, action, context.key().as_deref())
    }

    #[test]
    fn identical_operation_in_identical_context_is_reused() {
        let records = vec![record(
            &cmd("npm test"),
            Decision::Approve,
            GrantScope::Task,
            Some(&base()),
        )];
        assert_eq!(
            lookup(&records, &cmd("npm test"), &base()),
            Some(Decision::Approve)
        );
    }

    #[test]
    fn any_material_change_requires_a_new_decision() {
        let records = vec![record(
            &cmd("npm test"),
            Decision::Approve,
            GrantScope::Task,
            Some(&base()),
        )];
        // Different arguments: no normalisation merges distinct commands.
        assert_eq!(
            lookup(&records, &cmd("npm test -- --updateSnapshot"), &base()),
            None
        );
        assert_eq!(lookup(&records, &cmd("npm  test"), &base()), None);
        // Different working directory, provider, environment or policy.
        assert_eq!(
            lookup(
                &records,
                &cmd("npm test"),
                &ctx("codex", "/work/other", "env-1", "policy-1")
            ),
            None
        );
        assert_eq!(
            lookup(
                &records,
                &cmd("npm test"),
                &ctx("claude-code", "/work/app", "env-1", "policy-1")
            ),
            None
        );
        assert_eq!(
            lookup(
                &records,
                &cmd("npm test"),
                &ctx("codex", "/work/app", "env-2", "policy-1")
            ),
            None
        );
        assert_eq!(
            lookup(
                &records,
                &cmd("npm test"),
                &ctx("codex", "/work/app", "env-1", "policy-2")
            ),
            None
        );
        let mut weaker = base();
        weaker.sandbox = "danger-full-access".into();
        assert_eq!(lookup(&records, &cmd("npm test"), &weaker), None);
    }

    #[test]
    fn unknown_context_is_never_reused_in_either_direction() {
        // Approval recorded without context (e.g. before this check existed).
        let records = vec![record(
            &cmd("npm test"),
            Decision::Approve,
            GrantScope::Task,
            None,
        )];
        assert_eq!(lookup(&records, &cmd("npm test"), &base()), None);
        // Request without a complete context.
        let records = vec![record(
            &cmd("npm test"),
            Decision::Approve,
            GrantScope::Task,
            Some(&base()),
        )];
        let mut incomplete = base();
        incomplete.policy = String::new();
        assert_eq!(lookup(&records, &cmd("npm test"), &incomplete), None);
        assert_eq!(standing_decision(&records, &cmd("npm test"), None), None);
    }

    #[test]
    fn denials_apply_in_any_context() {
        let records = vec![record(
            &cmd("git push"),
            Decision::Deny,
            GrantScope::Task,
            Some(&base()),
        )];
        assert_eq!(
            lookup(
                &records,
                &cmd("git push"),
                &ctx("claude-code", "/x", "e", "p")
            ),
            Some(Decision::Deny)
        );
        assert_eq!(
            standing_decision(&records, &cmd("git push"), None),
            Some(Decision::Deny)
        );
    }

    #[test]
    fn an_approval_elsewhere_does_not_hide_an_older_denial() {
        let records = vec![
            record(
                &cmd("git push"),
                Decision::Deny,
                GrantScope::Task,
                Some(&base()),
            ),
            record(
                &cmd("git push"),
                Decision::Approve,
                GrantScope::Task,
                Some(&ctx("codex", "/other", "env-1", "policy-1")),
            ),
        ];
        assert_eq!(
            lookup(&records, &cmd("git push"), &base()),
            Some(Decision::Deny)
        );
        assert_eq!(
            lookup(
                &records,
                &cmd("git push"),
                &ctx("codex", "/other", "env-1", "policy-1")
            ),
            Some(Decision::Approve)
        );
    }

    #[test]
    fn once_scoped_decisions_are_never_reused() {
        let records = vec![record(
            &cmd("npm test"),
            Decision::Approve,
            GrantScope::Once,
            Some(&base()),
        )];
        assert_eq!(lookup(&records, &cmd("npm test"), &base()), None);
    }
}
