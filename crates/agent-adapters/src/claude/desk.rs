//! Claude Code for general desktop work (ADR 0008, Claude section).
//!
//! Claude Code has no OS sandbox profile like Codex's, so the boundary is
//! built from its permission system, verified on 2026-12-12 with Claude Code
//! 2.1.341:
//!
//! - only the five file tools exist (`--tools Read,Glob,Grep,Write,Edit`):
//!   no shell, no web, no sub-agents;
//! - no user, project or local settings (`--setting-sources ""`), so no
//!   hooks, no permission rules and no `CLAUDE.md` from parent folders; no
//!   MCP servers (`--strict-mcp-config` with an empty config); no skills or
//!   slash commands; no saved session;
//! - default permission mode: every file access outside the working folder,
//!   every symlink leading out of it and every write asks for permission,
//!   and Claude Code sends each request to Continuum (`--permission-prompt-tool
//!   stdio`);
//! - Continuum answers each request itself from the grants: reads only of
//!   shared files (resolved through symlinks, hard-linked files refused),
//!   writes only into the private staging folder. Nothing is left to the
//!   model's judgement and nothing is forwarded to the user.
//!
//! The working folder is the task's staging folder, which holds only files
//! Continuum put there. The run fails closed if Claude Code reports any tool,
//! MCP server or permission mode other than the ones requested.

use crate::codex::desk::{DeskOutcome, DeskProgress};
use crate::process::prepare_agent_command;
use continuum_supervisor::{SupervisedProcess, TerminationPolicy};
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, Command};
use tokio::sync::{mpsc, watch};

/// The Claude Code release line these flags were verified with.
pub const VERIFIED_VERSION_PREFIX: &str = "2.1.";

pub const TOOLS: &[&str] = &["Read", "Glob", "Grep", "Write", "Edit"];

pub fn version_supported(version_output: &str) -> bool {
    version_output.trim().starts_with(VERIFIED_VERSION_PREFIX)
}

/// What a Claude desk run may touch. Paths are canonical.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClaudeDeskPolicy {
    /// Shared files and folders: readable.
    pub readable: Vec<PathBuf>,
    /// Hard-linked files inside `readable`: never readable.
    pub denied: Vec<PathBuf>,
    /// The staging folder: the working folder, readable and writable.
    pub staging: PathBuf,
    /// The screen's model and effort.
    pub model: continuum_core::models::ModelPick,
}

/// `--model`, `--fallback-model` and `--effort` for a screen's pick (none
/// for the default). A model not on the user's plan, or busy, falls back to
/// the next weaker one instead of failing the run.
pub fn model_args(pick: &continuum_core::models::ModelPick) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(m) = pick
        .model
        .as_deref()
        .filter(|m| continuum_core::models::safe_token(m))
    {
        out.extend(["--model".to_owned(), m.to_owned()]);
        let fallbacks = continuum_core::models::claude_fallbacks(m);
        if !fallbacks.is_empty() {
            out.extend(["--fallback-model".to_owned(), fallbacks.join(",")]);
        }
    }
    if let Some(e) = pick
        .effort
        .as_deref()
        .filter(|e| continuum_core::models::CLAUDE_EFFORTS.contains(e))
    {
        out.extend(["--effort".to_owned(), e.to_owned()]);
    }
    out
}

pub fn args() -> Vec<String> {
    [
        "-p",
        "--output-format",
        "stream-json",
        "--verbose",
        "--input-format",
        "stream-json",
        "--permission-prompt-tool",
        "stdio",
        "--permission-mode",
        "default",
        "--tools",
        &TOOLS.join(","),
        "--setting-sources",
        "",
        "--strict-mcp-config",
        "--mcp-config",
        r#"{"mcpServers":{}}"#,
        "--disable-slash-commands",
        "--no-session-persistence",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect()
}

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Deny(String),
}

fn has_dot_components(path: &Path) -> bool {
    path.components()
        .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
}

/// Canonical location of an existing path, or of a path that may not exist
/// yet (its deepest existing ancestor resolved, the rest appended).
fn resolve(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() || has_dot_components(path) {
        return None;
    }
    if let Ok(real) = path.canonicalize() {
        return Some(real);
    }
    let mut existing = path.to_path_buf();
    let mut rest = Vec::new();
    while !existing.exists() {
        rest.push(existing.file_name()?.to_owned());
        existing = existing.parent()?.to_path_buf();
    }
    let mut out = existing.canonicalize().ok()?;
    for name in rest.into_iter().rev() {
        out.push(name);
    }
    Some(out)
}

#[cfg(unix)]
fn hard_linked(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path)
        .map(|m| m.is_file() && m.nlink() > 1)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn hard_linked(_path: &Path) -> bool {
    false
}

/// The folder a glob pattern starts from: everything before the first
/// component containing a wildcard.
fn glob_base(pattern: &str) -> PathBuf {
    let mut base = PathBuf::new();
    for part in Path::new(pattern).components() {
        let text = part.as_os_str().to_string_lossy();
        if text.contains(['*', '?', '[', '{']) {
            break;
        }
        base.push(part);
    }
    base
}

impl ClaudeDeskPolicy {
    fn readable(&self, real: &Path) -> bool {
        real.starts_with(&self.staging) || self.readable.iter().any(|r| real.starts_with(r))
    }

    /// A folder search may only cover folders with no hard-linked files in
    /// them, since a search reads every file it walks.
    fn searchable(&self, real: &Path) -> bool {
        self.readable(real) && !self.denied.iter().any(|d| d.starts_with(real))
    }

    /// Decides one of Claude Code's permission requests. Refusals name only
    /// the path Claude asked for, never where a link really leads.
    pub fn decide(&self, tool: &str, input: &Value) -> Verdict {
        let path_of = |key: &str| input.get(key).and_then(Value::as_str).map(PathBuf::from);
        let at = |p: Option<PathBuf>| -> (String, Option<PathBuf>) {
            let p = p.unwrap_or_else(|| self.staging.clone());
            let p = if p.is_absolute() {
                p
            } else {
                self.staging.join(p)
            };
            (p.display().to_string(), resolve(&p))
        };
        let not_shared = |asked: &str| Verdict::Deny(format!("{asked} wasn't shared with Claude"));
        match tool {
            "Read" => match at(path_of("file_path")) {
                (asked, Some(real)) if self.denied.contains(&real) || hard_linked(&real) => {
                    Verdict::Deny(format!("{asked} has other hard links, so it isn't shared"))
                }
                (_, Some(real)) if self.readable(&real) => Verdict::Allow,
                (asked, _) => not_shared(&asked),
            },
            "Glob" => {
                let base = match (path_of("path"), input.get("pattern").and_then(Value::as_str)) {
                    (_, Some(p)) if Path::new(p).is_absolute() => Some(glob_base(p)),
                    (path, _) => path,
                };
                match at(base) {
                    (_, Some(real)) if self.readable(&real) => Verdict::Allow,
                    (asked, _) => not_shared(&asked),
                }
            }
            "Grep" => match at(path_of("path")) {
                (_, Some(real)) if self.searchable(&real) && !hard_linked(&real) => Verdict::Allow,
                (asked, Some(real)) if self.readable(&real) => Verdict::Deny(format!(
                    "{asked} contains hard-linked files, so it can't be searched; read files one by one instead"
                )),
                (asked, _) => not_shared(&asked),
            },
            "Write" | "Edit" => match at(path_of("file_path")) {
                (_, Some(real)) if real.starts_with(&self.staging) && real != self.staging => Verdict::Allow,
                _ => Verdict::Deny(
                    "Claude can only write into its working folder; Continuum saves results for the user".into(),
                ),
            },
            other => Verdict::Deny(format!("the {other} tool isn't available for this task")),
        }
    }
}

async fn write_line(stdin: &mut ChildStdin, value: Value) -> std::io::Result<()> {
    let mut bytes = serde_json::to_vec(&value)?;
    bytes.push(b'\n');
    stdin.write_all(&bytes).await?;
    stdin.flush().await
}

fn target_of(tool: &str, input: &Value) -> String {
    let key = match tool {
        "Glob" => "pattern",
        "Grep" => "path",
        _ => "file_path",
    };
    input
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("(working folder)")
        .to_owned()
}

/// Checks the `system/init` message: exactly the requested tools, no MCP
/// servers, default permission mode. Anything else fails closed.
pub fn check_init(init: &Value) -> Result<(), String> {
    let mut tools: Vec<String> = init
        .get("tools")
        .and_then(Value::as_array)
        .map(|t| {
            t.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    tools.sort();
    let mut expected: Vec<String> = TOOLS.iter().map(|t| (*t).to_owned()).collect();
    expected.sort();
    if tools != expected {
        return Err(format!("Claude Code offered unexpected tools: {tools:?}"));
    }
    if init
        .get("mcp_servers")
        .and_then(Value::as_array)
        .is_some_and(|m| !m.is_empty())
    {
        return Err("Claude Code loaded MCP servers".into());
    }
    match init.get("permissionMode").and_then(Value::as_str) {
        Some("default") => Ok(()),
        other => Err(format!("Claude Code is in permission mode {other:?}")),
    }
}

/// Runs one Claude desk task.
pub async fn run(
    executable: &Path,
    policy: &ClaudeDeskPolicy,
    prompt: &str,
    progress: mpsc::Sender<DeskProgress>,
    mut cancel: watch::Receiver<bool>,
) -> DeskOutcome {
    let mut command = Command::new(executable);
    command
        .args(args())
        .args(model_args(&policy.model))
        .current_dir(&policy.staging)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    prepare_agent_command(&mut command, executable);
    let mut process = match SupervisedProcess::spawn(&mut command) {
        Ok(p) => p,
        Err(e) => return DeskOutcome::Failed(format!("couldn't start Claude Code: {e}")),
    };
    let (Some(stdout), Some(mut stdin)) = (
        process.child_mut().stdout.take(),
        process.child_mut().stdin.take(),
    ) else {
        return DeskOutcome::Failed("Claude Code has no communication pipes".into());
    };
    let outcome = async {
        if let Err(e) = write_line(
            &mut stdin,
            json!({"type":"control_request","request_id":"init","request":{"subtype":"initialize"}}),
        )
        .await
        {
            return DeskOutcome::Failed(format!("Claude Code didn't start: {e}"));
        }
        let mut lines = BufReader::new(stdout).lines();
        let mut prompted = false;
        let mut checked = false;
        let mut last_message = None;
        let deadline = tokio::time::sleep(Duration::from_secs(45));
        tokio::pin!(deadline);
        loop {
            tokio::select! {
                _ = &mut deadline, if !checked => {
                    return DeskOutcome::Failed("Claude Code didn't start in time".into());
                }
                changed = cancel.changed() => {
                    if changed.is_err() || *cancel.borrow() {
                        return DeskOutcome::Cancelled { verified: false };
                    }
                }
                line = lines.next_line() => {
                    let line = match line {
                        Ok(Some(l)) => l,
                        Ok(None) => return DeskOutcome::Failed("Claude Code stopped without finishing".into()),
                        Err(e) => return DeskOutcome::Failed(format!("Claude Code stream error: {e}")),
                    };
                    let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                    let kind = v.get("type").and_then(Value::as_str).unwrap_or_default();
                    match kind {
                        "control_response" if !prompted => {
                            if v.pointer("/response/subtype").and_then(Value::as_str) != Some("success") {
                                return DeskOutcome::Failed("Claude Code rejected the session setup".into());
                            }
                            prompted = true;
                            let message = json!({"type":"user","session_id":"","parent_tool_use_id":null,
                                "message":{"role":"user","content":prompt}});
                            if let Err(e) = write_line(&mut stdin, message).await {
                                return DeskOutcome::Failed(format!("couldn't send the request: {e}"));
                            }
                        }
                        "system" if v.get("subtype").and_then(Value::as_str) == Some("init") => {
                            if let Err(reason) = check_init(&v) {
                                return DeskOutcome::Failed(format!("Stopped for safety: {reason}"));
                            }
                            checked = true;
                            let session = v.get("session_id").and_then(Value::as_str).unwrap_or_default();
                            let _ = progress.send(DeskProgress::Started { thread: session.to_owned() }).await;
                        }
                        "control_request" => {
                            let Some(id) = v.get("request_id").and_then(Value::as_str) else { continue };
                            let request = &v["request"];
                            if request.get("subtype").and_then(Value::as_str) != Some("can_use_tool") {
                                let _ = write_line(&mut stdin, json!({"type":"control_response","response":{
                                    "subtype":"error","request_id":id,"error":"not supported"}})).await;
                                continue;
                            }
                            let tool = request.get("tool_name").and_then(Value::as_str).unwrap_or("tool");
                            let input = request.get("input").cloned().unwrap_or(Value::Null);
                            let verdict = if checked { policy.decide(tool, &input) } else {
                                Verdict::Deny("session not verified yet".into())
                            };
                            let response = match &verdict {
                                Verdict::Allow => json!({"behavior":"allow","updatedInput":input}),
                                Verdict::Deny(reason) => json!({"behavior":"deny","message":format!("Refused by Continuum: {reason}")}),
                            };
                            if let Err(e) = write_line(&mut stdin, json!({"type":"control_response","response":{
                                "subtype":"success","request_id":id,"response":response}})).await {
                                return DeskOutcome::Failed(format!("couldn't answer Claude Code: {e}"));
                            }
                            let target = target_of(tool, &input);
                            let event = match verdict {
                                Verdict::Allow => DeskProgress::Command { command: format!("{tool} {target}"), exit_code: Some(0) },
                                Verdict::Deny(reason) => DeskProgress::Refused { tool: tool.into(), target, reason },
                            };
                            let _ = progress.send(event).await;
                        }
                        "assistant" => {
                            let blocks = v.pointer("/message/content").and_then(Value::as_array).cloned().unwrap_or_default();
                            for b in blocks {
                                match b.get("type").and_then(Value::as_str) {
                                    Some("text") => {
                                        if let Some(t) = b.get("text").and_then(Value::as_str) {
                                            if !t.trim().is_empty() {
                                                last_message = Some(t.to_owned());
                                                let _ = progress.send(DeskProgress::Message(t.to_owned())).await;
                                            }
                                        }
                                    }
                                    Some("tool_use") => {
                                        let name = b.get("name").and_then(Value::as_str).unwrap_or("tool");
                                        if !TOOLS.contains(&name) {
                                            let _ = progress.send(DeskProgress::Unexpected(name.to_owned())).await;
                                        } else if matches!(name, "Write" | "Edit") {
                                            let target = target_of(name, b.get("input").unwrap_or(&Value::Null));
                                            let _ = progress.send(DeskProgress::FileChange(vec![target])).await;
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                        "result" => {
                            let text = v.get("result").and_then(Value::as_str).map(str::to_owned);
                            let failed = v.get("is_error").and_then(Value::as_bool).unwrap_or(false)
                                || v.get("subtype").and_then(Value::as_str) != Some("success");
                            let _ = progress.send(DeskProgress::Finished { usage: v.get("usage").cloned().unwrap_or(Value::Null) }).await;
                            if failed {
                                let reason = text.unwrap_or_else(|| "Claude Code reported an error".into());
                                let lower = reason.to_lowercase();
                                return DeskOutcome::Failed(if lower.contains("limit") {
                                    format!("Claude's usage limit was reached: {reason}")
                                } else { reason });
                            }
                            return DeskOutcome::Completed { last_message: text.or(last_message) };
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    .await;
    drop(stdin);
    let safety = process.terminate(TerminationPolicy::default()).await;
    match outcome {
        DeskOutcome::Cancelled { .. } => DeskOutcome::Cancelled {
            verified: safety.is_safe(),
        },
        other => other,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {

    #[test]
    fn model_args_follow_the_pick() {
        use continuum_core::models::ModelPick;
        assert!(model_args(&ModelPick::default()).is_empty());
        let a = model_args(&ModelPick {
            model: Some("fable".into()),
            effort: Some("high".into()),
        });
        assert_eq!(
            a,
            [
                "--model",
                "fable",
                "--fallback-model",
                "opus,sonnet",
                "--effort",
                "high"
            ]
        );
        let a = model_args(&ModelPick {
            model: Some("--x".into()),
            effort: Some("huge".into()),
        });
        assert!(a.is_empty(), "unsafe values are dropped");
    }

    use super::*;

    struct Fx {
        _dir: tempfile::TempDir,
        shared: PathBuf,
        private: PathBuf,
        policy: ClaudeDeskPolicy,
    }

    fn fx() -> Fx {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let shared = root.join("shared docs");
        let private = root.join("private");
        let staging = root.join("staging");
        for d in [&shared, &private, &staging] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(shared.join("a.txt"), "a").unwrap();
        std::fs::write(private.join("secret.txt"), "s").unwrap();
        std::os::unix::fs::symlink(private.join("secret.txt"), shared.join("link.txt")).unwrap();
        std::os::unix::fs::symlink(&private, staging.join("dirlink")).unwrap();
        std::fs::hard_link(private.join("secret.txt"), shared.join("hard.txt")).unwrap();
        let policy = ClaudeDeskPolicy {
            readable: vec![shared.clone()],
            denied: vec![shared.join("hard.txt")],
            staging,
            model: Default::default(),
        };
        Fx {
            _dir: dir,
            shared,
            private,
            policy,
        }
    }

    fn read(f: &Fx, p: &Path) -> Verdict {
        f.policy.decide("Read", &json!({ "file_path": p }))
    }

    #[test]
    fn reads_follow_the_grants_through_symlinks_and_refuse_hard_links() {
        let f = fx();
        assert_eq!(read(&f, &f.shared.join("a.txt")), Verdict::Allow);
        assert!(matches!(
            read(&f, &f.private.join("secret.txt")),
            Verdict::Deny(_)
        ));
        match read(&f, &f.shared.join("link.txt")) {
            Verdict::Deny(reason) => assert!(!reason.contains("secret.txt"), "{reason}"),
            Verdict::Allow => panic!("a link out of the grant was allowed"),
        }
        assert!(matches!(
            read(&f, &f.shared.join("hard.txt")),
            Verdict::Deny(_)
        ));
        assert!(matches!(
            read(&f, &f.policy.staging.join("dirlink/secret.txt")),
            Verdict::Deny(_)
        ));
        assert!(matches!(
            read(&f, &f.shared.join("../private/secret.txt")),
            Verdict::Deny(_)
        ));
        assert!(matches!(
            read(&f, Path::new("relative.txt")),
            Verdict::Allow | Verdict::Deny(_)
        ));
    }

    #[test]
    fn searches_and_writes_are_bounded() {
        let f = fx();
        let d = |tool: &str, input: Value| f.policy.decide(tool, &input);
        // The shared folder has a hard-linked file, so it can't be searched.
        assert!(matches!(
            d("Grep", json!({"pattern":"x","path": f.shared})),
            Verdict::Deny(_)
        ));
        assert!(matches!(
            d("Grep", json!({"pattern":"x","path": f.private})),
            Verdict::Deny(_)
        ));
        assert_eq!(
            d("Grep", json!({"pattern":"x"})),
            Verdict::Allow,
            "staging by default"
        );
        assert_eq!(
            d(
                "Glob",
                json!({"pattern": format!("{}/*.txt", f.shared.display())})
            ),
            Verdict::Allow
        );
        assert!(matches!(
            d(
                "Glob",
                json!({"pattern": format!("{}/*", f.private.display())})
            ),
            Verdict::Deny(_)
        ));
        assert_eq!(
            d(
                "Write",
                json!({"file_path": f.policy.staging.join("out/index.md")})
            ),
            Verdict::Allow
        );
        assert!(matches!(
            d("Write", json!({"file_path": f.shared.join("x.md")})),
            Verdict::Deny(_)
        ));
        assert!(matches!(
            d(
                "Write",
                json!({"file_path": f.policy.staging.join("dirlink/x.md")})
            ),
            Verdict::Deny(_)
        ));
        assert!(matches!(
            d("Bash", json!({"command":"cat /etc/hosts"})),
            Verdict::Deny(_)
        ));
        assert!(matches!(
            d("WebFetch", json!({"url":"https://example.com"})),
            Verdict::Deny(_)
        ));
    }

    #[test]
    fn the_session_must_match_what_was_requested() {
        let ok = json!({"tools":["Edit","Glob","Grep","Read","Write"],"mcp_servers":[],"permissionMode":"default"});
        assert!(check_init(&ok).is_ok());
        let extra = json!({"tools":["Bash","Edit","Glob","Grep","Read","Write"],"mcp_servers":[],"permissionMode":"default"});
        assert!(check_init(&extra).is_err());
        let mcp = json!({"tools":["Edit","Glob","Grep","Read","Write"],"mcp_servers":[{"name":"x"}],"permissionMode":"default"});
        assert!(check_init(&mcp).is_err());
        let bypass = json!({"tools":["Edit","Glob","Grep","Read","Write"],"mcp_servers":[],"permissionMode":"bypassPermissions"});
        assert!(check_init(&bypass).is_err());
    }

    #[test]
    fn arguments_restrict_tools_settings_and_mcp() {
        let a = args();
        for pair in [
            ["--tools", "Read,Glob,Grep,Write,Edit"],
            ["--setting-sources", ""],
            ["--permission-mode", "default"],
            ["--permission-prompt-tool", "stdio"],
        ] {
            assert!(
                a.windows(2).any(|w| w[0] == pair[0] && w[1] == pair[1]),
                "{pair:?}"
            );
        }
        assert!(a.contains(&"--strict-mcp-config".to_owned()));
        assert!(!a
            .iter()
            .any(|x| x.contains("bypass") || x == "--dangerously-skip-permissions"));
    }
}
