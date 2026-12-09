//! Pure translation from Codex app-server messages to Continuum's normalized
//! types. Kept free of I/O so it can be unit-tested against recorded shapes.

use crate::process::excerpt;
use continuum_core::capability::{Assurance, AuthMethod, BillingAssurance, OverageRisk};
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
                external_side_effect: false,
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

/// How a server→client approval request maps onto Continuum's permission
/// model. `None` means we do not support the request and will refuse it.
pub fn approval_action(method: &str, params: &Value) -> Option<(ActionClass, String)> {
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
                .unwrap_or("(unknown command)")
                .to_owned();
            Some((
                ActionClass::RunCommand {
                    program: command,
                    args: Vec::new(),
                },
                reason,
            ))
        }
        "item/fileChange/requestApproval" => {
            let path = params
                .get("grantRoot")
                .and_then(Value::as_str)
                .unwrap_or("files outside the sandbox")
                .to_owned();
            Some((ActionClass::WriteOutsideWorkspace { path }, reason))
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

    #[test]
    fn maps_approval_requests() {
        let (action, _) = approval_action(
            "item/commandExecution/requestApproval",
            &json!({ "command": "npm install", "reason": "needs network" }),
        )
        .expect("supported");
        assert_eq!(
            action,
            ActionClass::RunCommand {
                program: "npm install".into(),
                args: vec![]
            }
        );
        assert!(approval_action("item/tool/requestUserInput", &json!({})).is_none());
    }
}
