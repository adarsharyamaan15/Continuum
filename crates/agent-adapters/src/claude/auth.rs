//! Sign-in and billing assurance for Claude Code, from the documented
//! `claude auth status` command (JSON output). It reports how Claude Code is
//! signed in without exposing credentials. Only `loggedIn`, `authMethod`,
//! `apiProvider` and `subscriptionType` are read. Identifying fields (email,
//! organisation) are ignored.
//!
//! Field shape verified on Claude Code 2.1.337 (2026-12-09). Documented
//! `authMethod` values: `none`, `claude.ai`, `oauth_token`, `api_key`,
//! `api_key_helper`, `third_party`. The command is run with the same
//! environment and working directory as real executions, so project-level
//! settings (e.g. an `apiKeyHelper`) are taken into account.

use continuum_core::capability::{Assurance, AuthMethod, BillingAssurance, OverageRisk};
use serde_json::Value;

pub fn assurance_from_auth_status(json: &Value, exit_ok: bool) -> Assurance {
    let logged_in = json
        .get("loggedIn")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let method = json
        .get("authMethod")
        .and_then(Value::as_str)
        .unwrap_or("none");
    let provider = json
        .get("apiProvider")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let plan = json
        .get("subscriptionType")
        .and_then(Value::as_str)
        .map(str::to_owned);

    if !exit_ok || !logged_in || method == "none" {
        return Assurance {
            auth: AuthMethod::NotSignedIn,
            billing: BillingAssurance::Unverified {
                reason: "Claude Code is not signed in".into(),
            },
            notes: vec![
                "run `claude` once in Terminal and sign in with your Claude subscription".into(),
            ],
        };
    }
    if provider != "firstParty" {
        return Assurance {
            auth: AuthMethod::CloudProvider {
                name: provider.to_owned(),
            },
            billing: BillingAssurance::PaidUsage {
                reason: format!("Claude Code is configured for the `{provider}` provider"),
            },
            notes: vec![],
        };
    }
    match method {
        "claude.ai" => Assurance {
            auth: AuthMethod::Subscription { plan: plan.clone() },
            billing: BillingAssurance::SubscriptionVerified {
                how: "`claude auth status` reports authMethod=claude.ai".into(),
                overage: OverageRisk::Unknown {
                    reason: "Continuum can't see whether extra usage is on for your plan, and an \
                             ANTHROPIC_API_KEY, if set, is billed instead of your subscription"
                        .into(),
                },
            },
            notes: vec![format!(
                "Claude plan: {}",
                plan.unwrap_or_else(|| "unknown".into())
            )],
        },
        "api_key" | "api_key_helper" => Assurance {
            auth: AuthMethod::ApiKey,
            billing: BillingAssurance::PaidUsage {
                reason: format!("Claude Code would use an API key (authMethod={method})"),
            },
            notes: vec![
                "remove the API key / apiKeyHelper setting to use your subscription".into(),
            ],
        },
        "third_party" => Assurance {
            auth: AuthMethod::CloudProvider {
                name: "third_party".into(),
            },
            billing: BillingAssurance::PaidUsage {
                reason: "Claude Code is set up for a cloud provider".into(),
            },
            notes: vec![],
        },
        other => Assurance {
            auth: AuthMethod::Other {
                name: other.to_owned(),
            },
            billing: BillingAssurance::Unverified {
                reason: format!("sign-in method `{other}` doesn't confirm a subscription plan"),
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
    fn subscription_sign_in_is_verified_but_overage_unknown() {
        let status = json!({
            "loggedIn": true, "authMethod": "claude.ai", "apiProvider": "firstParty",
            "subscriptionType": "pro", "email": "someone@example.com", "orgName": "x"
        });
        let a = assurance_from_auth_status(&status, true);
        assert_eq!(
            a.auth,
            AuthMethod::Subscription {
                plan: Some("pro".into())
            }
        );
        assert!(matches!(
            a.billing,
            BillingAssurance::SubscriptionVerified {
                overage: OverageRisk::Unknown { .. },
                ..
            }
        ));
        assert!(!format!("{a:?}").contains("someone@example.com"));
    }

    #[test]
    fn api_key_helper_and_providers_are_paid() {
        for (method, provider) in [
            ("api_key", "firstParty"),
            ("api_key_helper", "firstParty"),
            ("claude.ai", "bedrock"),
        ] {
            let status = json!({ "loggedIn": true, "authMethod": method, "apiProvider": provider });
            assert!(
                matches!(
                    assurance_from_auth_status(&status, true).billing,
                    BillingAssurance::PaidUsage { .. }
                ),
                "{method}/{provider}"
            );
        }
    }

    #[test]
    fn signed_out_or_odd_methods_are_not_verified() {
        assert_eq!(
            assurance_from_auth_status(&json!({ "loggedIn": false, "authMethod": "none" }), false)
                .auth,
            AuthMethod::NotSignedIn
        );
        let token =
            json!({ "loggedIn": true, "authMethod": "oauth_token", "apiProvider": "firstParty" });
        assert!(matches!(
            assurance_from_auth_status(&token, true).billing,
            BillingAssurance::Unverified { .. }
        ));
    }
}
