//! Pure translation from Codex app-server messages to Continuum's normalized
//! types. Kept free of I/O so it can be unit-tested against recorded shapes.

use crate::process::excerpt;
use continuum_core::capability::{Assurance, AuthMethod, BillingAssurance, OverageRisk};
use continuum_core::operation::{
    pattern_risk, FinishStatus, OperationEvent, OperationKind, OperationObservation,
    SandboxEvidence, Scope,
};
use continuum_core::ApprovalContext;
use continuum_core::{
    ActionClass, AgentEvent, Millis, Provenance, TelemetrySource, UsageWindowReading,
};
use serde_json::Value;

/// Names a usage window by its length: Codex reports a 300-minute and a
/// 10080-minute window.
pub fn window_name(minutes: Option<i64>, slot: &str) -> String {
    match minutes {
        Some(300) => "five_hour".into(),
        Some(10080) => "weekly".into(),
        Some(m) => format!("{m}_minute"),
        None => slot.into(),
    }
}

/// Confirmed readings from an `account/rateLimits/read` result or an
/// `account/rateLimits/updated` notification (both carry `rateLimits`).
pub fn readings(payload: &Value, now: Millis) -> Vec<UsageWindowReading> {
    let Some(limits) = payload.get("rateLimits") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for slot in ["primary", "secondary"] {
        let Some(window) = limits.get(slot).filter(|w| !w.is_null()) else {
            continue;
        };
        let Some(used) = window.get("usedPercent").and_then(Value::as_f64) else {
            continue;
        };
        let minutes = window.get("windowDurationMins").and_then(Value::as_i64);
        out.push(UsageWindowReading {
            window: window_name(minutes, slot),
            used_percent: Some(used),
            window_minutes: minutes,
            resets_at: window
                .get("resetsAt")
                .and_then(Value::as_i64)
                .map(|s| s * 1000),
            provenance: Provenance::Confirmed,
            source: TelemetrySource::Provider,
            observed_at: now,
        });
    }
    out
}

/// True when an error payload says the account's usage limit was hit.
pub fn is_usage_limit(error: &Value) -> bool {
    let info = error.get("codexErrorInfo");
    let code_matches = |v: &Value| {
        v.as_str()
            .is_some_and(|s| s == "usageLimitExceeded" || s == "sessionBudgetExceeded")
    };
    if info.is_some_and(code_matches) {
        return true;
    }
    error
        .get("message")
        .and_then(Value::as_str)
        .is_some_and(|m| m.to_lowercase().contains("usage limit"))
}

/// Events for a completed thread item. File changes are not mapped here:
/// the change tracker reports them with real on-disk hashes.
pub fn events_for_item(item: &Value) -> Vec<AgentEvent> {
    let kind = item.get("type").and_then(Value::as_str).unwrap_or_default();
    match kind {
        "agentMessage" => item
            .get("text")
            .and_then(Value::as_str)
            .filter(|t| !t.trim().is_empty())
            .map(|text| {
                vec![AgentEvent::Message {
                    text: text.to_owned(),
                }]
            })
            .unwrap_or_default(),
        "commandExecution" => {
            let status = item
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if status == "declined" {
                return Vec::new();
            }
            let command = item
                .get("command")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let exit_code = item
                .get("exitCode")
                .and_then(Value::as_i64)
                .and_then(|c| i32::try_from(c).ok())
                .unwrap_or(if status == "completed" { 0 } else { -1 });
            let output = item
                .get("aggregatedOutput")
                .and_then(Value::as_str)
                .unwrap_or_default();
            vec![AgentEvent::CommandExecuted {
                program: command.to_owned(),
                args: Vec::new(),
                exit_code,
                output_excerpt: excerpt(output, 1500),
                // Raised by recognisable patterns only; `false` means "not
                // recognised", never "known to be local".
                external_side_effect: matches!(pattern_risk(command), Some((Scope::External, _))),
            }]
        }
        "plan" => item
            .get("text")
            .and_then(Value::as_str)
            .map(|t| {
                vec![AgentEvent::DecisionRecorded {
                    summary: format!("Plan: {t}"),
                }]
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// The sandbox Codex reports it actually applied to a thread (the
/// `thread/start` response's `sandbox`), as opposed to what was requested.
/// `None` if the response has no recognisable policy.
pub fn sandbox_evidence(thread_response: &Value) -> Option<SandboxEvidence> {
    let sandbox = thread_response.get("sandbox")?;
    let policy = sandbox.get("type").and_then(Value::as_str)?.to_owned();
    // `externalSandbox` reports network as a string; anything but a boolean
    // stays unknown.
    let network_access = sandbox.get("networkAccess").and_then(Value::as_bool);
    let network_access = match (policy.as_str(), network_access) {
        // The schema defaults these to `false` when omitted.
        ("workspaceWrite" | "readOnly", None) => Some(false),
        (_, n) => n,
    };
    let writable_roots = sandbox
        .get("writableRoots")
        .and_then(Value::as_array)
        .map(|roots| {
            roots
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    Some(SandboxEvidence {
        policy,
        network_access,
        writable_roots,
    })
}

/// The ledger observation for a thread item that is a significant operation
/// (command, file change, MCP tool call). `None` for other items.
pub fn operation_for_item(
    item: &Value,
    thread: &str,
    sandbox: Option<&SandboxEvidence>,
) -> Option<OperationObservation> {
    let kind = item.get("type").and_then(Value::as_str)?;
    let id = item.get("id").and_then(Value::as_str).map(str::to_owned);
    let text = |key: &str| item.get(key).and_then(Value::as_str).map(str::to_owned);
    let (kind, subject, paths, hints) = match kind {
        "commandExecution" => {
            let hints = item
                .get("commandActions")
                .and_then(Value::as_array)
                .map(|actions| {
                    actions
                        .iter()
                        .filter_map(|a| a.get("type").and_then(Value::as_str))
                        .map(|t| format!("Codex's best-effort parsing: {t}"))
                        .collect()
                })
                .unwrap_or_default();
            (
                OperationKind::Command,
                text("command").unwrap_or_else(|| "(command not reported)".into()),
                Vec::new(),
                hints,
            )
        }
        "fileChange" => {
            let paths: Vec<String> = item
                .get("changes")
                .and_then(Value::as_array)
                .map(|c| {
                    c.iter()
                        .filter_map(|c| c.get("path").and_then(Value::as_str))
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            let subject = if paths.is_empty() {
                "file change (paths not reported)".to_owned()
            } else {
                format!("change {}", paths.join(", "))
            };
            (OperationKind::FileChange, subject, paths, Vec::new())
        }
        "mcpToolCall" => {
            let hints = match item.get("readOnlyHint").and_then(Value::as_bool) {
                Some(true) => vec!["the tool declares itself read-only (advisory)".to_owned()],
                _ => Vec::new(),
            };
            (
                OperationKind::ToolCall,
                format!(
                    "tool {}/{}",
                    text("server").unwrap_or_else(|| "?".into()),
                    text("tool").unwrap_or_else(|| "?".into())
                ),
                Vec::new(),
                hints,
            )
        }
        _ => return None,
    };
    Some(OperationObservation {
        session: Some(thread.to_owned()),
        item: id,
        kind,
        subject,
        cwd: text("cwd"),
        sandbox: sandbox.cloned(),
        hints,
        paths,
    })
}

/// The terminal ledger event for a completed item, from its reported
/// status. `inProgress` (or anything unrecognised) yields `None`, which
/// leaves the outcome unknown.
pub fn finish_for_item(item: &Value) -> Option<OperationEvent> {
    let status = item.get("status").and_then(Value::as_str)?;
    let exit_code = item
        .get("exitCode")
        .and_then(Value::as_i64)
        .and_then(|c| i32::try_from(c).ok());
    let status = match status {
        "completed" => FinishStatus::Completed,
        "failed" => FinishStatus::Failed,
        "declined" => FinishStatus::Declined,
        _ => return None,
    };
    Some(OperationEvent::Finished { status, exit_code })
}

/// The ledger observation for an approval request, which Codex sends before
/// the operation runs. Uses the item id so later item reports correlate.
pub fn operation_for_approval(
    method: &str,
    params: &Value,
    sandbox: Option<&SandboxEvidence>,
) -> Option<OperationObservation> {
    let text = |key: &str| params.get(key).and_then(Value::as_str).map(str::to_owned);
    let (kind, subject) = match method {
        "item/commandExecution/requestApproval" => (OperationKind::Command, text("command")?),
        "item/fileChange/requestApproval" => (
            OperationKind::FileChange,
            match text("grantRoot") {
                Some(root) => format!("write under {root}"),
                None => "file change outside the sandbox".into(),
            },
        ),
        _ => return None,
    };
    Some(OperationObservation {
        session: text("threadId"),
        item: text("itemId"),
        kind,
        subject,
        cwd: text("cwd"),
        sandbox: sandbox.cloned(),
        hints: Vec::new(),
        paths: Vec::new(),
    })
}

/// How a server→client approval request maps onto Continuum's permission
/// model, together with the context it applies to. `None` means the request
/// can't be identified safely and is refused.
///
/// - Commands keep Codex's exact command string (no normalisation) and the
///   command's own working directory. A request without a command is refused;
///   one without a working directory gets no context, so it can be answered
///   but never remembered.
/// - File changes outside the sandbox are scoped by `grantRoot`. Without it
///   the request is tied to its item id and gets no context.
pub fn approval_action(
    method: &str,
    params: &Value,
    base: &ApprovalContext,
) -> Option<(ActionClass, String, Option<ApprovalContext>)> {
    let reason = params
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("Codex needs permission to continue")
        .to_owned();
    match method {
        "item/commandExecution/requestApproval" => {
            let command = params
                .get("command")
                .and_then(Value::as_str)
                .filter(|c| !c.trim().is_empty())?
                .to_owned();
            let context = params
                .get("cwd")
                .and_then(Value::as_str)
                .filter(|d| !d.is_empty())
                .map(|cwd| ApprovalContext {
                    working_directory: cwd.to_owned(),
                    ..base.clone()
                });
            Some((
                ActionClass::RunCommand {
                    program: command,
                    args: Vec::new(),
                },
                reason,
                context,
            ))
        }
        "item/fileChange/requestApproval" => {
            match params.get("grantRoot").and_then(Value::as_str) {
                Some(root) if !root.is_empty() => Some((
                    ActionClass::WriteOutsideWorkspace {
                        path: root.to_owned(),
                    },
                    reason,
                    Some(base.clone()),
                )),
                _ => {
                    let item = params
                        .get("itemId")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown");
                    Some((
                        ActionClass::WriteOutsideWorkspace {
                            path: format!("unspecified files (change {item})"),
                        },
                        reason,
                        None,
                    ))
                }
            }
        }
        _ => None,
    }
}

/// Sign-in and billing assurance from `account/read` plus (optionally)
/// `account/rateLimits/read`. Uses only the account type, plan and credit
/// flags, never identifying details.
pub fn assurance(account: &Value, limits: Option<&Value>) -> Assurance {
    let acc = account.get("account").filter(|a| !a.is_null());
    let Some(acc) = acc else {
        return Assurance {
            auth: AuthMethod::NotSignedIn,
            billing: BillingAssurance::Unverified {
                reason: "Codex is not signed in".into(),
            },
            notes: vec!["run `codex login` and choose ChatGPT".into()],
        };
    };
    let kind = acc.get("type").and_then(Value::as_str).unwrap_or("unknown");
    match kind {
        "chatgpt" => {
            let plan = acc
                .get("planType")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let credits = limits
                .and_then(|l| l.pointer("/rateLimits/credits"))
                .filter(|c| !c.is_null());
            let overage = match credits {
                None => OverageRisk::Unknown {
                    reason: "Codex did not report the account's credit status".into(),
                },
                Some(c) => {
                    let has = c
                        .get("hasCredits")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let unlimited = c.get("unlimited").and_then(Value::as_bool).unwrap_or(false);
                    if has || unlimited {
                        OverageRisk::Possible {
                            reason: "this ChatGPT account has credits that Codex can use after the plan's limits".into(),
                        }
                    } else {
                        OverageRisk::NotDetected
                    }
                }
            };
            Assurance {
                auth: AuthMethod::Subscription { plan: plan.clone() },
                billing: BillingAssurance::SubscriptionVerified {
                    how: "Codex `account/read` reports a ChatGPT account".into(),
                    overage,
                },
                notes: vec![format!(
                    "ChatGPT plan: {}",
                    plan.unwrap_or_else(|| "unknown".into())
                )],
            }
        }
        "apiKey" => Assurance {
            auth: AuthMethod::ApiKey,
            billing: BillingAssurance::PaidUsage {
                reason: "Codex is signed in with an API key".into(),
            },
            notes: vec!["sign in with ChatGPT instead (`codex login`)".into()],
        },
        other => Assurance {
            auth: AuthMethod::CloudProvider {
                name: other.to_owned(),
            },
            billing: BillingAssurance::PaidUsage {
                reason: format!("Codex is signed in through `{other}`"),
            },
            notes: vec![],
        },
    }
}

#[cfg(test)]
mod tests {
    use continuum_core::operation::{FinishStatus, OperationEvent, OperationKind};

    #[test]
    fn sandbox_evidence_comes_from_what_codex_reports() {
        let started = serde_json::json!({
            "sandbox": { "type": "workspaceWrite", "writableRoots": ["/w"], "networkAccess": false }
        });
        let e = sandbox_evidence(&started).expect("evidence");
        assert_eq!(
            (e.policy.as_str(), e.network_access),
            ("workspaceWrite", Some(false))
        );
        assert_eq!(e.writable_roots, vec!["/w".to_owned()]);
        // Omitted network access defaults to off for these two policies
        // (per the schema); for an external sandbox it stays unknown.
        let ro = sandbox_evidence(&serde_json::json!({ "sandbox": { "type": "readOnly" } }))
            .expect("test value");
        assert_eq!(ro.network_access, Some(false));
        let ext = serde_json::json!({ "sandbox": { "type": "externalSandbox", "networkAccess": "enabled" } });
        assert_eq!(
            sandbox_evidence(&ext).expect("test value").network_access,
            None
        );
        assert!(sandbox_evidence(&serde_json::json!({})).is_none());
    }

    #[test]
    fn items_map_to_operations_with_their_outcome() {
        let item = serde_json::json!({
            "type": "commandExecution", "id": "call_1", "command": "/bin/zsh -lc 'git push'",
            "cwd": "/w", "status": "failed", "exitCode": 1,
            "commandActions": [{ "type": "unknown", "command": "git push" }]
        });
        let o = operation_for_item(&item, "thread", None).expect("operation");
        assert_eq!(
            (o.kind, o.item.as_deref(), o.session.as_deref()),
            (OperationKind::Command, Some("call_1"), Some("thread"))
        );
        assert_eq!(o.cwd.as_deref(), Some("/w"));
        assert!(o.sandbox.is_none());
        assert_eq!(
            finish_for_item(&item),
            Some(OperationEvent::Finished {
                status: FinishStatus::Failed,
                exit_code: Some(1)
            })
        );
        let running = serde_json::json!({ "type": "commandExecution", "id": "c", "command": "x", "status": "inProgress" });
        assert_eq!(
            finish_for_item(&running),
            None,
            "in progress leaves the outcome open"
        );
        let change = serde_json::json!({
            "type": "fileChange", "id": "p1", "status": "completed",
            "changes": [{ "path": "/w/a.txt", "kind": { "type": "add" }, "diff": "" }]
        });
        assert_eq!(
            operation_for_item(&change, "t", None)
                .expect("test value")
                .paths,
            vec!["/w/a.txt".to_owned()]
        );
        let tool = serde_json::json!({ "type": "mcpToolCall", "id": "m", "server": "db", "tool": "query", "status": "completed", "readOnlyHint": true });
        let t = operation_for_item(&tool, "t", None).expect("test value");
        assert_eq!(t.kind, OperationKind::ToolCall);
        assert!(!t.hints.is_empty());
        assert!(operation_for_item(
            &serde_json::json!({ "type": "agentMessage", "id": "x" }),
            "t",
            None
        )
        .is_none());
    }

    #[test]
    fn approval_requests_identify_the_operation_before_it_runs() {
        let params = serde_json::json!({ "threadId": "t", "turnId": "u", "itemId": "call_9", "command": "npm publish", "cwd": "/w" });
        let o = operation_for_approval("item/commandExecution/requestApproval", &params, None)
            .expect("op");
        assert_eq!(
            (o.session.as_deref(), o.item.as_deref(), o.subject.as_str()),
            (Some("t"), Some("call_9"), "npm publish")
        );
        let missing = serde_json::json!({ "threadId": "t", "itemId": "call_9" });
        assert!(
            operation_for_approval("item/commandExecution/requestApproval", &missing, None)
                .is_none()
        );
    }

    #[test]
    fn recognised_external_commands_are_flagged() {
        let item = serde_json::json!({ "type": "commandExecution", "id": "c", "command": "cargo publish", "status": "completed", "exitCode": 0 });
        assert!(matches!(
            events_for_item(&item).first(),
            Some(AgentEvent::CommandExecuted {
                external_side_effect: true,
                ..
            })
        ));
    }

    use super::*;
    use serde_json::json;

    #[test]
    fn reads_both_usage_windows() {
        let payload = json!({ "rateLimits": {
            "limitId": "codex",
            "primary": { "usedPercent": 7, "windowDurationMins": 300, "resetsAt": 1_796_804_950 },
            "secondary": { "usedPercent": 48, "windowDurationMins": 10080, "resetsAt": 1_796_905_028 }
        }});
        let r = readings(&payload, 1);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].window, "five_hour");
        assert_eq!(r[0].used_percent, Some(7.0));
        assert_eq!(r[0].resets_at, Some(1_796_804_950_000));
        assert_eq!(r[1].window, "weekly");
        assert!(r.iter().all(
            |x| x.provenance == Provenance::Confirmed && x.source == TelemetrySource::Provider
        ));
    }

    #[test]
    fn sparse_update_with_missing_window_is_skipped() {
        let payload = json!({ "rateLimits": { "primary": null, "secondary": { "usedPercent": 90, "windowDurationMins": 10080 } } });
        let r = readings(&payload, 1);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].window, "weekly");
    }

    #[test]
    fn detects_usage_limit_errors() {
        assert!(is_usage_limit(
            &json!({ "message": "x", "codexErrorInfo": "usageLimitExceeded" })
        ));
        assert!(is_usage_limit(
            &json!({ "message": "You've hit your usage limit." })
        ));
        assert!(!is_usage_limit(
            &json!({ "message": "boom", "codexErrorInfo": "serverOverloaded" })
        ));
    }

    #[test]
    fn maps_command_and_message_items() {
        let cmd = json!({ "type": "commandExecution", "command": "cargo test", "status": "completed", "exitCode": 0, "aggregatedOutput": "ok" });
        assert!(matches!(
            &events_for_item(&cmd)[0],
            AgentEvent::CommandExecuted { exit_code: 0, .. }
        ));
        let msg = json!({ "type": "agentMessage", "text": "Done." });
        assert_eq!(
            events_for_item(&msg),
            vec![AgentEvent::Message {
                text: "Done.".into()
            }]
        );
        assert!(events_for_item(&json!({ "type": "reasoning" })).is_empty());
    }

    #[test]
    fn assurance_from_account_and_credits() {
        let account = json!({ "account": { "type": "chatgpt", "planType": "plus", "email": "x" } });
        let none = json!({ "rateLimits": { "credits": { "hasCredits": false, "unlimited": false, "balance": "0" } } });
        let some = json!({ "rateLimits": { "credits": { "hasCredits": true, "unlimited": false, "balance": "5" } } });
        let a = assurance(&account, Some(&none));
        assert_eq!(
            a.auth,
            AuthMethod::Subscription {
                plan: Some("plus".into())
            }
        );
        assert!(matches!(
            a.billing,
            BillingAssurance::SubscriptionVerified {
                overage: OverageRisk::NotDetected,
                ..
            }
        ));
        assert!(matches!(
            assurance(&account, Some(&some)).billing,
            BillingAssurance::SubscriptionVerified {
                overage: OverageRisk::Possible { .. },
                ..
            }
        ));
        assert!(matches!(
            assurance(&account, None).billing,
            BillingAssurance::SubscriptionVerified {
                overage: OverageRisk::Unknown { .. },
                ..
            }
        ));
        assert!(matches!(
            assurance(&json!({ "account": { "type": "apiKey" } }), None).billing,
            BillingAssurance::PaidUsage { .. }
        ));
        assert_eq!(
            assurance(&json!({ "account": null }), None).auth,
            AuthMethod::NotSignedIn
        );
        // Nothing identifying (the email) is carried over.
        assert!(!format!("{a:?}").contains("email"));
    }

    fn base() -> ApprovalContext {
        ApprovalContext {
            provider: "codex".into(),
            working_directory: "/work/app".into(),
            sandbox: "workspace-write".into(),
            environment: "sha256:e".into(),
            policy: String::new(),
        }
    }

    #[test]
    fn maps_approval_requests_with_their_context() {
        let (action, _, context) = approval_action(
            "item/commandExecution/requestApproval",
            &json!({ "command": "npm install", "cwd": "/work/app/web", "reason": "needs network" }),
            &base(),
        )
        .expect("supported");
        assert_eq!(
            action,
            ActionClass::RunCommand {
                program: "npm install".into(),
                args: vec![]
            }
        );
        assert_eq!(context.expect("context").working_directory, "/work/app/web");
        assert!(approval_action("item/tool/requestUserInput", &json!({}), &base()).is_none());
    }

    #[test]
    fn unidentifiable_requests_are_refused_or_never_remembered() {
        // No command: refused outright (it would otherwise collapse many
        // different commands into one remembered approval).
        assert!(
            approval_action("item/commandExecution/requestApproval", &json!({}), &base()).is_none()
        );
        assert!(approval_action(
            "item/commandExecution/requestApproval",
            &json!({ "command": "  " }),
            &base()
        )
        .is_none());
        // No working directory / no grant root: answerable, never reusable.
        let (_, _, ctx) = approval_action(
            "item/commandExecution/requestApproval",
            &json!({ "command": "ls" }),
            &base(),
        )
        .expect("ok");
        assert!(ctx.is_none());
        let (action, _, ctx) = approval_action(
            "item/fileChange/requestApproval",
            &json!({ "itemId": "i1" }),
            &base(),
        )
        .expect("ok");
        assert!(ctx.is_none());
        assert!(
            matches!(action, ActionClass::WriteOutsideWorkspace { path } if path.contains("i1"))
        );
    }
}
