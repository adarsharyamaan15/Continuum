//! Workspace ownership and file safety.
//!
//! ## Ownership model: fenced leases
//!
//! At most one agent owns a workspace at a time. Ownership is a [`Lease`]
//! carrying a monotonically increasing *epoch* (a fencing token). Every
//! revocation or release bumps the epoch, so a writer holding an old lease —
//! for example a zombie agent process that ignored a stop request — is
//! rejected even if it still has a handle. Writes are serialized under one
//! lock, so two writes can never interleave.
//!
//! Mock agents write through [`GuardedWriter`], which enforces the lease
//! directly. Real agents (separate processes) write to disk themselves; for
//! them the same guarantee comes from process supervision (only one agent
//! process is alive per workspace) plus checkpoint-time reconciliation, which
//! detects any file whose content differs from what was observed.

mod git;
pub mod grants;
pub mod restore;
mod snapshot;

pub use git::GitState;
pub use snapshot::{snapshot, wait_for_quiescence, Snapshot, SnapshotDiff, StillChanging};

use continuum_core::AgentId;
use sha2::{Digest, Sha256};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Debug, thiserror::Error)]
pub enum WorkspaceError {
    #[error("path `{0}` is outside the workspace or not a plain relative path")]
    PathEscapesWorkspace(String),
    #[error("workspace is already owned by {holder}")]
    AlreadyOwned { holder: AgentId },
    #[error("stale lease for {agent}: lease epoch {lease_epoch}, current epoch {current_epoch}")]
    StaleLease {
        agent: AgentId,
        lease_epoch: u64,
        current_epoch: u64,
    },
    #[error("workspace is quarantined: {reason}")]
    Quarantined { reason: String },
    #[error("workspace root `{0}` is not a directory")]
    NotADirectory(String),
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("workspace lock poisoned")]
    Poisoned,
}

pub type Result<T> = std::result::Result<T, WorkspaceError>;

/// Proof of ownership. Cheap to clone; only valid while its epoch is current.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lease {
    pub agent: AgentId,
    pub epoch: u64,
}

/// One attempted write, kept in memory for auditing and tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteRecord {
    pub seq: u64,
    pub agent: AgentId,
    pub epoch: u64,
    pub path: String,
    pub accepted: bool,
}

#[derive(Debug, Default)]
struct Inner {
    holder: Option<AgentId>,
    /// Set when an execution could not be confirmed stopped. No agent may
    /// acquire the workspace until it is cleared after re-verification.
    quarantine: Option<String>,
    epoch: u64,
    seq: u64,
    log: Vec<WriteRecord>,
}

#[derive(Debug)]
pub struct Workspace {
    root: PathBuf,
    inner: Mutex<Inner>,
}

impl Workspace {
    pub fn open(root: &Path) -> Result<Arc<Self>> {
        let root = root.canonicalize()?;
        if !root.is_dir() {
            return Err(WorkspaceError::NotADirectory(root.display().to_string()));
        }
        Ok(Arc::new(Self {
            root,
            inner: Mutex::new(Inner::default()),
        }))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn lock(&self) -> Result<MutexGuard<'_, Inner>> {
        self.inner.lock().map_err(|_| WorkspaceError::Poisoned)
    }

    /// Grants exclusive ownership to `agent`.
    pub fn acquire(&self, agent: &AgentId) -> Result<Lease> {
        let mut inner = self.lock()?;
        if let Some(reason) = &inner.quarantine {
            return Err(WorkspaceError::Quarantined {
                reason: reason.clone(),
            });
        }
        if let Some(holder) = &inner.holder {
            return Err(WorkspaceError::AlreadyOwned {
                holder: holder.clone(),
            });
        }
        inner.epoch += 1;
        inner.holder = Some(agent.clone());
        Ok(Lease {
            agent: agent.clone(),
            epoch: inner.epoch,
        })
    }

    /// Ends the current ownership, whoever holds it, and invalidates every
    /// outstanding writer. Returns the previous holder.
    pub fn revoke(&self) -> Result<Option<AgentId>> {
        let mut inner = self.lock()?;
        inner.epoch += 1;
        Ok(inner.holder.take())
    }

    /// Blocks every future `acquire` until [`Workspace::clear_quarantine`].
    pub fn quarantine(&self, reason: &str) -> Result<()> {
        self.lock()?.quarantine = Some(reason.to_owned());
        Ok(())
    }

    pub fn clear_quarantine(&self) -> Result<()> {
        self.lock()?.quarantine = None;
        Ok(())
    }

    pub fn quarantined(&self) -> Result<Option<String>> {
        Ok(self.lock()?.quarantine.clone())
    }

    pub fn holder(&self) -> Result<Option<AgentId>> {
        Ok(self.lock()?.holder.clone())
    }

    pub fn current_epoch(&self) -> Result<u64> {
        Ok(self.lock()?.epoch)
    }

    pub fn writer(self: &Arc<Self>, lease: Lease) -> GuardedWriter {
        GuardedWriter {
            workspace: Arc::clone(self),
            lease,
        }
    }

    pub fn write_log(&self) -> Result<Vec<WriteRecord>> {
        Ok(self.lock()?.log.clone())
    }

    /// Resolves a workspace-relative path, refusing anything that could reach
    /// outside the root: absolute paths, `..`, `.` and symlinks that point out.
    pub fn resolve(&self, relative: &str) -> Result<PathBuf> {
        let escape = || WorkspaceError::PathEscapesWorkspace(relative.to_owned());
        let rel = Path::new(relative);
        if relative.is_empty() || rel.is_absolute() {
            return Err(escape());
        }
        if !rel.components().all(|c| matches!(c, Component::Normal(_))) {
            return Err(escape());
        }
        let full = self.root.join(rel);
        // The deepest existing ancestor must still canonicalize inside root,
        // otherwise a symlinked directory is redirecting us elsewhere.
        let mut ancestor = full.parent();
        while let Some(dir) = ancestor {
            if dir.exists() {
                if !dir.canonicalize()?.starts_with(&self.root) {
                    return Err(escape());
                }
                break;
            }
            ancestor = dir.parent();
        }
        if let Ok(meta) = fs::symlink_metadata(&full) {
            if meta.file_type().is_symlink() {
                return Err(escape());
            }
        }
        Ok(full)
    }

    /// SHA-256 of a file, or `None` if it does not exist.
    pub fn hash_file(&self, relative: &str) -> Result<Option<String>> {
        let path = self.resolve(relative)?;
        match fs::read(&path) {
            Ok(bytes) => Ok(Some(sha256_hex(&bytes))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn read_to_string(&self, relative: &str) -> Result<Option<String>> {
        let path = self.resolve(relative)?;
        match fs::read_to_string(&path) {
            Ok(s) => Ok(Some(s)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn git_state(&self) -> GitState {
        git::inspect(&self.root)
    }
}

/// A write handle bound to one lease.
#[derive(Clone, Debug)]
pub struct GuardedWriter {
    workspace: Arc<Workspace>,
    lease: Lease,
}

impl GuardedWriter {
    pub fn lease(&self) -> &Lease {
        &self.lease
    }

    pub fn workspace_root(&self) -> &Path {
        self.workspace.root()
    }

    /// Atomically writes a file if, and only if, this writer's lease is still
    /// current. Returns the SHA-256 of the written contents.
    pub fn write(&self, relative: &str, contents: &[u8]) -> Result<String> {
        let mut inner = self.workspace.lock()?;
        inner.seq += 1;
        let seq = inner.seq;
        let current =
            inner.holder.as_ref() == Some(&self.lease.agent) && inner.epoch == self.lease.epoch;
        if !current {
            let current_epoch = inner.epoch;
            inner.log.push(WriteRecord {
                seq,
                agent: self.lease.agent.clone(),
                epoch: self.lease.epoch,
                path: relative.to_owned(),
                accepted: false,
            });
            return Err(WorkspaceError::StaleLease {
                agent: self.lease.agent.clone(),
                lease_epoch: self.lease.epoch,
                current_epoch,
            });
        }
        let path = self.workspace.resolve(relative)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        // Write to a sibling temp file then rename: readers never see a
        // half-written file.
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let tmp = path.with_file_name(format!(".{file_name}.continuum-tmp"));
        fs::write(&tmp, contents)?;
        fs::rename(&tmp, &path)?;
        inner.log.push(WriteRecord {
            seq,
            agent: self.lease.agent.clone(),
            epoch: self.lease.epoch,
            path: relative.to_owned(),
            accepted: true,
        });
        Ok(sha256_hex(contents))
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws() -> (tempfile::TempDir, Arc<Workspace>) {
        let dir = tempfile::tempdir().expect("tmp");
        let ws = Workspace::open(dir.path()).expect("open");
        (dir, ws)
    }

    #[test]
    fn only_one_owner_at_a_time() {
        let (_d, ws) = ws();
        let a = AgentId::new("a");
        let b = AgentId::new("b");
        ws.acquire(&a).expect("a owns");
        assert!(matches!(
            ws.acquire(&b),
            Err(WorkspaceError::AlreadyOwned { .. })
        ));
        ws.revoke().expect("revoke");
        ws.acquire(&b).expect("b owns");
    }

    #[test]
    fn revoked_lease_cannot_write() {
        let (_d, ws) = ws();
        let a = AgentId::new("a");
        let writer = ws.writer(ws.acquire(&a).expect("lease"));
        writer.write("src/x.txt", b"one").expect("write");
        ws.revoke().expect("revoke");
        assert!(matches!(
            writer.write("src/x.txt", b"two"),
            Err(WorkspaceError::StaleLease { .. })
        ));
        assert_eq!(
            ws.read_to_string("src/x.txt").expect("read").as_deref(),
            Some("one")
        );
        let log = ws.write_log().expect("log");
        assert_eq!(log.iter().filter(|r| r.accepted).count(), 1);
        assert_eq!(log.iter().filter(|r| !r.accepted).count(), 1);
    }

    #[test]
    fn reacquired_workspace_still_fences_old_writer() {
        let (_d, ws) = ws();
        let a = AgentId::new("a");
        let old = ws.writer(ws.acquire(&a).expect("lease"));
        ws.revoke().expect("revoke");
        // Same agent comes back with a new lease: the old handle stays dead.
        let _new = ws.writer(ws.acquire(&a).expect("lease"));
        assert!(old.write("f", b"x").is_err());
    }

    #[test]
    fn quarantine_blocks_acquire_until_cleared() {
        let (_d, ws) = ws();
        ws.quarantine("agent may still be running")
            .expect("quarantine");
        assert!(matches!(
            ws.acquire(&"a".into()),
            Err(WorkspaceError::Quarantined { .. })
        ));
        ws.clear_quarantine().expect("clear");
        ws.acquire(&"a".into()).expect("acquire after clearing");
    }

    #[test]
    fn rejects_paths_outside_workspace() {
        let (_d, ws) = ws();
        for bad in ["", "/etc/passwd", "../x", "a/../../x", "./a"] {
            assert!(ws.resolve(bad).is_err(), "{bad} should be rejected");
        }
        assert!(ws.resolve("a/b/c.txt").is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_escape() {
        let (dir, ws) = ws();
        let outside = tempfile::tempdir().expect("outside");
        std::os::unix::fs::symlink(outside.path(), dir.path().join("link")).expect("symlink");
        assert!(ws.resolve("link/file.txt").is_err());
    }
}
