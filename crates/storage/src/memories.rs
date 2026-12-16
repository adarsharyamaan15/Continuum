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
use continuum_core::memory::{similarity, KINDS, MAX_NOTE_CHARS, MAX_REFERENCE_CHARS, SAME_NOTE};
use continuum_core::tokens::{
    context_budget, relevance, select, Candidate, ChunkFeatures, ChunkKind, TokenModel,
};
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
/// [`MAX_NOTE_CHARS`] ([`MAX_REFERENCE_CHARS`] for imported references,
/// which keep their line breaks).
fn clean(text: &str, kind: &str) -> String {
    let redacted = continuum_core::redact::redact_text(text);
    let (t, max) = if kind == "reference" {
        let lines: Vec<String> = redacted
            .lines()
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect();
        (lines.join("\n").trim().to_owned(), MAX_REFERENCE_CHARS)
    } else {
        (
            redacted.split_whitespace().collect::<Vec<_>>().join(" "),
            MAX_NOTE_CHARS,
        )
    };
    if t.chars().count() > max {
        let cut: String = t.chars().take(max - 1).collect();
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
        let kind = kind_or_fact(kind);
        let text = clean(text, kind);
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

    /// The notes for a run on `query`, best first, counting each as used.
    pub fn recall(
        &self,
        query: &str,
        project: Option<&str>,
        limit: usize,
    ) -> Result<Vec<MemoryEntry>> {
        let out = self.recall_candidates(query, project, limit)?;
        self.touch_memories(&out.iter().map(|m| m.id).collect::<Vec<_>>())?;
        Ok(out)
    }

    /// Counts notes as used in a prompt.
    pub fn touch_memories(&self, ids: &[i64]) -> Result<()> {
        let now = self.now();
        let conn = self.conn()?;
        for id in ids {
            conn.execute(
                "UPDATE memories SET uses = uses + 1, last_used_at = ?2 WHERE id = ?1",
                params![id, now],
            )?;
        }
        Ok(())
    }

    /// Candidate notes for a run on `query`, not yet counted as used:
    /// pinned notes, then the best matches, then the latest preferences and
    /// the project's latest decisions and lessons.
    pub fn recall_candidates(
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
            params![id, kind_or_fact(kind), clean(text, kind_or_fact(kind)), pinned, scope, self.now()],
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

/// The notes chosen for one prompt by the token minimizer.
#[derive(Clone, Debug, Default)]
pub struct MemoryContext {
    /// The notes to include, best first.
    pub chosen: Vec<MemoryEntry>,
    /// Every note considered, with what the minimizer knew about it (for
    /// learning after the run).
    pub considered: Vec<(MemoryEntry, ChunkFeatures)>,
    /// Characters offered and characters chosen.
    pub offered_chars: usize,
    pub sent_chars: usize,
}

fn features_for(m: &MemoryEntry, relevance: f64, now: Millis) -> ChunkFeatures {
    let age_ms = now.saturating_sub(m.updated_at) as f64;
    ChunkFeatures {
        relevance,
        age_days: age_ms / 86_400_000.0,
        pinned: m.pinned,
        kind: ChunkKind::from_memory_kind(&m.kind),
        uses: u32::try_from(m.uses).unwrap_or(u32::MAX),
        seen: u32::try_from(m.seen).unwrap_or(u32::MAX),
        from_user: m.source == "you",
    }
}

impl Store {
    /// Chooses the notes for a prompt on `query`: up to 30 candidates
    /// (pinned, matches, preferences, the project's decisions), scored by
    /// the learned usefulness model and packed into the token budget for
    /// `effort`. Chosen notes are counted as used.
    pub fn memory_context(
        &self,
        query: &str,
        project: Option<&str>,
        model: &TokenModel,
        agent: &str,
        effort: Option<&str>,
        seed: u64,
    ) -> Result<MemoryContext> {
        let candidates = self.recall_candidates(query, project, 30)?;
        let texts: Vec<&str> = candidates.iter().map(|m| m.text.as_str()).collect();
        let rel = relevance(query, &texts);
        let now = self.now();
        let considered: Vec<(MemoryEntry, ChunkFeatures)> = candidates
            .iter()
            .zip(rel)
            .map(|(m, r)| (m.clone(), features_for(m, r, now)))
            .collect();
        let pieces: Vec<Candidate> = considered
            .iter()
            .map(|(m, f)| Candidate {
                id: m.id.to_string(),
                text: m.text.clone(),
                features: *f,
            })
            .collect();
        let rate = model.estimator(agent).per_char();
        let selection = select(
            &pieces,
            &model.utility,
            |t| t.chars().count() as f64 * rate + 6.0,
            context_budget(effort),
            seed,
        );
        let chosen: Vec<MemoryEntry> = selection
            .chosen
            .iter()
            .map(|i| considered[*i].0.clone())
            .collect();
        self.touch_memories(&chosen.iter().map(|m| m.id).collect::<Vec<_>>())?;
        Ok(MemoryContext {
            offered_chars: candidates.iter().map(|m| m.text.chars().count()).sum(),
            sent_chars: chosen.iter().map(|m| m.text.chars().count()).sum(),
            chosen,
            considered,
        })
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
    fn the_minimizer_packs_the_most_useful_notes_into_the_budget() {
        let s = store();
        let pin = s
            .remember(
                "global",
                "preference",
                "Always use British English spelling",
                "you",
            )
            .unwrap()
            .id;
        s.update_memory_entry(
            pin,
            "preference",
            "Always use British English spelling",
            true,
            "global",
        )
        .unwrap();
        s.remember(
            "p1",
            "decision",
            "The menu prices live in data/menu.json and are in euros",
            "codex",
        )
        .unwrap();
        let words = [
            "autumn", "winter", "spring", "summer", "harvest", "festival", "lantern", "carnival",
            "solstice", "equinox", "parade", "market", "picnic", "regatta", "marathon", "concert",
            "gallery", "museum",
        ];
        for (i, w) in words.iter().enumerate() {
            let other = words[(i + 5) % words.len()];
            s.remember(
                "p1",
                "fact",
                &format!("The {w} menu banner used {other} artwork, with a long story about the {w} and {other} campaign history and its photographers"),
                "codex",
            )
            .unwrap();
        }
        let model = continuum_core::tokens::TokenModel::default();
        let ctx = s
            .memory_context(
                "update the menu prices",
                Some("p1"),
                &model,
                "codex",
                Some("low"),
                1,
            )
            .unwrap();
        let texts: Vec<&str> = ctx.chosen.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(texts[0], "Always use British English spelling");
        assert!(texts.iter().any(|t| t.contains("menu.json")));
        assert!(
            ctx.sent_chars < ctx.offered_chars,
            "{} of {}",
            ctx.sent_chars,
            ctx.offered_chars
        );
        assert!(ctx.considered.len() > ctx.chosen.len());
        assert_eq!(
            s.memory_entry(pin).unwrap().unwrap().uses,
            1,
            "chosen notes count as used"
        );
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
