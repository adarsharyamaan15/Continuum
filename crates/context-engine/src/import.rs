//! Import of ChatGPT and Claude data exports, with bounded resource use.
//!
//! How users get the file:
//! - ChatGPT: Settings → Data controls → Export data. The email contains a
//!   `.zip` with `conversations.json`.
//! - Claude: Settings → Privacy → Export data. The download contains
//!   `conversations.json`.
//!
//! ## Safety design
//!
//! An export is untrusted input. Every resource is bounded by
//! [`ImportLimits`], and limits are enforced **while reading**, not only from
//! archive metadata, which an attacker controls:
//!
//! - **No extraction.** Nothing is written to disk and no temporary files are
//!   created. Exactly one archive entry (`conversations.json`) is located by
//!   name and decompressed as a stream. Every other entry is never read.
//! - **Unsafe entries are refused:** symlinks, directories, absolute paths or
//!   `..` components, and more than one candidate `conversations.json`.
//! - **Decompression is capped** by a counting reader that fails once
//!   `max_json_bytes` is exceeded, regardless of what the archive claims.
//! - **Streaming parse.** The top-level JSON array is read one conversation
//!   at a time, so peak memory is one conversation plus the bounded results,
//!   not the whole document.
//! - **Nesting** is bounded by `serde_json`'s parser recursion limit (128
//!   levels); deeper input is rejected as an error rather than a crash.
//! - **Counts and text** are capped: conversations, messages per conversation,
//!   ChatGPT tree nodes, and characters per message, transcript and title.
//!   Over-long text is truncated with a visible marker; too many items is an
//!   error.

use serde::de::{DeserializeSeed, SeqAccess, Visitor};
use serde::Serialize;
use serde_json::Value;
use std::fmt;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Component, Path};

/// Resource limits for one import. Defaults are sized for very large real
/// exports while still bounding memory and time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportLimits {
    /// Size of the file on disk (`.zip` or `.json`).
    pub max_input_bytes: u64,
    /// Entries in the archive's central directory.
    pub max_archive_entries: usize,
    /// Decompressed size of `conversations.json` (enforced while reading).
    pub max_json_bytes: u64,
    pub max_conversations: usize,
    pub max_messages_per_conversation: usize,
    /// Nodes in one ChatGPT conversation tree.
    pub max_tree_nodes: usize,
    /// Longer messages are truncated with a marker.
    pub max_message_chars: usize,
    /// Longer transcripts are truncated with a marker.
    pub max_transcript_chars: usize,
    pub max_title_chars: usize,
}

impl Default for ImportLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: 1024 * 1024 * 1024,
            max_archive_entries: 50_000,
            max_json_bytes: 512 * 1024 * 1024,
            max_conversations: 100_000,
            max_messages_per_conversation: 50_000,
            max_tree_nodes: 200_000,
            max_message_chars: 100_000,
            max_transcript_chars: 2_000_000,
            max_title_chars: 300,
        }
    }
}

/// `serde_json`'s built-in parser recursion limit, documented here because
/// it is part of the import's safety envelope.
pub const MAX_JSON_NESTING: usize = 128;

const TRUNCATED: &str = "\n[… truncated by Continuum's import limits …]";

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("could not read the file: {0}")]
    Io(#[from] std::io::Error),
    #[error("the zip file could not be opened: {0}")]
    Zip(String),
    #[error("the file is larger than the import limit ({limit_mb} MB)")]
    InputTooLarge { limit_mb: u64 },
    #[error(
        "the archive has more than {limit} entries, which is more than an export should contain"
    )]
    TooManyEntries { limit: usize },
    #[error("the archive contains an unsafe entry ({0}); it was not imported")]
    UnsafeEntry(String),
    #[error(
        "the archive contains more than one conversations.json; it is ambiguous which to import"
    )]
    AmbiguousConversations,
    #[error("no conversations.json found in the export")]
    MissingConversations,
    #[error(
        "conversations.json is larger than {limit_mb} MB once decompressed; the import was stopped"
    )]
    DecompressedTooLarge { limit_mb: u64 },
    #[error("the export has more than {limit} conversations")]
    TooManyConversations { limit: usize },
    #[error("a conversation has more than {limit} messages")]
    TooManyMessages { limit: usize },
    #[error("conversations.json is nested more than {MAX_JSON_NESTING} levels deep")]
    TooDeep,
    #[error("conversations.json is not valid JSON: {0}")]
    Json(String),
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
    /// Plain-text transcript for project memory, capped at `max_chars`.
    pub fn transcript_with_limit(&self, max_chars: usize) -> String {
        let assistant = self.source.label();
        let full = self
            .messages
            .iter()
            .map(|m| {
                let who = if m.role == "user" { "User" } else { assistant };
                format!("{who}: {}", m.text.trim())
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        truncate(&full, max_chars)
    }

    /// Transcript with the default transcript limit.
    pub fn transcript(&self) -> String {
        self.transcript_with_limit(ImportLimits::default().max_transcript_chars)
    }
}

fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars).collect();
    out.push_str(TRUNCATED);
    out
}

/// Fails reads once more than `limit` bytes have been produced.
struct CappedReader<R> {
    inner: R,
    remaining: u64,
    limit: u64,
    exceeded: bool,
}

impl<R: Read> Read for CappedReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.remaining == 0 {
            // Probe one byte: reaching the limit exactly is fine, going over is not.
            let mut probe = [0u8; 1];
            return match self.inner.read(&mut probe)? {
                0 => Ok(0),
                _ => {
                    self.exceeded = true;
                    Err(std::io::Error::other(format!(
                        "input exceeds {} bytes",
                        self.limit
                    )))
                }
            };
        }
        let max = buf
            .len()
            .min(usize::try_from(self.remaining).unwrap_or(usize::MAX));
        let n = self.inner.read(&mut buf[..max])?;
        self.remaining -= n as u64;
        Ok(n)
    }
}

/// Reads a `.zip` export or a bare `conversations.json` with default limits.
pub fn read_export(path: &Path) -> Result<Vec<ImportedConversation>, ImportError> {
    read_export_with_limits(path, &ImportLimits::default())
}

pub fn read_export_with_limits(
    path: &Path,
    limits: &ImportLimits,
) -> Result<Vec<ImportedConversation>, ImportError> {
    let meta = std::fs::metadata(path)?;
    if meta.len() > limits.max_input_bytes {
        return Err(ImportError::InputTooLarge {
            limit_mb: limits.max_input_bytes / (1024 * 1024),
        });
    }
    let mut file = File::open(path)?;
    let mut magic = [0u8; 2];
    let is_zip = file.read(&mut magic)? == 2 && &magic == b"PK";
    let file = File::open(path)?;
    if is_zip {
        read_zip(BufReader::new(file), limits)
    } else {
        parse_stream(BufReader::new(file), limits)
    }
}

fn read_zip(
    reader: BufReader<File>,
    limits: &ImportLimits,
) -> Result<Vec<ImportedConversation>, ImportError> {
    let mut archive = zip::ZipArchive::new(reader).map_err(|e| ImportError::Zip(e.to_string()))?;
    if archive.len() > limits.max_archive_entries {
        return Err(ImportError::TooManyEntries {
            limit: limits.max_archive_entries,
        });
    }
    // Locate the entry by name only (no decompression).
    let mut candidates = Vec::new();
    for index in 0..archive.len() {
        // Names that aren't valid text can't be `conversations.json`.
        let Some(Ok(name)) = archive.name_for_index(index) else {
            continue;
        };
        let name = name.into_owned();
        let file_name = name.rsplit('/').next().unwrap_or("");
        if file_name == "conversations.json" {
            candidates.push((index, name));
        }
    }
    let (index, name) = match candidates.len() {
        0 => return Err(ImportError::MissingConversations),
        1 => candidates.remove(0),
        _ => return Err(ImportError::AmbiguousConversations),
    };
    let entry = archive
        .by_index(index)
        .map_err(|e| ImportError::Zip(e.to_string()))?;
    if entry.is_dir() || entry.is_symlink() {
        return Err(ImportError::UnsafeEntry(format!(
            "`{name}` is not a regular file"
        )));
    }
    let safe_path = Path::new(&name)
        .components()
        .all(|c| matches!(c, Component::Normal(_)));
    if !safe_path || name.contains('\\') || name.starts_with('/') {
        return Err(ImportError::UnsafeEntry(format!(
            "`{name}` has an unsafe path"
        )));
    }
    // Metadata is attacker-controlled; this is only an early rejection.
    // The capped reader below is the real limit.
    if entry.size() > limits.max_json_bytes {
        return Err(ImportError::DecompressedTooLarge {
            limit_mb: limits.max_json_bytes / (1024 * 1024),
        });
    }
    parse_stream(entry, limits)
}

/// Streams a JSON array of conversations through `limits`.
fn parse_stream<R: Read>(
    reader: R,
    limits: &ImportLimits,
) -> Result<Vec<ImportedConversation>, ImportError> {
    let mut capped = CappedReader {
        inner: reader,
        remaining: limits.max_json_bytes,
        limit: limits.max_json_bytes,
        exceeded: false,
    };
    let result = {
        let mut de = serde_json::Deserializer::from_reader(&mut capped);
        let parsed = ConversationsSeed { limits }.deserialize(&mut de);
        parsed.and_then(|out| de.end().map(|()| out))
    };
    match result {
        Ok(Ok(conversations)) => Ok(conversations),
        Ok(Err(import_error)) => Err(import_error),
        Err(_) if capped.exceeded => Err(ImportError::DecompressedTooLarge {
            limit_mb: limits.max_json_bytes / (1024 * 1024),
        }),
        Err(e) if e.to_string().contains("recursion limit") => Err(ImportError::TooDeep),
        Err(e) => Err(ImportError::Json(e.to_string())),
    }
}

/// Parses an in-memory document with default limits (used by tests and
/// small inputs).
pub fn parse_conversations(json: &str) -> Result<Vec<ImportedConversation>, ImportError> {
    parse_stream(json.as_bytes(), &ImportLimits::default())
}

struct ConversationsSeed<'a> {
    limits: &'a ImportLimits,
}

/// Outer `Result` is a JSON error; inner is an import-policy error raised
/// mid-stream (kept separate so it survives serde's error type).
type SeqOutcome = Result<Vec<ImportedConversation>, ImportError>;

impl<'de> DeserializeSeed<'de> for ConversationsSeed<'_> {
    type Value = SeqOutcome;

    fn deserialize<D: serde::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_any(ConversationsVisitor {
            limits: self.limits,
        })
    }
}

struct ConversationsVisitor<'a> {
    limits: &'a ImportLimits,
}

impl<'de> Visitor<'de> for ConversationsVisitor<'_> {
    type Value = SeqOutcome;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON array of conversations")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut out = Vec::new();
        let mut format: Option<ExportSource> = None;
        let mut seen = 0usize;
        // One conversation in memory at a time.
        while let Some(value) = seq.next_element::<Value>()? {
            seen += 1;
            if seen > self.limits.max_conversations {
                return Ok(Err(ImportError::TooManyConversations {
                    limit: self.limits.max_conversations,
                }));
            }
            let source = match format {
                Some(s) => s,
                None => {
                    let detected = if value.get("mapping").is_some() {
                        ExportSource::Chatgpt
                    } else if value.get("chat_messages").is_some() {
                        ExportSource::Claude
                    } else {
                        return Ok(Err(ImportError::UnknownFormat));
                    };
                    format = Some(detected);
                    detected
                }
            };
            let parsed = match source {
                ExportSource::Chatgpt => parse_chatgpt(&value, self.limits),
                ExportSource::Claude => parse_claude(&value, self.limits),
            };
            match parsed {
                Ok(Some(c)) if !c.messages.is_empty() => out.push(c),
                Ok(_) => {}
                Err(e) => return Ok(Err(e)),
            }
        }
        Ok(Ok(out))
    }

    // Anything other than an array is not an export.
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        while map
            .next_entry::<serde::de::IgnoredAny, serde::de::IgnoredAny>()?
            .is_some()
        {}
        Ok(Err(ImportError::UnknownFormat))
    }
    fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Self::Value, E> {
        Ok(Err(ImportError::UnknownFormat))
    }
    fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
        Ok(Err(ImportError::UnknownFormat))
    }
    fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
        Ok(Err(ImportError::UnknownFormat))
    }
    fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
        Ok(Err(ImportError::UnknownFormat))
    }
    fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
        Ok(Err(ImportError::UnknownFormat))
    }
    fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
        Ok(Err(ImportError::UnknownFormat))
    }
}

fn title(raw: Option<&str>, limits: &ImportLimits) -> String {
    let t = raw
        .filter(|t| !t.trim().is_empty())
        .unwrap_or("Untitled chat");
    let short: String = t.chars().take(limits.max_title_chars).collect();
    if short.chars().count() < t.chars().count() {
        format!("{short}…")
    } else {
        short
    }
}

fn push_message(
    messages: &mut Vec<ImportedMessage>,
    role: &str,
    text: String,
    limits: &ImportLimits,
) -> Result<(), ImportError> {
    if messages.len() >= limits.max_messages_per_conversation {
        return Err(ImportError::TooManyMessages {
            limit: limits.max_messages_per_conversation,
        });
    }
    messages.push(ImportedMessage {
        role: role.to_owned(),
        text: truncate(&text, limits.max_message_chars),
    });
    Ok(())
}

fn parse_chatgpt(
    conv: &Value,
    limits: &ImportLimits,
) -> Result<Option<ImportedConversation>, ImportError> {
    let Some(mapping) = conv.get("mapping").and_then(Value::as_object) else {
        return Ok(None);
    };
    // Follow the active branch from `current_node` back to the root. The
    // walk is bounded, so a cycle in a malicious tree cannot loop forever.
    let mut chain = Vec::new();
    let mut node_id = conv.get("current_node").and_then(Value::as_str);
    while let Some(id) = node_id {
        if chain.len() >= limits.max_tree_nodes.min(mapping.len()) {
            break;
        }
        let Some(node) = mapping.get(id) else { break };
        chain.push(node);
        node_id = node.get("parent").and_then(Value::as_str);
    }
    chain.reverse();
    let mut messages = Vec::new();
    for node in chain {
        let Some(message) = node.get("message") else {
            continue;
        };
        let Some(role) = message.pointer("/author/role").and_then(Value::as_str) else {
            continue;
        };
        if role != "user" && role != "assistant" {
            continue;
        }
        let Some(parts) = message.pointer("/content/parts").and_then(Value::as_array) else {
            continue;
        };
        let text = parts
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("\n");
        if !text.trim().is_empty() {
            push_message(&mut messages, role, text, limits)?;
        }
    }
    Ok(Some(ImportedConversation {
        source: ExportSource::Chatgpt,
        id: conv
            .get("conversation_id")
            .or_else(|| conv.get("id"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .chars()
            .take(200)
            .collect(),
        title: title(conv.get("title").and_then(Value::as_str), limits),
        created: conv
            .get("create_time")
            .and_then(Value::as_f64)
            .filter(|s| s.is_finite() && *s >= 0.0 && *s < 32_503_680_000.0)
            .map(|s| date_from_unix(s as i64)),
        messages,
    }))
}

fn parse_claude(
    conv: &Value,
    limits: &ImportLimits,
) -> Result<Option<ImportedConversation>, ImportError> {
    let Some(raw) = conv.get("chat_messages").and_then(Value::as_array) else {
        return Ok(None);
    };
    let mut messages = Vec::new();
    for m in raw {
        let role = match m.get("sender").and_then(Value::as_str) {
            Some("human") => "user",
            Some("assistant") => "assistant",
            _ => continue,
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
            });
        if let Some(text) = text {
            push_message(&mut messages, role, text, limits)?;
        }
    }
    Ok(Some(ImportedConversation {
        source: ExportSource::Claude,
        id: conv
            .get("uuid")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .chars()
            .take(200)
            .collect(),
        title: title(conv.get("name").and_then(Value::as_str), limits),
        created: conv
            .get("created_at")
            .and_then(Value::as_str)
            .and_then(|s| s.get(..10))
            .map(str::to_owned),
        messages,
    }))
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

    #[test]
    fn capped_reader_stops_at_the_limit_not_at_metadata() {
        let data = [b'x'; 100];
        let mut exact = CappedReader {
            inner: &data[..],
            remaining: 100,
            limit: 100,
            exceeded: false,
        };
        let mut sink = Vec::new();
        assert!(
            exact.read_to_end(&mut sink).is_ok(),
            "reaching the limit exactly is allowed"
        );
        let mut over = CappedReader {
            inner: &data[..],
            remaining: 99,
            limit: 99,
            exceeded: false,
        };
        assert!(over.read_to_end(&mut Vec::new()).is_err());
        assert!(over.exceeded);
    }
}
