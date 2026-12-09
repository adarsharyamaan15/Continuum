//! Parser for Claude Code's `--output-format stream-json` lines.
//!
//! Shapes follow Anthropic's headless documentation. The `rate_limit_event`
//! handling is based on community reports (not official docs) and is
//! UNVERIFIED until checked against an installed Claude Code.

use continuum_core::AgentEvent;
use serde_json::Value;

#[derive(Debug, PartialEq)]
pub enum StreamItem {
    /// Session id, used to `--resume` for the next subtask.
    Session(String),
    Event(AgentEvent),
    LimitWarning {
        window: Option<String>,
    },
    LimitReached {
        resets_at: Option<i64>,
    },
    Result {
        ok: bool,
        text: Option<String>,
        limit: bool,
    },
}

fn looks_like_limit(text: &str) -> bool {
    let t = text.to_lowercase();
    t.contains("usage limit") || t.contains("limit reached") || t.contains("rate limit")
}

pub fn parse_line(line: &str) -> Vec<StreamItem> {
    let Ok(v) = serde_json::from_str::<Value>(line) else {
        return Vec::new();
    };
    let kind = v.get("type").and_then(Value::as_str).unwrap_or_default();
    let subtype = v.get("subtype").and_then(Value::as_str).unwrap_or_default();
    let mut out = Vec::new();
    match (kind, subtype) {
        ("system", "init") => {
            if let Some(id) = v.get("session_id").and_then(Value::as_str) {
                out.push(StreamItem::Session(id.to_owned()));
            }
        }
        ("system", "api_retry") => {
            if v.get("error").and_then(Value::as_str) == Some("rate_limit") {
                out.push(StreamItem::LimitWarning { window: None });
            }
        }
        ("assistant", _) => {
            let content = v
                .pointer("/message/content")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for block in content {
                match block.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        if let Some(text) = block.get("text").and_then(Value::as_str) {
                            if !text.trim().is_empty() {
                                out.push(StreamItem::Event(AgentEvent::Message {
                                    text: text.to_owned(),
                                }));
                            }
                        }
                    }
                    Some("tool_use") => {
                        let name = block.get("name").and_then(Value::as_str).unwrap_or("tool");
                        if name == "Bash" {
                            let command = block
                                .pointer("/input/command")
                                .and_then(Value::as_str)
                                .unwrap_or_default();
                            out.push(StreamItem::Event(AgentEvent::Message {
                                text: format!("$ {command}"),
                            }));
                        }
                    }
                    _ => {}
                }
            }
        }
        ("rate_limit_event", _) => {
            let info = v.get("rate_limit_info").cloned().unwrap_or(Value::Null);
            let status = info
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let window = info
                .get("rateLimitType")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let resets_at = info
                .get("resetsAt")
                .and_then(Value::as_i64)
                .map(|s| s * 1000);
            match status {
                "allowed_warning" => out.push(StreamItem::LimitWarning { window }),
                "rejected" => out.push(StreamItem::LimitReached { resets_at }),
                _ => {}
            }
        }
        ("result", _) => {
            let is_error = v
                .get("is_error")
                .and_then(Value::as_bool)
                .unwrap_or(subtype != "success");
            let text = v.get("result").and_then(Value::as_str).map(str::to_owned);
            let limit = is_error && text.as_deref().is_some_and(looks_like_limit);
            out.push(StreamItem::Result {
                ok: !is_error,
                text,
                limit,
            });
        }
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captures_session_id() {
        let items =
            parse_line(r#"{"type":"system","subtype":"init","session_id":"abc","tools":[]}"#);
        assert_eq!(items, vec![StreamItem::Session("abc".into())]);
    }

    #[test]
    fn maps_assistant_text_and_bash() {
        let items = parse_line(
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Fixing it."},{"type":"tool_use","name":"Bash","input":{"command":"cargo test"}},{"type":"tool_use","name":"Edit","input":{"file_path":"a.rs"}}]}}"#,
        );
        assert_eq!(items.len(), 2);
        assert_eq!(
            items[1],
            StreamItem::Event(AgentEvent::Message {
                text: "$ cargo test".into()
            })
        );
    }

    #[test]
    fn success_and_error_results() {
        assert_eq!(
            parse_line(
                r#"{"type":"result","subtype":"success","is_error":false,"result":"Done","session_id":"abc"}"#
            ),
            vec![StreamItem::Result {
                ok: true,
                text: Some("Done".into()),
                limit: false
            }]
        );
        assert_eq!(
            parse_line(
                r#"{"type":"result","subtype":"success","is_error":true,"result":"Claude AI usage limit reached|1796900000"}"#
            ),
            vec![StreamItem::Result {
                ok: false,
                text: Some("Claude AI usage limit reached|1796900000".into()),
                limit: true
            }]
        );
        assert!(matches!(
            parse_line(
                r#"{"type":"result","subtype":"error_max_turns","is_error":true,"result":"too many turns"}"#
            )[0],
            StreamItem::Result {
                ok: false,
                limit: false,
                ..
            }
        ));
    }

    #[test]
    fn rate_limit_signals() {
        assert_eq!(
            parse_line(
                r#"{"type":"system","subtype":"api_retry","error":"rate_limit","attempt":1}"#
            ),
            vec![StreamItem::LimitWarning { window: None }]
        );
        assert_eq!(
            parse_line(
                r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":1796900000,"rateLimitType":"five_hour"}}"#
            ),
            vec![StreamItem::LimitReached {
                resets_at: Some(1_796_900_000_000)
            }]
        );
        assert!(parse_line(
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed"}}"#
        )
        .is_empty());
        assert!(parse_line("not json").is_empty());
    }
}
