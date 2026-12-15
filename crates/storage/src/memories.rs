//! The universal memory: short notes every agent gets and every agent can
//! add to, either everywhere (`global`) or about one project.
//!
//! Notes are redacted before they're stored, near-duplicates are merged
//! (the note is "seen" again instead of stored twice), and the store is
//! capped: past [`MAX_MEMORIES`], the least useful unpinned notes go first.
//! See `continuum_core::memory` for how notes are found in messages and put
//! in prompts.

use crate::projects::fts_query;
use crate::{Result, Store};
use continuum_core::memory::{similarity, KINDS, MAX_NOTE_CHARS, SAME_NOTE};
use continuum_core::Millis;
use rusqlite::{params, OptionalExtension, Row};
use serde::Serialize;

/// The most notes kept.
pub const MAX_MEMORIES: usize = 5_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MemoryEntry {
    pub id: i64,
    /// `global`, or a project id.
    pub scope: String,
    pub kind: String,
    pub text: String,
    /// Who added it: `you`, or the agent and screen.
    pub source: String,
    pub pinned: bool,
    /// How often it went into a prompt.
    pub uses: i64,
    /// How often it was learned (merged duplicates count here).
    pub seen: i64,
    pub created_at: Millis,
    pub updated_at: Millis,
    pub last_used_at: Option<Millis>,
}

/// What [`Store::remember`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Remembered {
    pub id: i64,
    /// True when an existing, near-identical note was updated instead.
    pub merged: bool,
}

/// A filter for listing notes.
#[derive(Clone, Copy, Debug, Default)]
pub struct MemoryQuery<'a> {
    /// Words to search for.
    pub text: Option<&'a str>,
    /// Only this scope (`global` or a project id).
    pub scope: Option<&'a str>,
    pub limit: usize,
}

const COLUMNS: &str =
    "id, scope, kind, text, source, pinned, uses, seen, created_at, updated_at, last_used_at";

fn entry_from_row(row: &Row<'_>) -> rusqlite::Result<MemoryEntry> {
    Ok(MemoryEntry {
        id: row.get(0)?,
        scope: row.get(1)?,
        kind: row.get(2)?,
        text: row.get(3)?,
        source: row.get(4)?,
        pinned: row.get(5)?,
        uses: row.get(6)?,
        seen: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
        last_used_at: row.get(10)?,
    })
}

/// A note's text as stored: secrets redacted, whitespace collapsed, at most
/// [`MAX_NOTE_CHARS`].
fn clean(text: &str) -> String {
    let redacted = continuum_core::redact::redact_text(text);
    let t: String = redacted.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > MAX_NOTE_CHARS {
        let cut: String = t.chars().take(MAX_NOTE_CHARS - 1).collect();
        format!("{}…", cut.trim_end())
    } else {
        t
    }
}

fn kind_or_fact(kind: &str) -> &str {
    if KINDS.contains(&kind) {
        kind
    } else {
        "fact"
    }
}

impl Store {
    fn memories_where(
        &self,
        sql_where: &str,
        args: &[&dyn rusqlite::ToSql],
    ) -> Result<Vec<MemoryEntry>> {
        let conn = self.conn()?;
        let mut stmt =
            conn.prepare(&format!("SELECT {COLUMNS} FROM memories WHERE {sql_where}"))?;
        let rows = stmt.query_map(args, entry_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Notes in `scopes` matching `query` (best match first).
    fn search_scopes(
        &self,
        query: &str,
        scopes: &[&str],
        limit: usize,
    ) -> Result<Vec<MemoryEntry>> {
        let Some(fts) = fts_query(query) else {
            return Ok(Vec::new());
        };
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let conn = self.conn()?;
        let mut stmt = conn.prepare(&format!(
            "SELECT {} FROM memories_fts f JOIN memories m ON m.id = f.rowid
             WHERE memories_fts MATCH ?1 AND m.scope IN (?2, ?3)
             ORDER BY bm25(memories_fts) LIMIT ?4",
            COLUMNS
                .split(", ")
                .map(|c| format!("m.{c}"))
                .collect::<Vec<_>>()
                .join(", ")
        ))?;
        let second = scopes.get(1).copied().unwrap_or(scopes[0]);
        let rows = stmt.query_map(params![fts, scopes[0], second, limit], entry_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Adds a note, or updates a near-identical one in the same scope.
    pub fn remember(
        &self,
        scope: &str,
        kind: &str,
        text: &str,
        source: &str,
    ) -> Result<Remembered> {
        let text = clean(text);
        let kind = kind_or_fact(kind);
        let now = self.now();
        if let Some(same) = self
            .search_scopes(&text, &[scope], 20)?
            .into_iter()
            .filter(|m| m.scope == scope)
            .find(|m| similarity(&m.text, &text) >= SAME_NOTE)
        {
            // Keep the fuller wording, and a specific kind over "fact".
            let text = if text.chars().count() > same.text.chars().count() {
                text
            } else {
                same.text.clone()
            };
            let kind = if same.kind == "fact" || same.kind == "summary" {
                kind.to_owned()
            } else {
                same.kind.clone()
            };
            self.conn()?.execute(
                "UPDATE memories SET text = ?2, kind = ?3, seen = seen + 1, updated_at = ?4 WHERE id = ?1",
                params![same.id, text, kind, now],
            )?;
            return Ok(Remembered {
                id: same.id,
                merged: true,
            });
        }
        let id = {
            let conn = self.conn()?;
            conn.execute(
                "INSERT INTO memories (scope, kind, text, source, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                params![scope, kind, text, source, now],
            )?;
            conn.last_insert_rowid()
        };
        self.prune_memories()?;
        Ok(Remembered { id, merged: false })
    }

    /// Keeps at most [`MAX_MEMORIES`]: unpinned run summaries go first, then
    /// the notes used least and touched longest ago.
    fn prune_memories(&self) -> Result<()> {
        let conn = self.conn()?;
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM memories", [], |r| r.get(0))?;
        let excess = count - i64::try_from(MAX_MEMORIES).unwrap_or(i64::MAX);
        if excess > 0 {
            conn.execute(
                "DELETE FROM memories WHERE id IN (
                    SELECT id FROM memories WHERE pinned = 0
                    ORDER BY (kind = 'summary') DESC, uses ASC, updated_at ASC LIMIT ?1)",
                params![excess],
            )?;
        }
        Ok(())
    }

    /// The notes for a run on `query`, best first: pinned notes, then the
    /// best matches, then the latest preferences and the project's latest
    /// decisions and lessons. Counts each as used.
    pub fn recall(
        &self,
        query: &str,
        project: Option<&str>,
        limit: usize,
    ) -> Result<Vec<MemoryEntry>> {
        let scopes: Vec<&str> = match project {
            Some(p) => vec!["global", p],
            None => vec!["global"],
        };
        let in_scope = |m: &MemoryEntry| scopes.contains(&m.scope.as_str());
        let mut out: Vec<MemoryEntry> = Vec::new();
        let push = |list: Vec<MemoryEntry>, out: &mut Vec<MemoryEntry>| {
            for m in list {
                if out.len() < limit && in_scope(&m) && !out.iter().any(|x| x.id == m.id) {
                    out.push(m);
                }
            }
        };
        let second = scopes.get(1).copied().unwrap_or("global");
        push(
            self.memories_where(
                "pinned = 1 AND scope IN (?1, ?2) ORDER BY updated_at DESC LIMIT 8",
                &[&"global", &second],
            )?,
            &mut out,
        );
        push(self.search_scopes(query, &scopes, limit * 2)?, &mut out);
        push(
            self.memories_where(
                "kind = 'preference' AND scope = 'global' ORDER BY updated_at DESC LIMIT 3",
                &[],
            )?,
            &mut out,
        );
        if let Some(p) = project {
            push(
                self.memories_where(
                    "kind IN ('decision', 'lesson') AND scope = ?1 ORDER BY updated_at DESC LIMIT 3",
                    &[&p],
                )?,
                &mut out,
            );
        }
        let now = self.now();
        {
            let conn = self.conn()?;
            for m in &out {
                conn.execute(
                    "UPDATE memories SET uses = uses + 1, last_used_at = ?2 WHERE id = ?1",
                    params![m.id, now],
                )?;
            }
        }
        Ok(out)
    }

    /// Notes for the MEMORY drawer: pinned first, then the latest.
    pub fn memories(&self, q: MemoryQuery<'_>) -> Result<Vec<MemoryEntry>> {
        let limit = if q.limit == 0 { 200 } else { q.limit };
        let mut list = match q.text.and_then(fts_query) {
            Some(_) => {
                let conn_scopes: Vec<&str> = match q.scope {
                    Some(s) => vec![s],
                    None => Vec::new(),
                };
                if conn_scopes.is_empty() {
                    // Every scope: search, then keep the order by relevance.
                    let fts = q.text.and_then(fts_query).unwrap_or_default();
                    let conn = self.conn()?;
                    let mut stmt = conn.prepare(&format!(
                        "SELECT {} FROM memories_fts f JOIN memories m ON m.id = f.rowid
                         WHERE memories_fts MATCH ?1 ORDER BY bm25(memories_fts) LIMIT ?2",
                        COLUMNS
                            .split(", ")
                            .map(|c| format!("m.{c}"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ))?;
                    let rows = stmt.query_map(
                        params![fts, i64::try_from(limit).unwrap_or(i64::MAX)],
                        entry_from_row,
                    )?;
                    rows.collect::<rusqlite::Result<Vec<_>>>()?
                } else {
                    self.search_scopes(q.text.unwrap_or(""), &conn_scopes, limit)?
                }
            }
            None => {
                let limit = i64::try_from(limit).unwrap_or(i64::MAX);
                match q.scope {
                    Some(s) => self.memories_where(
                        "scope = ?1 ORDER BY pinned DESC, updated_at DESC LIMIT ?2",
                        &[&s, &limit],
                    )?,
                    None => self.memories_where(
                        "1 = 1 ORDER BY pinned DESC, updated_at DESC LIMIT ?1",
                        &[&limit],
                    )?,
                }
            }
        };
        list.sort_by_key(|m| std::cmp::Reverse(m.pinned));
        Ok(list)
    }

    pub fn memory_entry(&self, id: i64) -> Result<Option<MemoryEntry>> {
        Ok(self
            .conn()?
            .query_row(
                &format!("SELECT {COLUMNS} FROM memories WHERE id = ?1"),
                params![id],
                entry_from_row,
            )
            .optional()?)
    }

    /// Edits a note (the user's change; validated by the caller).
    pub fn update_memory_entry(
        &self,
        id: i64,
        kind: &str,
        text: &str,
        pinned: bool,
        scope: &str,
    ) -> Result<bool> {
        let n = self.conn()?.execute(
            "UPDATE memories SET kind = ?2, text = ?3, pinned = ?4, scope = ?5, updated_at = ?6 WHERE id = ?1",
            params![id, kind_or_fact(kind), clean(text), pinned, scope, self.now()],
        )?;
        Ok(n == 1)
    }

    pub fn delete_memory_entry(&self, id: i64) -> Result<bool> {
        let n = self
            .conn()?
            .execute("DELETE FROM memories WHERE id = ?1", params![id])?;
        Ok(n == 1)
    }

    /// How many notes apply everywhere, and how many to `project`.
    pub fn memory_counts(&self, project: Option<&str>) -> Result<(usize, usize)> {
        let conn = self.conn()?;
        let count = |scope: &str| -> Result<usize> {
            let n: i64 = conn.query_row(
                "SELECT COUNT(*) FROM memories WHERE scope = ?1",
                params![scope],
                |r| r.get(0),
            )?;
            Ok(usize::try_from(n).unwrap_or(0))
        };
        let global = count("global")?;
        let here = match project {
            Some(p) => count(p)?,
            None => 0,
        };
        Ok((global, here))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use crate::Store;
    use continuum_core::ManualClock;
    use std::sync::Arc;

    fn store() -> Store {
        Store::open_in_memory(Arc::new(ManualClock::new(1_000))).unwrap()
    }

    #[test]
    fn notes_are_stored_redacted_and_merged() {
        let s = store();
        let a = s
            .remember(
                "global",
                "preference",
                "The user wants warm brown colours",
                "codex · Frontend",
            )
            .unwrap();
        assert!(!a.merged);
        let b = s
            .remember(
                "global",
                "fact",
                "the user wants warm, brown colours!",
                "claude-code · UI",
            )
            .unwrap();
        assert_eq!(
            b,
            crate::Remembered {
                id: a.id,
                merged: true
            }
        );
        let m = s.memory_entry(a.id).unwrap().unwrap();
        assert_eq!(
            (m.kind.as_str(), m.seen),
            ("preference", 2),
            "the specific kind wins"
        );
        // The same words in another project are a different note.
        assert!(
            !s.remember("proj_1", "fact", "The user wants warm brown colours", "x")
                .unwrap()
                .merged
        );
        let secret = s
            .remember(
                "global",
                "fact",
                "Deploy token is sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789",
                "x",
            )
            .unwrap();
        assert!(!s
            .memory_entry(secret.id)
            .unwrap()
            .unwrap()
            .text
            .contains("abcdefghijklmnop"));
        assert_eq!(
            s.remember("global", "weird", "some fact about the build cache", "x")
                .map(|r| s.memory_entry(r.id).unwrap().unwrap().kind)
                .unwrap(),
            "fact"
        );
    }

    #[test]
    fn recall_puts_pinned_and_relevant_notes_first_and_counts_use() {
        let s = store();
        let pinned = s
            .remember(
                "global",
                "preference",
                "Always answer in British English",
                "you",
            )
            .unwrap()
            .id;
        s.update_memory_entry(
            pinned,
            "preference",
            "Always answer in British English",
            true,
            "global",
        )
        .unwrap();
        s.remember(
            "p1",
            "decision",
            "The site uses Three.js loaded from a local copy",
            "codex",
        )
        .unwrap();
        s.remember(
            "p2",
            "decision",
            "Three.js comes from a CDN in the other project",
            "codex",
        )
        .unwrap();
        s.remember(
            "global",
            "lesson",
            "npm ci fails offline; use the cached tarballs",
            "claude-code",
        )
        .unwrap();
        let notes = s
            .recall("add a Three.js scene with a coffee cup", Some("p1"), 5)
            .unwrap();
        let texts: Vec<&str> = notes.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(texts[0], "Always answer in British English");
        assert!(texts.contains(&"The site uses Three.js loaded from a local copy"));
        assert!(
            !texts.iter().any(|t| t.contains("other project")),
            "another project's notes stay there"
        );
        assert_eq!(s.memory_entry(pinned).unwrap().unwrap().uses, 1);
        // Outside a project only global notes come back.
        let notes = s.recall("Three.js", None, 5).unwrap();
        assert!(notes.iter().all(|m| m.scope == "global"));
    }

    #[test]
    fn listing_searching_editing_and_deleting() {
        let s = store();
        let id = s
            .remember(
                "global",
                "fact",
                "Invoices are numbered INV-YYYY-NNN",
                "you",
            )
            .unwrap()
            .id;
        s.remember("p1", "lesson", "The dev server needs port 5174", "codex")
            .unwrap();
        assert_eq!(s.memories(crate::MemoryQuery::default()).unwrap().len(), 2);
        let hits = s
            .memories(crate::MemoryQuery {
                text: Some("invoices"),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(hits.len(), 1);
        let p1 = s
            .memories(crate::MemoryQuery {
                scope: Some("p1"),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(p1.len(), 1);
        assert!(s
            .update_memory_entry(
                id,
                "decision",
                "Invoices are numbered INV-YYYY-NNNN",
                false,
                "p1"
            )
            .unwrap());
        let hits = s
            .memories(crate::MemoryQuery {
                text: Some("NNNN"),
                scope: Some("p1"),
                limit: 10,
            })
            .unwrap();
        assert_eq!(hits.len(), 1, "the search index follows edits");
        assert_eq!(s.memory_counts(Some("p1")).unwrap(), (0, 2));
        assert!(s.delete_memory_entry(id).unwrap());
        assert!(s
            .memories(crate::MemoryQuery {
                text: Some("invoices"),
                ..Default::default()
            })
            .unwrap()
            .is_empty());
    }
}
