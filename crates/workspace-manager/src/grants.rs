//! Filesystem checks for user grants (ADR 0008).
//!
//! Every native action Continuum takes for general desktop work resolves
//! the path it's about to touch with these functions, at the moment it
//! touches it, against the grants as they are *then*. A revoked grant
//! therefore stops new access immediately.

use continuum_core::grant::{covering, Grant, Need};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

/// Why a path was refused.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum AccessError {
    #[error("{0} doesn't exist")]
    Missing(String),
    #[error("Continuum doesn't have permission to {need} {path}")]
    NotGranted { path: String, need: &'static str },
    #[error("{0} has other hard links, so Continuum can't tell which folder it really belongs to")]
    HardLinked(String),
    #[error("{0} is not a regular file")]
    NotAFile(String),
    #[error("{0} is not a valid file name")]
    BadName(String),
}

fn display(path: &Path) -> String {
    path.display().to_string()
}

/// Resolves an existing path (following symlinks) and checks that an active
/// grant allows `need` on the real location. Regular files with more than
/// one hard link are refused: their content may also live outside the grant.
pub fn resolve_existing(grants: &[Grant], path: &Path, need: Need) -> Result<PathBuf, AccessError> {
    let real = path
        .canonicalize()
        .map_err(|_| AccessError::Missing(display(path)))?;
    if covering(grants, &real, need).is_none() {
        return Err(AccessError::NotGranted {
            path: display(&real),
            need: need.label(),
        });
    }
    let meta = fs::metadata(&real).map_err(|_| AccessError::Missing(display(&real)))?;
    if meta.is_file() && hard_link_count(&meta) > 1 {
        return Err(AccessError::HardLinked(display(&real)));
    }
    Ok(real)
}

/// Resolves a destination that may not exist yet: its parent must exist and
/// be covered by a grant allowing `need` (normally [`Need::Modify`]), and the
/// final name must be a plain file name.
pub fn resolve_destination(
    grants: &[Grant],
    path: &Path,
    need: Need,
) -> Result<PathBuf, AccessError> {
    let name = path
        .file_name()
        .ok_or_else(|| AccessError::BadName(display(path)))?;
    if Path::new(name).components().count() != 1
        || matches!(
            Path::new(name).components().next(),
            Some(Component::ParentDir | Component::CurDir)
        )
    {
        return Err(AccessError::BadName(display(path)));
    }
    let parent = path
        .parent()
        .ok_or_else(|| AccessError::BadName(display(path)))?;
    let parent = parent
        .canonicalize()
        .map_err(|_| AccessError::Missing(display(parent)))?;
    let real = parent.join(name);
    // If something is already there (possibly a symlink), the real target
    // must be covered too.
    if fs::symlink_metadata(&real).is_ok() {
        return resolve_existing(grants, &real, need);
    }
    if covering(grants, &real, need).is_none() {
        return Err(AccessError::NotGranted {
            path: display(&real),
            need: need.label(),
        });
    }
    Ok(real)
}

#[cfg(unix)]
fn hard_link_count(meta: &fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    meta.nlink()
}

#[cfg(not(unix))]
fn hard_link_count(_meta: &fs::Metadata) -> u64 {
    1
}

/// Regular files under `root` (not following symlinks) that have more than
/// one hard link. Codex's sandbox is path-based, so these are denied to it
/// individually. Stops after `limit` entries have been visited; the second
/// value says whether the walk was complete.
pub fn hard_linked_files(root: &Path, limit: usize) -> io::Result<(Vec<PathBuf>, bool)> {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    let mut visited = 0usize;
    let meta = fs::symlink_metadata(root)?;
    if meta.is_file() {
        if hard_link_count(&meta) > 1 {
            found.push(root.to_path_buf());
        }
        return Ok((found, true));
    }
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            visited += 1;
            if visited > limit {
                return Ok((found, false));
            }
            let meta = fs::symlink_metadata(entry.path())?;
            if meta.is_dir() {
                stack.push(entry.path());
            } else if meta.is_file() && hard_link_count(&meta) > 1 {
                found.push(entry.path());
            }
        }
    }
    Ok((found, true))
}

/// Lists the regular files directly or recursively under a granted folder
/// (or the file itself), skipping symlinks and hidden entries.
pub fn list_files(root: &Path, limit: usize) -> io::Result<Vec<PathBuf>> {
    let meta = fs::symlink_metadata(root)?;
    if meta.is_file() {
        return Ok(vec![root.to_path_buf()]);
    }
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let mut entries: Vec<_> = fs::read_dir(&dir)?.filter_map(Result::ok).collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let meta = fs::symlink_metadata(entry.path())?;
            if meta.is_dir() {
                stack.push(entry.path());
            } else if meta.is_file() {
                out.push(entry.path());
                if out.len() >= limit {
                    return Ok(out);
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use continuum_core::grant::{Access, GrantKind};

    fn folder(path: &Path, access: Access) -> Grant {
        Grant {
            id: 1,
            path: path.canonicalize().unwrap(),
            kind: GrantKind::Folder,
            access,
            created_at: 0,
            revoked_at: None,
        }
    }

    const READ: Access = Access {
        read: true,
        send: false,
        modify: false,
    };
    const ALL: Access = Access {
        read: true,
        send: true,
        modify: true,
    };

    #[test]
    fn symlinks_out_of_a_grant_are_refused_by_their_real_location() {
        let dir = tempfile::tempdir().unwrap();
        let granted = dir.path().join("granted");
        let outside = dir.path().join("outside");
        fs::create_dir_all(&granted).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("secret.txt"), "s").unwrap();
        fs::write(granted.join("ok.txt"), "o").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside.join("secret.txt"), granted.join("link")).unwrap();
            std::os::unix::fs::symlink(&outside, granted.join("dirlink")).unwrap();
        }
        let grants = [folder(&granted, READ)];
        assert!(resolve_existing(&grants, &granted.join("ok.txt"), Need::Read).is_ok());
        assert!(matches!(
            resolve_existing(&grants, &granted.join("link"), Need::Read),
            Err(AccessError::NotGranted { .. })
        ));
        assert!(matches!(
            resolve_existing(&grants, &granted.join("dirlink/secret.txt"), Need::Read),
            Err(AccessError::NotGranted { .. })
        ));
        assert!(matches!(
            resolve_existing(&grants, &granted.join("../outside/secret.txt"), Need::Read),
            Err(AccessError::NotGranted { .. })
        ));
        // Read access isn't send or modify access.
        assert!(resolve_existing(&grants, &granted.join("ok.txt"), Need::Send).is_err());
        assert!(resolve_destination(&grants, &granted.join("new.txt"), Need::Modify).is_err());
    }

    #[test]
    fn hard_linked_files_are_refused_and_found() {
        let dir = tempfile::tempdir().unwrap();
        let granted = dir.path().join("granted");
        fs::create_dir_all(granted.join("sub")).unwrap();
        fs::write(dir.path().join("outside.txt"), "s").unwrap();
        fs::hard_link(
            dir.path().join("outside.txt"),
            granted.join("sub/linked.txt"),
        )
        .unwrap();
        fs::write(granted.join("plain.txt"), "p").unwrap();
        let grants = [folder(&granted, ALL)];
        assert!(matches!(
            resolve_existing(&grants, &granted.join("sub/linked.txt"), Need::Send),
            Err(AccessError::HardLinked(_))
        ));
        let (found, complete) = hard_linked_files(&granted, 1000).unwrap();
        assert!(complete);
        assert_eq!(found, vec![granted.join("sub/linked.txt")]);
    }

    #[test]
    fn destinations_must_be_plain_names_inside_a_modifiable_grant() {
        let dir = tempfile::tempdir().unwrap();
        let granted = dir.path().join("out");
        fs::create_dir_all(&granted).unwrap();
        let grants = [folder(&granted, ALL)];
        let ok = resolve_destination(&grants, &granted.join("index.md"), Need::Modify).unwrap();
        assert_eq!(ok, granted.canonicalize().unwrap().join("index.md"));
        assert!(resolve_destination(&grants, &dir.path().join("escape.md"), Need::Modify).is_err());
        assert!(resolve_destination(&grants, &granted.join(".."), Need::Modify).is_err());
        let mut revoked = grants[0].clone();
        revoked.revoked_at = Some(1);
        assert!(resolve_destination(&[revoked], &granted.join("index.md"), Need::Modify).is_err());
    }
}
