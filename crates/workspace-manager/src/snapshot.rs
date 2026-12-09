//! Content snapshots of a workspace.
//!
//! Real agents run as separate processes and write files themselves, sometimes
//! through shell commands that never show up as a "file change" event. Taking
//! a snapshot before an agent starts and diffing it afterwards tells Continuum
//! exactly what changed, regardless of how.

use crate::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

/// Directories that are never part of a project's source state.
const IGNORED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    ".next",
    ".venv",
    "venv",
    "__pycache__",
    ".gradle",
    ".idea",
];
const IGNORED_FILES: &[&str] = &[".DS_Store"];
/// Larger files are skipped (generated assets, binaries).
pub const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;
/// Safety valve for very large trees.
pub const MAX_FILES: usize = 50_000;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    /// Workspace-relative path (always `/`-separated) → SHA-256.
    pub files: BTreeMap<String, String>,
    /// True if the file limit was reached and the snapshot is partial.
    pub truncated: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotDiff {
    /// Added or modified files with their new hash.
    pub changed: Vec<(String, String)>,
    pub deleted: Vec<String>,
}

impl SnapshotDiff {
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.deleted.is_empty()
    }
}

impl Snapshot {
    pub fn diff(&self, after: &Snapshot) -> SnapshotDiff {
        let mut diff = SnapshotDiff::default();
        for (path, hash) in &after.files {
            if self.files.get(path) != Some(hash) {
                diff.changed.push((path.clone(), hash.clone()));
            }
        }
        for path in self.files.keys() {
            if !after.files.contains_key(path) && !(after.truncated || self.truncated) {
                diff.deleted.push(path.clone());
            }
        }
        diff
    }
}

/// Hashes every regular file under `root`, skipping ignored directories,
/// symlinks and oversized files.
pub fn snapshot(root: &Path) -> io::Result<Snapshot> {
    let mut snap = Snapshot::default();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let mut entries: Vec<_> = fs::read_dir(&dir)?.collect::<Result<_, _>>()?;
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            let meta = fs::symlink_metadata(entry.path())?;
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                if !IGNORED_DIRS.contains(&name.as_str()) {
                    stack.push(entry.path());
                }
                continue;
            }
            if !meta.is_file()
                || IGNORED_FILES.contains(&name.as_str())
                || meta.len() > MAX_FILE_BYTES
            {
                continue;
            }
            if snap.files.len() >= MAX_FILES {
                snap.truncated = true;
                return Ok(snap);
            }
            let Ok(relative) = entry.path().strip_prefix(root).map(|p| p.to_path_buf()) else {
                continue;
            };
            let key = relative
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            match fs::read(entry.path()) {
                Ok(bytes) => {
                    snap.files.insert(key, sha256_hex(&bytes));
                }
                // A file can vanish between listing and reading.
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
    }
    Ok(snap)
}

/// The workspace was still changing when Continuum needed it to be still.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StillChanging {
    pub paths: Vec<String>,
}

/// Waits until two consecutive snapshots, `interval` apart, are identical
/// `stable_rounds` times in a row. Fails if that does not happen within
/// `max_wait`. Used after an agent is stopped: if files keep changing, some
/// process is still writing and the workspace must not be handed over.
pub fn wait_for_quiescence(
    root: &Path,
    interval: std::time::Duration,
    stable_rounds: u32,
    max_wait: std::time::Duration,
) -> Result<Snapshot, StillChanging> {
    let start = std::time::Instant::now();
    let read = || {
        snapshot(root).map_err(|_| StillChanging {
            paths: vec!["(workspace unreadable)".into()],
        })
    };
    let mut previous = read()?;
    let mut stable = 0;
    let mut last_changes = Vec::new();
    loop {
        std::thread::sleep(interval);
        let current = read()?;
        let diff = previous.diff(&current);
        if diff.is_empty() {
            stable += 1;
            if stable >= stable_rounds {
                return Ok(current);
            }
        } else {
            stable = 0;
            last_changes = diff
                .changed
                .iter()
                .map(|(p, _)| p.clone())
                .chain(diff.deleted.iter().cloned())
                .collect();
        }
        previous = current;
        if start.elapsed() >= max_wait {
            return Err(StillChanging {
                paths: last_changes,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_reports_added_modified_and_deleted_files() {
        let dir = tempfile::tempdir().expect("tmp");
        let root = dir.path();
        fs::create_dir_all(root.join("src")).expect("mkdir");
        fs::create_dir_all(root.join("node_modules/pkg")).expect("mkdir");
        fs::write(root.join("src/a.rs"), "a").expect("write");
        fs::write(root.join("src/b.rs"), "b").expect("write");
        fs::write(root.join("node_modules/pkg/x.js"), "ignored").expect("write");
        let before = snapshot(root).expect("snap");
        assert_eq!(before.files.len(), 2, "node_modules must be ignored");

        fs::write(root.join("src/a.rs"), "a2").expect("write");
        fs::remove_file(root.join("src/b.rs")).expect("rm");
        fs::write(root.join("new.txt"), "n").expect("write");
        let after = snapshot(root).expect("snap");

        let diff = before.diff(&after);
        let changed: Vec<&str> = diff.changed.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(changed, vec!["new.txt", "src/a.rs"]);
        assert_eq!(diff.deleted, vec!["src/b.rs"]);
        assert!(before.diff(&before).is_empty());
    }
}
