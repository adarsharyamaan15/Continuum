//! Discovery of installed coding-agent CLIs.
//!
//! This only locates executables on `PATH` and asks them for `--version`.
//! It does not read credential files, keychains or tokens. Authentication
//! status must come from each client's own supported command (for example
//! `codex login status`), which the real adapters will call.

use serde::{Deserialize, Serialize};
use std::env;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::process::Command;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredClient {
    pub name: String,
    pub executable: Option<PathBuf>,
    pub version: Option<String>,
}

/// The CLIs Continuum knows how to look for.
pub const KNOWN_CLIENTS: &[&str] = &["claude", "codex", "cursor-agent"];

/// Common install locations, searched after `PATH`. Apps started from
/// Finder do not inherit the user's shell `PATH`.
pub fn extra_search_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/usr/bin"),
    ];
    if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
        for sub in [
            ".local/bin",
            ".claude/local",
            ".npm-global/bin",
            ".bun/bin",
            ".volta/bin",
            ".cargo/bin",
        ] {
            dirs.push(home.join(sub));
        }
    }
    dirs
}

/// Finds an executable on `PATH` or in the common install locations,
/// without invoking a shell.
pub fn find_on_path(name: &str) -> Option<PathBuf> {
    let from_path = env::var_os("PATH")
        .map(|p| env::split_paths(&p).collect::<Vec<_>>())
        .unwrap_or_default();
    from_path
        .into_iter()
        .chain(extra_search_dirs())
        .map(|dir| dir.join(name))
        .find(|candidate| is_executable(candidate))
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

/// Runs `<executable> --version` with a timeout. Arguments are passed as a
/// vector; nothing is interpreted by a shell.
pub async fn version_of(executable: &Path) -> Option<String> {
    let child = Command::new(executable)
        .arg("--version")
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(Duration::from_secs(5), child)
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines()
        .next()
        .map(|l| l.trim().to_owned())
        .filter(|l| !l.is_empty())
}

pub async fn discover() -> Vec<DiscoveredClient> {
    let mut out = Vec::new();
    for name in KNOWN_CLIENTS {
        let executable = find_on_path(name);
        let version = match &executable {
            Some(path) => version_of(path).await,
            None => None,
        };
        out.push(DiscoveredClient {
            name: (*name).to_owned(),
            executable,
            version,
        });
    }
    out
}
