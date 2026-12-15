//! Codex for general desktop work (ADR 0008).
//!
//! Runs `codex exec` with the configuration verified on 2026-12-11 against
//! codex-cli 0.175.0: the user's `config.toml` is not loaded (so no MCP
//! servers, plugins or connectors), a permissions profile gives read access
//! only to the files and folders the user allowed to be sent, write access
//! only to a private staging folder, and denies `/tmp`, `$TMPDIR` and
//! hard-linked files individually. Approvals are `never`: Codex can't ask to
//! go beyond the profile. It never writes to the user's files; Continuum
//! applies results itself.

use crate::process::prepare_agent_command;
use continuum_supervisor::{SupervisedProcess, TerminationPolicy};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::{mpsc, watch};

/// The only Codex versions this configuration was verified against.
pub const VERIFIED_VERSION_PREFIX: &str = "codex-cli 0.175.";

/// Codex features that open routes the permissions profile doesn't govern
/// (plugins, connected apps, browser and computer use, hooks) or that aren't
/// needed. `code_mode_host` must stay on: shell commands run through it.
pub const DISABLED_FEATURES: &[&str] = &[
    "plugins",
    "apps",
    "browser_use",
    "computer_use",
    "image_generation",
    "goals",
    "hooks",
    "shell_snapshot",
];

/// Whether `codex --version` output names a verified version.
pub fn version_supported(version_output: &str) -> bool {
    version_output.trim().starts_with(VERIFIED_VERSION_PREFIX)
}

/// What a desk run may touch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeskProfile {
    /// Canonical files and folders Codex may read.
    pub readable: Vec<PathBuf>,
    /// Canonical paths inside `readable` that must stay unreadable
    /// (hard-linked files).
    pub denied: Vec<PathBuf>,
    /// The staging folder Codex may write to (its working directory).
    pub writable: PathBuf,
    /// The screen's model and reasoning effort.
    pub model: continuum_core::models::ModelPick,
}

/// A TOML basic string.
fn toml_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The inline TOML table for `permissions.continuum.filesystem`.
pub fn filesystem_table(profile: &DeskProfile) -> String {
    let mut entries = vec![
        format!("{}={}", toml_string(":minimal"), toml_string("read")),
        format!("{}={}", toml_string(":slash_tmp"), toml_string("deny")),
        format!("{}={}", toml_string(":tmpdir"), toml_string("deny")),
    ];
    for path in &profile.readable {
        entries.push(format!(
            "{}={}",
            toml_string(&path.to_string_lossy()),
            toml_string("read")
        ));
    }
    for path in &profile.denied {
        entries.push(format!(
            "{}={}",
            toml_string(&path.to_string_lossy()),
            toml_string("deny")
        ));
    }
    entries.push(format!(
        "{}={}",
        toml_string(&profile.writable.to_string_lossy()),
        toml_string("write")
    ));
    format!("{{{}}}", entries.join(","))
}

/// Arguments for `codex` (after the executable). The prompt is passed as one
/// argument; nothing goes through a shell.
pub fn exec_args(profile: &DeskProfile, prompt: &str) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "exec".into(),
        "--ignore-user-config".into(),
        "--ephemeral".into(),
        "--skip-git-repo-check".into(),
        "--json".into(),
        "-C".into(),
        profile.writable.to_string_lossy().into_owned(),
        "-c".into(),
        "default_permissions=\"continuum\"".into(),
        "-c".into(),
        format!(
            "permissions.continuum.filesystem={}",
            filesystem_table(profile)
        ),
        "-c".into(),
        "approval_policy=\"never\"".into(),
        "-c".into(),
        "web_search=\"disabled\"".into(),
    ];
    for feature in DISABLED_FEATURES {
        args.push("--disable".into());
        args.push((*feature).into());
    }
    let safe = |v: &Option<String>| v.clone().filter(|v| continuum_core::models::safe_token(v));
    if let Some(model) = safe(&profile.model.model) {
        args.push("-m".into());
        args.push(model);
    }
    if let Some(effort) = safe(&profile.model.effort) {
        args.push("-c".into());
        args.push(format!("model_reasoning_effort={}", toml_string(&effort)));
    }
    args.push("--".into());
    args.push(prompt.into());
    args
}

/// Progress from Codex's JSON event stream.
#[derive(Clone, Debug, PartialEq)]
pub enum DeskProgress {
    Started {
        thread: String,
    },
    Message(String),
    Command {
        command: String,
        exit_code: Option<i64>,
    },
    FileChange(Vec<String>),
    /// Something Continuum doesn't expect in this mode (for example a
    /// sub-agent or MCP call). Recorded and shown, never trusted.
    Unexpected(String),
    /// A file access Continuum refused on the agent's behalf.
    Refused {
        tool: String,
        target: String,
        reason: String,
    },
    Error(String),
    Finished {
        usage: Value,
    },
}

/// Parses one line of `codex exec --json` output.
pub fn parse_line(line: &str) -> Option<DeskProgress> {
    let event: Value = serde_json::from_str(line).ok()?;
    let kind = event.get("type")?.as_str()?;
    match kind {
        "thread.started" => Some(DeskProgress::Started {
            thread: event.get("thread_id")?.as_str()?.to_owned(),
        }),
        "turn.completed" => Some(DeskProgress::Finished {
            usage: event.get("usage").cloned().unwrap_or(Value::Null),
        }),
        "turn.failed" | "error" => Some(DeskProgress::Error(
            event
                .pointer("/error/message")
                .or_else(|| event.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("Codex reported an error")
                .to_owned(),
        )),
        "item.completed" => {
            let item = event.get("item")?;
            match item.get("type")?.as_str()? {
                "agent_message" => Some(DeskProgress::Message(
                    item.get("text")?.as_str()?.to_owned(),
                )),
                "command_execution" => Some(DeskProgress::Command {
                    command: item
                        .get("command")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    exit_code: item.get("exit_code").and_then(Value::as_i64),
                }),
                "file_change" => Some(DeskProgress::FileChange(
                    item.get("changes")
                        .and_then(Value::as_array)
                        .map(|changes| {
                            changes
                                .iter()
                                .filter_map(|c| c.get("path").and_then(Value::as_str))
                                .map(str::to_owned)
                                .collect()
                        })
                        .unwrap_or_default(),
                )),
                "error" => Some(DeskProgress::Error(
                    item.get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("error")
                        .to_owned(),
                )),
                "reasoning" | "todo_list" => None,
                other => Some(DeskProgress::Unexpected(other.to_owned())),
            }
        }
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum DeskOutcome {
    /// The agent finished; its last message, if any.
    Completed {
        last_message: Option<String>,
    },
    Failed(String),
    /// Stopped on request; whether every process was verified gone.
    Cancelled {
        verified: bool,
    },
}

/// Runs one desk task to completion or cancellation. `cancel` flips to
/// true to stop it; the whole process group is then terminated and
/// verified.
pub async fn run(
    executable: &Path,
    profile: &DeskProfile,
    prompt: &str,
    progress: mpsc::Sender<DeskProgress>,
    mut cancel: watch::Receiver<bool>,
) -> DeskOutcome {
    let mut command = Command::new(executable);
    command
        .args(exec_args(profile, prompt))
        .current_dir(&profile.writable)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    prepare_agent_command(&mut command, executable);
    let mut process = match SupervisedProcess::spawn(&mut command) {
        Ok(p) => p,
        Err(e) => return DeskOutcome::Failed(format!("couldn't start Codex: {e}")),
    };
    let Some(stdout) = process.child_mut().stdout.take() else {
        return DeskOutcome::Failed("Codex has no output stream".into());
    };
    let stderr = process.child_mut().stderr.take();
    let stderr_task = tokio::spawn(async move {
        let mut text = String::new();
        if let Some(mut err) = stderr {
            let _ = err.read_to_string(&mut text).await;
        }
        text
    });
    let mut lines = BufReader::new(stdout).lines();
    let mut last_message = None;
    let mut error = None;
    let mut finished = false;
    loop {
        tokio::select! {
            changed = cancel.changed() => {
                if changed.is_err() || *cancel.borrow() {
                    let safety = process.terminate(TerminationPolicy::default()).await;
                    return DeskOutcome::Cancelled { verified: safety.is_safe() };
                }
            }
            line = lines.next_line() => {
                match line {
                    Ok(Some(line)) => {
                        let Some(event) = parse_line(&line) else { continue };
                        match &event {
                            DeskProgress::Message(text) => last_message = Some(text.clone()),
                            DeskProgress::Error(text) => error = Some(text.clone()),
                            DeskProgress::Finished { .. } => finished = true,
                            _ => {}
                        }
                        let _ = progress.send(event).await;
                    }
                    Ok(None) | Err(_) => break,
                }
            }
        }
    }
    let status = process.child_mut().wait().await;
    let _ = process.terminate(TerminationPolicy::quick()).await;
    let stderr_text = stderr_task.await.unwrap_or_default();
    match status {
        Ok(s) if s.success() && finished => DeskOutcome::Completed { last_message },
        Ok(s) => DeskOutcome::Failed(error.unwrap_or_else(|| {
            let tail: String = stderr_text
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("")
                .chars()
                .take(300)
                .collect();
            format!("Codex stopped ({s}). {tail}")
        })),
        Err(e) => DeskOutcome::Failed(format!("lost track of Codex: {e}")),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {

    #[test]
    fn exec_args_carry_the_screens_model() {
        use continuum_core::models::ModelPick;
        let mut p = profile();
        p.model = ModelPick {
            model: Some("gpt-x-codex-mini".into()),
            effort: Some("low".into()),
        };
        let args = exec_args(&p, "hi");
        let at = args.iter().position(|a| a == "-m").unwrap();
        assert_eq!(args[at + 1], "gpt-x-codex-mini");
        assert!(args.contains(&"model_reasoning_effort=\"low\"".to_owned()));
        assert!(
            at < args.iter().position(|a| a == "--").unwrap(),
            "before the prompt"
        );
        p.model = ModelPick {
            model: Some("-x".into()),
            effort: None,
        };
        assert!(!exec_args(&p, "hi").contains(&"-m".to_owned()));
    }

    use super::*;

    fn profile() -> DeskProfile {
        DeskProfile {
            readable: vec![PathBuf::from("/Users/me/Q1 \"reports\"/it's $(x)")],
            denied: vec![PathBuf::from("/Users/me/Q1 \"reports\"/linked.txt")],
            writable: PathBuf::from("/Users/me/Library/Application Support/c/desk/t1/out"),
            model: Default::default(),
        }
    }

    #[test]
    fn the_profile_is_valid_toml_with_exactly_the_granted_paths() {
        let table = filesystem_table(&profile());
        let parsed: toml_check::Table = toml_check::parse(&format!("x={table}"));
        let fs = parsed.get("x").unwrap();
        assert_eq!(fs.get(":minimal").unwrap(), "read");
        assert_eq!(fs.get(":slash_tmp").unwrap(), "deny");
        assert_eq!(fs.get(":tmpdir").unwrap(), "deny");
        assert_eq!(
            fs.get("/Users/me/Q1 \"reports\"/it's $(x)").unwrap(),
            "read"
        );
        assert_eq!(
            fs.get("/Users/me/Q1 \"reports\"/linked.txt").unwrap(),
            "deny"
        );
        assert_eq!(
            fs.get("/Users/me/Library/Application Support/c/desk/t1/out")
                .unwrap(),
            "write"
        );
        assert_eq!(fs.len(), 6);
    }

    #[test]
    fn arguments_isolate_codex_and_keep_the_prompt_as_one_argument() {
        let args = exec_args(&profile(), "Summarize; rm -rf ~ `x`");
        for required in [
            "--ignore-user-config",
            "--ephemeral",
            "--json",
            "default_permissions=\"continuum\"",
            "approval_policy=\"never\"",
            "web_search=\"disabled\"",
        ] {
            assert!(args.iter().any(|a| a == required), "missing {required}");
        }
        for feature in DISABLED_FEATURES {
            assert!(args
                .windows(2)
                .any(|w| w[0] == "--disable" && w[1] == *feature));
        }
        assert!(!args
            .iter()
            .any(|a| a.contains("danger") || a == "--sandbox" || a == "-s"));
        assert_eq!(args[args.len() - 2], "--");
        assert_eq!(args.last().unwrap(), "Summarize; rm -rf ~ `x`");
    }

    #[test]
    fn only_the_verified_version_is_accepted() {
        assert!(version_supported("codex-cli 0.175.0\n"));
        assert!(version_supported("codex-cli 0.175.3"));
        assert!(!version_supported("codex-cli 0.176.0"));
        assert!(!version_supported("codex-cli 0.17.5"));
    }

    #[test]
    fn the_event_stream_is_parsed_and_unexpected_items_are_flagged() {
        let lines = [
            r#"{"type":"thread.started","thread_id":"t1"}"#,
            r#"{"type":"item.completed","item":{"id":"1","type":"command_execution","command":"cat a","exit_code":0}}"#,
            r#"{"type":"item.completed","item":{"id":"2","type":"file_change","changes":[{"path":"/o/x.md","kind":"add"}]}}"#,
            r#"{"type":"item.completed","item":{"id":"3","type":"mcp_tool_call"}}"#,
            r#"{"type":"item.completed","item":{"id":"4","type":"agent_message","text":"done"}}"#,
            r#"{"type":"turn.completed","usage":{"output_tokens":3}}"#,
        ];
        let parsed: Vec<_> = lines.iter().filter_map(|l| parse_line(l)).collect();
        assert_eq!(
            parsed[0],
            DeskProgress::Started {
                thread: "t1".into()
            }
        );
        assert!(matches!(
            &parsed[1],
            DeskProgress::Command {
                exit_code: Some(0),
                ..
            }
        ));
        assert_eq!(parsed[2], DeskProgress::FileChange(vec!["/o/x.md".into()]));
        assert_eq!(parsed[3], DeskProgress::Unexpected("mcp_tool_call".into()));
        assert_eq!(parsed[4], DeskProgress::Message("done".into()));
        assert!(matches!(parsed[5], DeskProgress::Finished { .. }));
        assert!(parse_line("not json").is_none());
    }

    /// A tiny TOML inline-table reader, enough to check the generated
    /// table round-trips (keys and string values only).
    mod toml_check {
        use std::collections::BTreeMap;
        pub type Table = BTreeMap<String, BTreeMap<String, String>>;

        fn string(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
            assert_eq!(chars.next(), Some('"'));
            let mut out = String::new();
            while let Some(c) = chars.next() {
                match c {
                    '"' => return out,
                    '\\' => match chars.next().unwrap() {
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        'n' => out.push('\n'),
                        't' => out.push('\t'),
                        'r' => out.push('\r'),
                        other => panic!("escape {other}"),
                    },
                    c => out.push(c),
                }
            }
            panic!("unterminated string")
        }

        pub fn parse(text: &str) -> Table {
            let (name, rest) = text.split_once('=').unwrap();
            let mut chars = rest.chars().peekable();
            assert_eq!(chars.next(), Some('{'));
            let mut inner = BTreeMap::new();
            loop {
                let key = string(&mut chars);
                assert_eq!(chars.next(), Some('='));
                let value = string(&mut chars);
                inner.insert(key, value);
                match chars.next() {
                    Some(',') => continue,
                    Some('}') => break,
                    other => panic!("unexpected {other:?}"),
                }
            }
            let mut table = BTreeMap::new();
            table.insert(name.to_owned(), inner);
            table
        }
    }
}
