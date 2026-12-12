//! User-granted access for general desktop work (ADR 0008).
//!
//! A grant names one file or folder and says separately whether Continuum
//! may **read** it, **send** its contents to the selected provider, and
//! **modify** it (save into it or reorganize it). Paths are stored
//! canonical (symlinks resolved), and every check compares canonical paths,
//! so a symlink inside a grant can't reach outside it. The filesystem side of
//! the checks lives in `continuum-workspace::grants`.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GrantKind {
    File,
    Folder,
}

/// The three separate permissions of a grant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Access {
    /// Continuum may read it (to list it, extract text, or open it in an app).
    pub read: bool,
    /// Its contents may be given to the selected provider.
    pub send: bool,
    /// Continuum may save files into it or move files within it.
    pub modify: bool,
}

impl Access {
    /// Sending or modifying something implies being able to read it.
    pub fn normalized(self) -> Self {
        Self {
            read: self.read || self.send || self.modify,
            ..self
        }
    }
}

/// What an operation needs from a grant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    Read,
    Send,
    Modify,
}

impl Need {
    pub fn label(self) -> &'static str {
        match self {
            Need::Read => "read",
            Need::Send => "send to the provider",
            Need::Modify => "change",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    pub id: i64,
    /// Canonical path.
    pub path: PathBuf,
    pub kind: GrantKind,
    pub access: Access,
    pub created_at: i64,
    pub revoked_at: Option<i64>,
}

impl Grant {
    pub fn active(&self) -> bool {
        self.revoked_at.is_none()
    }

    pub fn allows(&self, need: Need) -> bool {
        self.active()
            && match need {
                Need::Read => self.access.read,
                Need::Send => self.access.send,
                Need::Modify => self.access.modify,
            }
    }

    /// Whether the canonical path `candidate` is this grant's file, or lies
    /// inside this grant's folder. Pure path logic: `candidate` must already
    /// be canonical.
    pub fn covers(&self, candidate: &Path) -> bool {
        match self.kind {
            GrantKind::File => candidate == self.path,
            GrantKind::Folder => candidate.starts_with(&self.path),
        }
    }
}

/// The first active grant that covers `candidate` (canonical) for `need`.
pub fn covering<'a>(grants: &'a [Grant], candidate: &Path, need: Need) -> Option<&'a Grant> {
    grants
        .iter()
        .find(|g| g.allows(need) && g.covers(candidate))
}

/// An app the user allowed Continuum to open documents in. Opening a
/// document is the only control this grants; operating the app's interface
/// is not implemented.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppGrant {
    pub id: i64,
    /// Path of the `.app` bundle.
    pub path: PathBuf,
    pub name: String,
    pub created_at: i64,
    pub revoked_at: Option<i64>,
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn grant(path: &str, kind: GrantKind, access: Access) -> Grant {
        Grant {
            id: 1,
            path: path.into(),
            kind,
            access,
            created_at: 0,
            revoked_at: None,
        }
    }

    const ALL: Access = Access {
        read: true,
        send: true,
        modify: true,
    };

    #[test]
    fn folders_cover_descendants_and_files_only_themselves() {
        let folder = grant("/u/reports", GrantKind::Folder, ALL);
        assert!(folder.covers(Path::new("/u/reports")));
        assert!(folder.covers(Path::new("/u/reports/q1/a.txt")));
        // A sibling with a shared name prefix is not inside.
        assert!(!folder.covers(Path::new("/u/reports-old/a.txt")));
        assert!(!folder.covers(Path::new("/u/a.txt")));
        let file = grant("/u/a.txt", GrantKind::File, ALL);
        assert!(file.covers(Path::new("/u/a.txt")));
        assert!(!file.covers(Path::new("/u/b.txt")));
    }

    #[test]
    fn the_three_permissions_are_separate_and_revocation_removes_all() {
        let read_only = Access {
            read: true,
            ..Access::default()
        };
        let mut g = grant("/u/docs", GrantKind::Folder, read_only);
        assert!(g.allows(Need::Read));
        assert!(!g.allows(Need::Send));
        assert!(!g.allows(Need::Modify));
        g.access.send = true;
        assert!(g.allows(Need::Send));
        g.revoked_at = Some(5);
        assert!(!g.allows(Need::Read));
        assert!(covering(&[g], Path::new("/u/docs/x"), Need::Read).is_none());
    }

    #[test]
    fn sending_or_modifying_implies_reading() {
        let a = Access {
            read: false,
            send: true,
            modify: false,
        }
        .normalized();
        assert!(a.read);
    }
}
