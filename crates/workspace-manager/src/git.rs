//! Read-only Git inspection.
//!
//! Invokes the `git` binary directly with an argument vector (never through a
//! shell), so paths cannot be interpreted as shell syntax.

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Command;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GitState {
    Repository {
        head: Option<String>,
        branch: Option<String>,
        changed_paths: Vec<String>,
    },
    NotARepository,
    GitUnavailable {
        reason: String,
    },
}

fn git(root: &Path, args: &[&str]) -> std::io::Result<std::process::Output> {
    Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        // Do not take index locks: we only observe.
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
}

fn stdout_line(output: &std::process::Output) -> Option<String> {
    if !output.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!s.is_empty()).then_some(s)
}

pub fn inspect(root: &Path) -> GitState {
    let inside = match git(root, &["rev-parse", "--is-inside-work-tree"]) {
        Ok(o) => o,
        Err(e) => {
            return GitState::GitUnavailable {
                reason: e.to_string(),
            }
        }
    };
    if stdout_line(&inside).as_deref() != Some("true") {
        return GitState::NotARepository;
    }
    let head = git(root, &["rev-parse", "HEAD"])
        .ok()
        .as_ref()
        .and_then(stdout_line);
    let branch = git(root, &["rev-parse", "--abbrev-ref", "HEAD"])
        .ok()
        .as_ref()
        .and_then(stdout_line);
    // The workspace may be a subfolder of a larger repository. Only report
    // changes inside the workspace, relative to the workspace root.
    let prefix = git(root, &["rev-parse", "--show-prefix"])
        .ok()
        .as_ref()
        .and_then(stdout_line)
        .unwrap_or_default();
    let changed_paths = git(
        root,
        &["status", "--porcelain=v1", "-z", "-uall", "--", "."],
    )
    .ok()
    .filter(|o| o.status.success())
    .map(|o| {
        parse_porcelain_z(&o.stdout)
            .into_iter()
            .filter_map(|p| p.strip_prefix(prefix.as_str()).map(str::to_owned))
            .collect()
    })
    .unwrap_or_default();
    GitState::Repository {
        head,
        branch,
        changed_paths,
    }
}

/// Parses `git status --porcelain=v1 -z` output into paths.
fn parse_porcelain_z(raw: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut entries = raw.split(|b| *b == 0).filter(|e| !e.is_empty());
    while let Some(entry) = entries.next() {
        if entry.len() < 4 {
            continue;
        }
        let status = &entry[..2];
        out.push(String::from_utf8_lossy(&entry[3..]).into_owned());
        // Renames and copies are followed by the original path.
        if status.contains(&b'R') || status.contains(&b'C') {
            entries.next();
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_workspace_only_reports_its_own_changes() {
        let outer = tempfile::tempdir().expect("tmp");
        let root = outer.path();
        let ok = |args: &[&str]| {
            std::process::Command::new("git")
                .arg("-C")
                .arg(root)
                .args(args)
                .output()
                .is_ok_and(|o| o.status.success())
        };
        if !ok(&["init", "-q"]) {
            return; // git not available
        }
        std::fs::create_dir_all(root.join("app/src")).expect("mkdir");
        std::fs::write(root.join("outside.txt"), "x").expect("write");
        std::fs::write(root.join("app/src/main.rs"), "fn main() {}").expect("write");
        match inspect(&root.join("app")) {
            GitState::Repository { changed_paths, .. } => {
                assert_eq!(changed_paths, vec!["src/main.rs"]);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn parses_porcelain() {
        let raw = b" M src/a.rs\0?? new.txt\0R  b.rs\0old.rs\0";
        assert_eq!(parse_porcelain_z(raw), vec!["b.rs", "new.txt", "src/a.rs"]);
    }
}
