//! Import of ChatGPT and Claude data exports.
//!
//! How users get the file:
//! - ChatGPT: Settings → Data controls → Export data. The email contains a
//!   `.zip` with `conversations.json`.
//! - Claude: Settings → Privacy → Export data. The download contains
//!   `conversations.json`.
//!
//! Both formats are parsed defensively. Unknown fields are ignored, and
//! conversations without readable text are skipped.

use serde::Serialize;
use serde_json::Value;
use std::io::Read;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("could not read the file: {0}")]
    Io(#[from] std::io::Error),
    #[error("the zip file could not be opened: {0}")]
    Zip(String),
    #[error("no conversations.json found in the export")]
    MissingConversations,
    #[error("conversations.json is not valid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("this does not look like a ChatGPT or Claude export")]
    UnknownFormat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportSource {
    Chatgpt,
    Claude,
}

impl ExportSource {
    pub fn label(self) -> &'static str {
        match self {
            ExportSource::Chatgpt => "ChatGPT",
            ExportSource::Claude => "Claude",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImportedMessage {
    /// `user` or `assistant`.
    pub role: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImportedConversation {
    pub source: ExportSource,
    pub id: String,
    pub title: String,
    /// `YYYY-MM-DD`, when known.
    pub created: Option<String>,
    pub messages: Vec<ImportedMessage>,
}

impl ImportedConversation {
    /// Plain-text transcript for project memory.
    pub fn transcript(&self) -> String {
        let assistant = self.source.label();
        self.messages
            .iter()
            .map(|m| {
                let who = if m.role == "user" { "User" } else { assistant };
                format!("{who}: {}", m.text.trim())
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

/// Reads a `.zip` export or a bare `conversations.json`.
pub fn read_export(path: &Path) -> Result<Vec<ImportedConversation>, ImportError> {
    let bytes = std::fs::read(path)?;
    let json = if bytes.starts_with(b"PK") {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
            .map_err(|e| ImportError::Zip(e.to_string()))?;
        let mut found = None;
        for index in 0..archive.len() {
            let mut file = archive
                .by_index(index)
                .map_err(|e| ImportError::Zip(e.to_string()))?;
            let name = file.name().map(|n| n.into_owned()).unwrap_or_default();
            if name == "conversations.json" || name.ends_with("/conversations.json") {
                let mut text = String::new();
                file.read_to_string(&mut text)?;
                found = Some(text);
                break;
            }
        }
        found.ok_or(ImportError::MissingConversations)?
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    };
    parse_conversations(&json)
}

pub fn parse_conversations(json: &str) -> Result<Vec<ImportedConversation>, ImportError> {
    let value: Value = serde_json::from_str(json)?;
    let Some(items) = value.as_array() else {
        return Err(ImportError::UnknownFormat);
    };
    let Some(first) = items.first() else {
        return Ok(Vec::new());
    };
    let parsed: Vec<ImportedConversation> = if first.get("mapping").is_some() {
        items.iter().filter_map(parse_chatgpt).collect()
    } else if first.get("chat_messages").is_some() {
        items.iter().filter_map(parse_claude).collect()
    } else {
        return Err(ImportError::UnknownFormat);
    };
    Ok(parsed
        .into_iter()
        .filter(|c| !c.messages.is_empty())
        .collect())
}

fn parse_chatgpt(conv: &Value) -> Option<ImportedConversation> {
    let mapping = conv.get("mapping")?.as_object()?;
    // Follow the active branch from `current_node` back to the root.
    let mut chain = Vec::new();
    let mut node_id = conv
        .get("current_node")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let mut guard = 0;
    while let Some(id) = node_id {
        guard += 1;
        if guard > 100_000 {
            break;
        }
        let Some(node) = mapping.get(&id) else { break };
        chain.push(node.clone());
        node_id = node
            .get("parent")
            .and_then(Value::as_str)
            .map(str::to_owned);
    }
    chain.reverse();
    let messages = chain
        .iter()
        .filter_map(|node| {
            let message = node.get("message")?;
            let role = message.pointer("/author/role").and_then(Value::as_str)?;
            if role != "user" && role != "assistant" {
                return None;
            }
            let parts = message
                .pointer("/content/parts")
                .and_then(Value::as_array)?;
            let text = parts
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("\n");
            (!text.trim().is_empty()).then(|| ImportedMessage {
                role: role.to_owned(),
                text,
            })
        })
        .collect();
    Some(ImportedConversation {
        source: ExportSource::Chatgpt,
        id: conv
            .get("conversation_id")
            .or_else(|| conv.get("id"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        title: conv
            .get("title")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .unwrap_or("Untitled chat")
            .to_owned(),
        created: conv
            .get("create_time")
            .and_then(Value::as_f64)
            .map(|s| date_from_unix(s as i64)),
        messages,
    })
}

fn parse_claude(conv: &Value) -> Option<ImportedConversation> {
    let raw = conv.get("chat_messages")?.as_array()?;
    let messages = raw
        .iter()
        .filter_map(|m| {
            let sender = m.get("sender").and_then(Value::as_str)?;
            let role = match sender {
                "human" => "user",
                "assistant" => "assistant",
                _ => return None,
            };
            let text = m
                .get("text")
                .and_then(Value::as_str)
                .filter(|t| !t.trim().is_empty())
                .map(str::to_owned)
                .or_else(|| {
                    let blocks = m.get("content")?.as_array()?;
                    let joined = blocks
                        .iter()
                        .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                        .filter_map(|b| b.get("text").and_then(Value::as_str))
                        .collect::<Vec<_>>()
                        .join("\n");
                    (!joined.trim().is_empty()).then_some(joined)
                })?;
            Some(ImportedMessage {
                role: role.to_owned(),
                text,
            })
        })
        .collect();
    Some(ImportedConversation {
        source: ExportSource::Claude,
        id: conv
            .get("uuid")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        title: conv
            .get("name")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .unwrap_or("Untitled chat")
            .to_owned(),
        created: conv
            .get("created_at")
            .and_then(Value::as_str)
            .and_then(|s| s.get(..10))
            .map(str::to_owned),
        messages,
    })
}

/// `YYYY-MM-DD` for a Unix timestamp (UTC), without a date library.
fn date_from_unix(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    // Howard Hinnant's civil-from-days algorithm.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_dates() {
        assert_eq!(date_from_unix(0), "1970-01-01");
        assert_eq!(date_from_unix(1_700_000_000), "2023-11-14");
    }
}
