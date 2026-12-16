//! Projects and project memory.
//!
//! Memory is the local, provider-independent knowledge of a project:
//! imported chats, summaries of finished tasks, changes made outside
//! Continuum and user notes. It is searchable with SQLite FTS5 so the most
//! relevant entries can be handed to whichever agent works next.

use crate::{Result, Store, StoreError, TaskRecord};
use continuum_core::{generate_id, Millis, ProjectId};
use rusqlite::{params, OptionalExtension};
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct ProjectRecord {
    pub id: ProjectId,
    pub name: String,
    pub root: PathBuf,
    pub settings: Value,
    pub created_at: Millis,
}

/// A memory entry to create.
#[derive(Clone, Debug)]
pub struct NewMemory {
    pub kind: String,
    pub title: String,
    pub body: String,
    pub source: String,
    pub shared: bool,
}

/// Why an atomic project-with-memories creation failed.
#[derive(Debug)]
pub enum ImportFailure<E> {
    Store(crate::StoreError),
    Entry(E),
}

#[derive(Clone, Debug)]
pub struct MemoryRecord {
    pub id: i64,
    pub project_id: ProjectId,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub source: String,
    pub at: Millis,
    /// Whether this entry may be included in context sent to agents.
    pub shared: bool,
}

fn memory_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<MemoryRecord> {
    Ok(MemoryRecord {
        id: r.get(0)?,
        project_id: ProjectId::new(r.get::<_, String>(1)?),
        kind: r.get(2)?,
        title: r.get(3)?,
        body: r.get(4)?,
        source: r.get(5)?,
        at: r.get(6)?,
        shared: r.get(7)?,
    })
}

/// Turns free text into a safe FTS5 query: quoted words of 3+ characters,
/// OR-ed together. Nothing the user types can inject FTS syntax.
pub(crate) fn fts_query(text: &str) -> Option<String> {
    let mut words: Vec<String> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3)
        .map(|w| format!("\"{}\"", w.to_lowercase()))
        .collect();
    words.sort();
    words.dedup();
    words.truncate(24);
    (!words.is_empty()).then(|| words.join(" OR "))
}

impl Store {
    pub fn create_named_project(&self, root: &Path, name: &str) -> Result<ProjectId> {
        let id = ProjectId::new(generate_id("proj"));
        self.conn()?.execute(
            "INSERT INTO projects (id, root, created_at, name) VALUES (?1, ?2, ?3, ?4)",
            params![id.as_str(), root.to_string_lossy(), self.now(), name],
        )?;
        Ok(id)
    }

    /// Creates a project together with its initial memory in **one
    /// transaction**. If any entry fails (including errors produced while the
    /// entries are being built), nothing is written: no project, no memory.
    /// Used by chat import so a failed import never leaves partial records.
    pub fn create_project_with_memories<E>(
        &self,
        root: &Path,
        name: &str,
        entries: impl IntoIterator<Item = std::result::Result<NewMemory, E>>,
    ) -> std::result::Result<ProjectId, ImportFailure<E>> {
        let id = ProjectId::new(generate_id("proj"));
        let now = self.now();
        let mut conn = self.conn().map_err(ImportFailure::Store)?;
        let tx = conn
            .transaction()
            .map_err(|e| ImportFailure::Store(e.into()))?;
        tx.execute(
            "INSERT INTO projects (id, root, created_at, name) VALUES (?1, ?2, ?3, ?4)",
            params![id.as_str(), root.to_string_lossy(), now, name],
        )
        .map_err(|e| ImportFailure::Store(e.into()))?;
        for entry in entries {
            let entry = entry.map_err(ImportFailure::Entry)?;
            let title = continuum_core::redact::redact_text(&entry.title);
            let body = continuum_core::redact::redact_text(&entry.body);
            tx.execute(
                "INSERT INTO memory (project_id, kind, title, body, source, at, shared) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![id.as_str(), entry.kind, title.as_ref(), body.as_ref(), entry.source, now, entry.shared],
            )
            .map_err(|e| ImportFailure::Store(e.into()))?;
        }
        // Dropping `tx` without commit (on any `?` above) rolls everything back.
        tx.commit().map_err(|e| ImportFailure::Store(e.into()))?;
        Ok(id)
    }

    pub fn project(&self, id: &ProjectId) -> Result<ProjectRecord> {
        self.conn()?
            .query_row(
                "SELECT id, name, root, settings_json, created_at FROM projects WHERE id = ?1",
                params![id.as_str()],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, i64>(4)?,
                    ))
                },
            )
            .optional()?
            .map(|(id, name, root, settings, created_at)| {
                Ok(ProjectRecord {
                    id: ProjectId::new(id),
                    name,
                    root: PathBuf::from(root),
                    settings: serde_json::from_str(&settings)?,
                    created_at,
                })
            })
            .unwrap_or_else(|| Err(StoreError::ProjectNotFound(id.clone())))
    }

    pub fn list_projects(&self) -> Result<Vec<ProjectRecord>> {
        let ids: Vec<String> = {
            let conn = self.conn()?;
            let mut stmt = conn.prepare("SELECT id FROM projects ORDER BY created_at DESC")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        ids.into_iter()
            .map(|id| self.project(&ProjectId::new(id)))
            .collect()
    }

    pub fn set_project_settings(&self, id: &ProjectId, settings: &Value) -> Result<()> {
        self.conn()?.execute(
            "UPDATE projects SET settings_json = ?1 WHERE id = ?2",
            params![serde_json::to_string(settings)?, id.as_str()],
        )?;
        Ok(())
    }

    pub fn set_project_snapshot(&self, id: &ProjectId, snapshot: &Value) -> Result<()> {
        self.conn()?.execute(
            "UPDATE projects SET snapshot_json = ?1 WHERE id = ?2",
            params![serde_json::to_string(snapshot)?, id.as_str()],
        )?;
        Ok(())
    }

    pub fn project_snapshot(&self, id: &ProjectId) -> Result<Option<Value>> {
        let raw: Option<Option<String>> = self
            .conn()?
            .query_row(
                "SELECT snapshot_json FROM projects WHERE id = ?1",
                params![id.as_str()],
                |r| r.get(0),
            )
            .optional()?;
        match raw.flatten() {
            Some(s) => Ok(Some(serde_json::from_str(&s)?)),
            None => Ok(None),
        }
    }

    /// Project tasks changed at or after `since`, in every project.
    pub fn tasks_updated_since(&self, since: Millis) -> Result<Vec<TaskRecord>> {
        let ids: Vec<String> = {
            let conn = self.conn()?;
            let mut stmt = conn.prepare(
                "SELECT id FROM tasks WHERE updated_at >= ?1 ORDER BY created_at, rowid",
            )?;
            let rows = stmt.query_map(params![since], |r| r.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        ids.into_iter()
            .map(|id| self.task(&continuum_core::TaskId::new(id)))
            .collect()
    }

    pub fn tasks_for_project(&self, project: &ProjectId) -> Result<Vec<TaskRecord>> {
        let ids: Vec<String> = {
            let conn = self.conn()?;
            let mut stmt = conn
                .prepare("SELECT id FROM tasks WHERE project_id = ?1 ORDER BY created_at, rowid")?;
            let rows = stmt.query_map(params![project.as_str()], |r| r.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        ids.into_iter()
            .map(|id| self.task(&continuum_core::TaskId::new(id)))
            .collect()
    }

    // ---------------------------------------------------------------- memory

    pub fn add_memory(
        &self,
        project: &ProjectId,
        kind: &str,
        title: &str,
        body: &str,
        source: &str,
    ) -> Result<i64> {
        self.add_memory_with_sharing(project, kind, title, body, source, true)
    }

    pub fn add_memory_with_sharing(
        &self,
        project: &ProjectId,
        kind: &str,
        title: &str,
        body: &str,
        source: &str,
        shared: bool,
    ) -> Result<i64> {
        let title = continuum_core::redact::redact_text(title);
        let body = continuum_core::redact::redact_text(body);
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO memory (project_id, kind, title, body, source, at, shared) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![project.as_str(), kind, title.as_ref(), body.as_ref(), source, self.now(), shared],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn memory(&self, project: &ProjectId) -> Result<Vec<MemoryRecord>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, project_id, kind, title, body, source, at, shared FROM memory
             WHERE project_id = ?1 ORDER BY id DESC",
        )?;
        let rows = stmt.query_map(params![project.as_str()], memory_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Most relevant entries for `query` (BM25 ranking), newest first when
    /// the query has no usable words.
    pub fn search_memory(
        &self,
        project: &ProjectId,
        query: &str,
        limit: usize,
    ) -> Result<Vec<MemoryRecord>> {
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let Some(fts) = fts_query(query) else {
            let mut all = self.memory(project)?;
            all.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
            return Ok(all);
        };
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT m.id, m.project_id, m.kind, m.title, m.body, m.source, m.at, m.shared
             FROM memory_fts f JOIN memory m ON m.id = f.rowid
             WHERE memory_fts MATCH ?1 AND m.project_id = ?2
             ORDER BY bm25(memory_fts) LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![fts, project.as_str(), limit], memory_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Like [`Store::search_memory`] but only entries the user allows agents to see.
    pub fn search_shared_memory(
        &self,
        project: &ProjectId,
        query: &str,
        limit: usize,
    ) -> Result<Vec<MemoryRecord>> {
        let mut hits = self.search_memory(project, query, limit.saturating_mul(3))?;
        hits.retain(|m| m.shared);
        hits.truncate(limit);
        Ok(hits)
    }

    pub fn set_memory_shared(&self, project: &ProjectId, id: i64, shared: bool) -> Result<bool> {
        let changed = self.conn()?.execute(
            "UPDATE memory SET shared = ?1 WHERE id = ?2 AND project_id = ?3",
            params![shared, id, project.as_str()],
        )?;
        Ok(changed == 1)
    }

    pub fn delete_memory(&self, project: &ProjectId, id: i64) -> Result<bool> {
        let changed = self.conn()?.execute(
            "DELETE FROM memory WHERE id = ?1 AND project_id = ?2",
            params![id, project.as_str()],
        )?;
        Ok(changed == 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use continuum_core::ManualClock;
    use std::sync::Arc;

    #[test]
    fn memory_search_ranks_relevant_entries() {
        let s = Store::open_in_memory(Arc::new(ManualClock::new(1))).expect("store");
        let p = s
            .create_named_project(Path::new("/tmp/p"), "Shop")
            .expect("project");
        let other = s
            .create_named_project(Path::new("/tmp/o"), "Other")
            .expect("project");
        s.add_memory(
            &p,
            "imported_chat",
            "Payments design",
            "We chose Stripe checkout for payments.",
            "chatgpt",
        )
        .expect("add");
        s.add_memory(
            &p,
            "task_summary",
            "Navbar",
            "Built the navigation bar.",
            "codex",
        )
        .expect("add");
        s.add_memory(
            &other,
            "note",
            "Payments",
            "Unrelated project payments.",
            "user",
        )
        .expect("add");

        let hits = s
            .search_memory(&p, "how do payments work?", 5)
            .expect("search");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Payments design");
        // Characters that are FTS syntax are neutralized.
        assert!(s.search_memory(&p, "\"); DROP TABLE memory; --", 5).is_ok());
        assert_eq!(s.search_memory(&p, "?", 5).expect("fallback").len(), 2);

        let id = hits[0].id;
        assert!(s.set_memory_shared(&p, id, false).expect("unshare"));
        assert!(s
            .search_shared_memory(&p, "payments", 5)
            .expect("shared")
            .is_empty());
        assert!(!s
            .set_memory_shared(&other, id, true)
            .expect("other project"));
        assert!(s.delete_memory(&p, id).expect("delete"));
        assert!(s
            .search_memory(&p, "payments", 5)
            .expect("search")
            .is_empty());
    }

    #[test]
    fn project_with_memories_is_all_or_nothing() {
        let s = Store::open_in_memory(Arc::new(ManualClock::new(1))).expect("store");
        let entry = |t: &str| -> std::result::Result<NewMemory, String> {
            Ok(NewMemory {
                kind: "imported_chat".into(),
                title: t.into(),
                body: "body".into(),
                source: "test".into(),
                shared: false,
            })
        };
        let ok = s
            .create_project_with_memories(
                Path::new("/tmp/a"),
                "A",
                vec![entry("one"), entry("two")],
            )
            .expect("created");
        assert_eq!(s.memory(&ok).expect("memory").len(), 2);
        assert!(s.memory(&ok).expect("memory").iter().all(|m| !m.shared));

        let failed = s.create_project_with_memories(
            Path::new("/tmp/b"),
            "B",
            vec![
                entry("one"),
                Err("conversion failed".to_owned()),
                entry("three"),
            ],
        );
        assert!(matches!(failed, Err(ImportFailure::Entry(_))));
        assert_eq!(
            s.list_projects().expect("list").len(),
            1,
            "no partial project was left behind"
        );
        let rows: i64 = s
            .conn()
            .expect("conn")
            .query_row("SELECT COUNT(*) FROM memory", [], |r| r.get(0))
            .expect("count");
        assert_eq!(rows, 2, "no partial memory was left behind");
    }

    #[test]
    fn projects_have_names_settings_and_snapshots() {
        let s = Store::open_in_memory(Arc::new(ManualClock::new(1))).expect("store");
        let p = s
            .create_named_project(Path::new("/tmp/p"), "Shop")
            .expect("project");
        s.set_project_settings(&p, &serde_json::json!({ "agent": "codex" }))
            .expect("settings");
        s.set_project_snapshot(&p, &serde_json::json!({ "files": {} }))
            .expect("snapshot");
        let rec = s.project(&p).expect("project");
        assert_eq!(rec.name, "Shop");
        assert_eq!(rec.settings["agent"], "codex");
        assert!(s.project_snapshot(&p).expect("snap").is_some());
        assert_eq!(s.list_projects().expect("list").len(), 1);
    }
}
