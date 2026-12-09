//! Secret redaction.
//!
//! Applied **before** anything is persisted (events, memory, checkpoints) and
//! before live events reach the window, because the event log is append-only
//! and cannot be cleaned afterwards. Agents regularly print command output,
//! and command output regularly contains tokens.
//!
//! This is pattern-based and therefore best-effort: it catches well-known
//! credential formats and `key = value` style assignments, not every secret.

use regex::Regex;
use serde_json::Value;
use std::borrow::Cow;
use std::sync::OnceLock;

struct Rule {
    name: &'static str,
    regex: Regex,
    /// Capture group to keep in front of the redaction marker (e.g. the
    /// `password=` part of an assignment). 0 means none.
    keep_prefix_group: usize,
}

fn rules() -> &'static [Rule] {
    static RULES: OnceLock<Vec<Rule>> = OnceLock::new();
    RULES.get_or_init(|| {
        let rule = |name, pattern: &str, keep_prefix_group| Rule {
            name,
            regex: Regex::new(pattern).unwrap_or_else(|e| panic!("invalid redaction pattern {name}: {e}")),
            keep_prefix_group,
        };
        vec![
            rule(
                "private_key",
                r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z0-9 ]*PRIVATE KEY-----",
                0,
            ),
            rule("anthropic_key", r"sk-ant-[A-Za-z0-9_\-]{20,}", 0),
            rule("openai_key", r"sk-(?:proj-|svcacct-|admin-)?[A-Za-z0-9_\-]{20,}", 0),
            rule("stripe_key", r"(?:sk|rk)_(?:live|test)_[A-Za-z0-9]{16,}", 0),
            rule("github_token", r"(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{30,})", 0),
            rule("aws_access_key", r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b", 0),
            rule("slack_token", r"xox[abposr]-[A-Za-z0-9\-]{10,}", 0),
            rule("google_api_key", r"AIza[0-9A-Za-z_\-]{35}", 0),
            rule("jwt", r"eyJ[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}", 0),
            rule("bearer_token", r"(?i)(bearer\s+)[A-Za-z0-9._~+/\-]{20,}=*", 1),
            rule(
                "assignment",
                r#"(?i)((?:api[_-]?key|secret|token|passw(?:or)?d|pwd|client[_-]?secret|access[_-]?key)["']?\s*[:=]\s*["']?)[^\s"',;]{8,}"#,
                1,
            ),
            rule("url_credentials", r"([a-z][a-z0-9+.\-]*://[^/\s:@]+:)[^/\s@]{3,}(@)", 1),
        ]
    })
}

/// Redacts secrets in a string. Returns the input unchanged (borrowed) when
/// nothing matched.
pub fn redact_text(text: &str) -> Cow<'_, str> {
    let mut current: Cow<'_, str> = Cow::Borrowed(text);
    for rule in rules() {
        if !rule.regex.is_match(&current) {
            continue;
        }
        let replaced = rule
            .regex
            .replace_all(&current, |caps: &regex::Captures<'_>| {
                let prefix = if rule.keep_prefix_group > 0 {
                    caps.get(rule.keep_prefix_group).map_or("", |m| m.as_str())
                } else {
                    ""
                };
                // URL credentials keep the trailing "@".
                let suffix = if rule.name == "url_credentials" {
                    caps.get(2).map_or("", |m| m.as_str())
                } else {
                    ""
                };
                format!("{prefix}[REDACTED:{}]{suffix}", rule.name)
            })
            .into_owned();
        current = Cow::Owned(replaced);
    }
    current
}

/// Redacts every string inside a JSON value, in place.
pub fn redact_json(value: &mut Value) {
    match value {
        Value::String(s) => {
            if let Cow::Owned(clean) = redact_text(s) {
                *s = clean;
            }
        }
        Value::Array(items) => items.iter_mut().for_each(redact_json),
        Value::Object(map) => map.values_mut().for_each(redact_json),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_common_credentials() {
        let cases = [
            ("key sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123", "anthropic_key"),
            ("OPENAI=sk-proj-abcdefghijklmnopqrstuvwx123456", "openai_key"),
            ("ghp_abcdefghijklmnopqrstuvwxyz0123456789", "github_token"),
            ("AKIAABCDEFGHIJKLMNOP is the key", "aws_access_key"),
            ("Authorization: Bearer abcdefghijklmnopqrstuvwxyz.12345", "bearer_token"),
            ("password = hunter2hunter2", "assignment"),
            ("postgres://admin:s3cretpw@db.local/app", "url_credentials"),
            (
                "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U",
                "jwt",
            ),
        ];
        for (input, rule) in cases {
            let out = redact_text(input);
            assert!(
                out.contains(&format!("[REDACTED:{rule}]")),
                "{input} -> {out}"
            );
        }
    }

    #[test]
    fn keeps_context_around_redactions() {
        assert_eq!(
            redact_text("password=hunter2hunter2 ok"),
            "password=[REDACTED:assignment] ok"
        );
        assert_eq!(
            redact_text("postgres://admin:s3cretpw@db.local/app"),
            "postgres://admin:[REDACTED:url_credentials]@db.local/app"
        );
        let key = "-----BEGIN RSA PRIVATE KEY-----\nMIIabc\n-----END RSA PRIVATE KEY-----";
        assert_eq!(redact_text(key), "[REDACTED:private_key]");
    }

    #[test]
    fn leaves_ordinary_text_and_hashes_alone() {
        let ordinary = [
            "Ran cargo test: 12 passed",
            "352eea815e9c41f0caed2b53f0a34d052d3131bb5b130f4ed5fda149f7d11772",
            "the token budget is small",
            "sk-short",
            "src/password_reset.rs",
        ];
        for text in ordinary {
            assert!(
                matches!(redact_text(text), Cow::Borrowed(_)),
                "over-redacted: {text}"
            );
        }
    }

    #[test]
    fn redacts_nested_json() {
        let mut v =
            serde_json::json!({ "output": ["export TOKEN=abcdefgh12345678"], "sha256": "abc" });
        redact_json(&mut v);
        assert_eq!(v["output"][0], "export TOKEN=[REDACTED:assignment]");
        assert_eq!(v["sha256"], "abc");
    }
}
