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
    // Same PATH as real runs: npm-installed CLIs (Codex) are scripts that
    // need `node`, which isn't on the bare PATH of an app opened from Finder.
    let child = Command::new(executable)
        .arg("--version")
        .env("PATH", crate::process::child_path(executable))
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

/// Apps opened from Finder start with a bare `PATH` (`/usr/bin:/bin:…`),
/// so CLIs installed with Homebrew, npm or nvm (and the `node` they run on)
/// can't be found. This asks the user's login shell for its `PATH` once,
/// with a time limit, and puts it, the current `PATH` and the usual install
/// folders into this process's `PATH`. Call it first thing in `main`,
/// before any other thread exists.
pub fn adopt_login_shell_path() {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(shell_path) = login_shell_path(Duration::from_secs(3)) {
        dirs.extend(env::split_paths(&shell_path));
    }
    if let Some(existing) = env::var_os("PATH") {
        dirs.extend(env::split_paths(&existing));
    }
    dirs.extend(extra_search_dirs());
    let mut seen = std::collections::HashSet::new();
    dirs.retain(|d| !d.as_os_str().is_empty() && seen.insert(d.clone()));
    if let Ok(joined) = env::join_paths(dirs) {
        env::set_var("PATH", joined);
    }
}

const PATH_START: &str = "__CONTINUUM_PATH__";
const PATH_END: &str = "__CONTINUUM_END__";

/// The `PATH` the user's login shell sets up, or `None` if the shell is
/// missing, slow (past `timeout`) or prints nothing usable.
fn login_shell_path(timeout: Duration) -> Option<std::ffi::OsString> {
    use std::io::Read;
    let shell = env::var_os("SHELL")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && is_executable(p))
        .unwrap_or_else(|| PathBuf::from("/bin/zsh"));
    let mut child = std::process::Command::new(&shell)
        .arg("-ilc")
        .arg(format!("printf '{PATH_START}%s{PATH_END}' \"$PATH\""))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let deadline = std::time::Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut out = String::new();
    child.stdout.take()?.read_to_string(&mut out).ok()?;
    marked_path(&out)
}

/// Picks the marked `PATH` out of shell output that may contain banners.
fn marked_path(out: &str) -> Option<std::ffi::OsString> {
    let start = out.find(PATH_START)? + PATH_START.len();
    let end = out[start..].find(PATH_END)? + start;
    let path = out[start..end].trim();
    (!path.is_empty()).then(|| std::ffi::OsString::from(path))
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// The bug behind "Couldn't read the Codex version.": Codex is a script
    /// run by `node` (`#!/usr/bin/env node`), and an app opened from Finder
    /// has no `node` on its PATH. The interpreter here lives next to the
    /// script, like Homebrew's `node` next to `codex`, and is found only
    /// because the version check gets the same PATH as real runs.
    #[cfg(unix)]
    #[tokio::test]
    async fn the_version_check_finds_an_interpreter_installed_next_to_the_cli() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let interpreter = dir.path().join("continuum-test-node");
        std::fs::write(&interpreter, "#!/bin/sh\necho 'fake-cli 0.175.0'\n").unwrap();
        let cli = dir.path().join("fake-cli");
        std::fs::write(&cli, "#!/usr/bin/env continuum-test-node\n").unwrap();
        for f in [&interpreter, &cli] {
            std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert_eq!(version_of(&cli).await.as_deref(), Some("fake-cli 0.175.0"));
    }

    #[test]
    fn the_shell_path_is_read_past_any_banner() {
        let out = format!("Welcome!\nlast login\n{PATH_START}/opt/homebrew/bin:/usr/bin{PATH_END}");
        assert_eq!(
            marked_path(&out),
            Some(std::ffi::OsString::from("/opt/homebrew/bin:/usr/bin"))
        );
        assert_eq!(marked_path("no marker here"), None);
        assert_eq!(marked_path(&format!("{PATH_START}{PATH_END}")), None);
    }
}
