//! Shared helpers for adapters that drive a real agent process.

use crate::discovery;
use continuum_core::AgentEvent;
use continuum_workspace::{snapshot, Snapshot};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use tokio::sync::mpsc;

/// `PATH` for child processes: the user's PATH plus the usual install
/// locations. Apps launched from Finder get a minimal PATH, and CLIs installed
/// through npm need `node` to be findable.
pub fn child_path(executable: &Path) -> OsString {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(parent) = executable.parent() {
        dirs.push(parent.to_path_buf());
    }
    dirs.extend(discovery::extra_search_dirs());
    if let Some(existing) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&existing));
    }
    std::env::join_paths(dirs).unwrap_or_default()
}

/// Tracks which files changed while an agent ran, independently of what the
/// agent reported.
pub struct ChangeTracker {
    root: PathBuf,
    last: Snapshot,
}

impl ChangeTracker {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            last: snapshot(root).unwrap_or_default(),
        }
    }

    /// Emits `FileWritten` / `FileDeleted` for everything that changed since
    /// the previous call. Returns `false` if the event channel is closed.
    pub async fn flush(&mut self, events: &mpsc::Sender<AgentEvent>) -> bool {
        let Ok(now) = snapshot(&self.root) else {
            return true;
        };
        let diff = self.last.diff(&now);
        self.last = now;
        for (path, sha256) in diff.changed {
            if events
                .send(AgentEvent::FileWritten { path, sha256 })
                .await
                .is_err()
            {
                return false;
            }
        }
        for path in diff.deleted {
            if events.send(AgentEvent::FileDeleted { path }).await.is_err() {
                return false;
            }
        }
        true
    }
}

/// Keeps the tail of long tool output for the event log.
pub fn excerpt(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    let tail: String = text.chars().skip(count - max_chars).collect();
    format!("…{tail}")
}

/// Environment variables that could switch a CLI to paid API billing or a
/// different provider. They are removed from every agent process so that
/// only the user's subscription sign-in is used.
pub const BILLING_ENV_VARS: &[&str] = &[
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "ANTHROPIC_BASE_URL",
    "ANTHROPIC_BEDROCK_BASE_URL",
    "ANTHROPIC_VERTEX_BASE_URL",
    "ANTHROPIC_VERTEX_PROJECT_ID",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
    "CLAUDE_CODE_USE_FOUNDRY",
    "AWS_BEARER_TOKEN_BEDROCK",
    "OPENAI_API_KEY",
    "OPENAI_BASE_URL",
    "OPENAI_ORG_ID",
    "OPENAI_PROJECT_ID",
    "CODEX_API_KEY",
    "AZURE_OPENAI_API_KEY",
];

/// Prepares an agent command: own PATH, no billing-related variables.
pub fn prepare_agent_command(command: &mut tokio::process::Command, executable: &Path) {
    command.env("PATH", child_path(executable));
    for var in BILLING_ENV_VARS {
        command.env_remove(var);
    }
}

/// Shuts an execution down and decides whether its workspace may be handed
/// to another agent: every supervised process must be gone **and** the
/// workspace must have stopped changing. Anything else is unsafe.
pub async fn finalize_execution(
    process: &mut continuum_supervisor::SupervisedProcess,
    root: &Path,
) -> continuum_core::ExecutionSafety {
    let processes = process
        .terminate(continuum_supervisor::TerminationPolicy::default())
        .await;
    if !processes.is_safe() {
        return processes;
    }
    workspace_quiet(root).await
}

/// Waits for the workspace to stop changing (bounded).
pub async fn workspace_quiet(root: &Path) -> continuum_core::ExecutionSafety {
    use continuum_core::ExecutionSafety;
    let root = root.to_path_buf();
    let check = tokio::task::spawn_blocking(move || {
        continuum_workspace::wait_for_quiescence(
            &root,
            std::time::Duration::from_millis(250),
            2,
            std::time::Duration::from_secs(5),
        )
    })
    .await;
    match check {
        Ok(Ok(_)) => ExecutionSafety::Safe,
        Ok(Err(still)) => ExecutionSafety::Unsafe {
            reason: format!(
                "files were still changing after the agent's processes stopped ({})",
                still.paths.join(", ")
            ),
        },
        Err(e) => ExecutionSafety::Unsafe {
            reason: format!("could not check the workspace: {e}"),
        },
    }
}

/// The event recorded when a supervised process group starts.
pub fn process_started_event(
    process: &continuum_supervisor::SupervisedProcess,
    command: &str,
) -> AgentEvent {
    let id = process.identity();
    AgentEvent::ProcessStarted {
        pid: id.pid,
        pgid: id.pgid,
        started: id.started.clone(),
        command: command.to_owned(),
    }
}

/// Variables that change between shells without changing what a command can
/// do. They are left out of the environment digest.
const VOLATILE_ENV_VARS: &[&str] = &[
    "_",
    "SHLVL",
    "PWD",
    "OLDPWD",
    "TERM_SESSION_ID",
    "SECURITYSESSIONID",
];

/// Digest of the environment an agent process receives (after billing
/// variables are removed and PATH is set). Each value is hashed separately,
/// so the digest never contains or reveals raw values such as secrets, yet
/// any change to a variable produces a different digest.
pub fn environment_digest(executable: &Path) -> String {
    let mut vars: std::collections::BTreeMap<String, String> = std::env::vars_os()
        .map(|(k, v)| {
            (
                k.to_string_lossy().into_owned(),
                v.to_string_lossy().into_owned(),
            )
        })
        .collect();
    digest_of(&mut vars, executable)
}

fn digest_of(vars: &mut std::collections::BTreeMap<String, String>, executable: &Path) -> String {
    for name in BILLING_ENV_VARS.iter().chain(VOLATILE_ENV_VARS) {
        vars.remove(*name);
    }
    vars.insert(
        "PATH".into(),
        child_path(executable).to_string_lossy().into_owned(),
    );
    let mut material = String::new();
    for (name, value) in vars.iter() {
        material.push_str(name);
        material.push('=');
        material.push_str(&continuum_workspace::sha256_hex(value.as_bytes()));
        material.push('\n');
    }
    format!(
        "sha256:{}",
        continuum_workspace::sha256_hex(material.as_bytes())
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn env(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn environment_digest_tracks_changes_without_revealing_values() {
        let exe = Path::new("/usr/bin/true");
        let a = digest_of(
            &mut env(&[("HOME", "/h"), ("SECRET_TOKEN", "hunter2hunter2")]),
            exe,
        );
        let same = digest_of(
            &mut env(&[("HOME", "/h"), ("SECRET_TOKEN", "hunter2hunter2")]),
            exe,
        );
        let changed = digest_of(
            &mut env(&[("HOME", "/h"), ("SECRET_TOKEN", "different")]),
            exe,
        );
        let added = digest_of(
            &mut env(&[
                ("HOME", "/h"),
                ("SECRET_TOKEN", "hunter2hunter2"),
                ("NEW", "1"),
            ]),
            exe,
        );
        assert_eq!(a, same);
        assert_ne!(a, changed);
        assert_ne!(a, added);
        assert!(!a.contains("hunter2"));
        // Shell noise and scrubbed billing variables don't matter.
        let noisy = digest_of(
            &mut env(&[
                ("HOME", "/h"),
                ("SECRET_TOKEN", "hunter2hunter2"),
                ("SHLVL", "3"),
                ("OPENAI_API_KEY", "sk-x"),
            ]),
            exe,
        );
        assert_eq!(a, noisy);
    }
}
