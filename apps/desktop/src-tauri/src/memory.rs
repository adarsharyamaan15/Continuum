//! The MEMORY drawer: the universal memory every agent shares.
//!
//! Agents add notes with a `REMEMBER:` section in their final message (see
//! `continuum_core::memory`); here the user browses, searches, adds, edits,
//! pins and deletes them. A note applies everywhere (`global`) or to one
//! project.

use crate::state::AppState;
use continuum_core::memory::{KINDS, MAX_NOTE_CHARS};
use continuum_core::ProjectId;
use continuum_storage::{MemoryEntry, MemoryQuery, MAX_MEMORIES};
use serde::Serialize;
use tauri::{Emitter, State};

type CmdResult<T> = Result<T, String>;

/// Tells the window the memory changed.
pub const MEMORY_EVENT: &str = "continuum-memory";

fn text<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn notify(state: &AppState) {
    let _ = state.app.emit(MEMORY_EVENT, ());
}

/// `global`, or a project that exists.
fn check_scope(state: &AppState, scope: &str) -> CmdResult<String> {
    if scope == "global" {
        return Ok("global".into());
    }
    state
        .store
        .project(&ProjectId::new(scope))
        .map(|p| p.id.to_string())
        .map_err(|_| "That project no longer exists.".to_owned())
}

/// The kinds a user can give a note.
fn check_kind(kind: &str) -> CmdResult<String> {
    if KINDS[..4].contains(&kind) {
        Ok(kind.to_owned())
    } else {
        Err("A note is a preference, decision, fact or lesson.".into())
    }
}

#[derive(Serialize)]
pub struct MemoryView {
    entries: Vec<MemoryEntry>,
    /// Notes that apply everywhere, and to the project asked about.
    global: usize,
    project: usize,
    max: usize,
}

/// Notes for the drawer. `scope`: `global`, a project id, or none for all;
/// `project_id` is the open project (for the counts).
#[tauri::command]
pub fn memory_list(
    state: State<'_, AppState>,
    query: Option<String>,
    scope: Option<String>,
    project_id: Option<String>,
) -> CmdResult<MemoryView> {
    let query = query
        .map(|q| crate::validate::text("Search", &q, 200, false))
        .transpose()?
        .filter(|q| !q.is_empty());
    let entries = state
        .store
        .memories(MemoryQuery {
            text: query.as_deref(),
            scope: scope.as_deref(),
            limit: 300,
        })
        .map_err(text)?;
    let (global, project) = state
        .store
        .memory_counts(project_id.as_deref())
        .map_err(text)?;
    Ok(MemoryView {
        entries,
        global,
        project,
        max: MAX_MEMORIES,
    })
}

/// Adds a note of the user's own.
#[tauri::command]
pub fn memory_add(
    state: State<'_, AppState>,
    text_input: String,
    kind: String,
    scope: String,
) -> CmdResult<MemoryEntry> {
    let note = crate::validate::text("The note", &text_input, MAX_NOTE_CHARS, true)?;
    let kind = check_kind(&kind)?;
    let scope = check_scope(&state, &scope)?;
    let added = state
        .store
        .remember(&scope, &kind, &note, "you")
        .map_err(text)?;
    notify(&state);
    state
        .store
        .memory_entry(added.id)
        .map_err(text)?
        .ok_or_else(|| "The note vanished.".to_owned())
}

#[tauri::command]
pub fn memory_update(
    state: State<'_, AppState>,
    id: i64,
    text_input: String,
    kind: String,
    pinned: bool,
    scope: String,
) -> CmdResult<bool> {
    let note = crate::validate::text("The note", &text_input, MAX_NOTE_CHARS, true)?;
    let kind = check_kind(&kind).or_else(|e| {
        if kind == "summary" {
            Ok(kind.clone())
        } else {
            Err(e)
        }
    })?;
    let scope = check_scope(&state, &scope)?;
    let changed = state
        .store
        .update_memory_entry(id, &kind, &note, pinned, &scope)
        .map_err(text)?;
    notify(&state);
    Ok(changed)
}

#[tauri::command]
pub fn memory_delete(state: State<'_, AppState>, id: i64) -> CmdResult<bool> {
    let deleted = state.store.delete_memory_entry(id).map_err(text)?;
    notify(&state);
    Ok(deleted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_users_can_pick() {
        for k in ["preference", "decision", "fact", "lesson"] {
            assert_eq!(check_kind(k).as_deref(), Ok(k));
        }
        assert!(check_kind("summary").is_err());
        assert!(check_kind("<script>").is_err());
    }
}
