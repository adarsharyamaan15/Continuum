//! Restore points in projects: one after every agent turn, plus UNDO TO
//! HERE and CHANGES (see `continuum_workspace::restore` and ADR 0010).

use crate::state::AppState;
use continuum_core::ProjectId;
use continuum_storage::{Store, TERMINAL_TEAM_STATES};
use continuum_workspace::restore::{
    self, FileChange, Point, RestoreOutcome, RestorePlan, RestoreRepo,
};
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::State;

type CmdResult<T> = Result<T, String>;

/// Where a project's restore repository lives: in Continuum's data folder,
/// never in the project.
pub fn git_dir(data_dir: &Path, project: &str) -> PathBuf {
    let safe: String = project
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    data_dir.join("restore").join(format!("{safe}.git"))
}

/// Records a point for a project. Failures (no Git, unreadable folder) are
/// returned as text, never fatal to the work that just finished.
pub fn record(
    data_dir: &Path,
    project: &str,
    root: &Path,
    label: &str,
) -> Result<Option<Point>, String> {
    let repo = RestoreRepo::open(&git_dir(data_dir, project), root).map_err(|e| e.to_string())?;
    repo.record(&label_text(label)).map_err(|e| e.to_string())
}

/// A one-line label: who did what.
pub fn label_text(label: &str) -> String {
    let one_line = label.split_whitespace().collect::<Vec<_>>().join(" ");
    continuum_context::trim(&one_line, 120)
}

fn open(state: &AppState, project_id: &str) -> CmdResult<RestoreRepo> {
    let project = state
        .store
        .project(&ProjectId::new(project_id))
        .map_err(|_| "That project no longer exists.".to_owned())?;
    RestoreRepo::open(&git_dir(&state.data_dir, project_id), &project.root)
        .map_err(|e| e.to_string())
}

/// Whether anything is working in the project right now: a solo task, or a
/// team run working on its folder.
pub fn busy(state: &AppState, project_id: &str) -> bool {
    let solo = state
        .running
        .lock()
        .map(|r| r.contains(&ProjectId::new(project_id)))
        .unwrap_or(true);
    solo || team_running(&state.store, project_id)
}

fn team_running(store: &Store, project_id: &str) -> bool {
    store.team_runs().unwrap_or_default().iter().any(|t| {
        !TERMINAL_TEAM_STATES.contains(&t.state.as_str())
            && t.plan
                .as_ref()
                .and_then(|p| p.get("project")?.get("id")?.as_str().map(str::to_owned))
                .as_deref()
                == Some(project_id)
    })
}

#[derive(Serialize)]
pub struct PointsView {
    /// Why restore points are off (Git missing), if they are.
    unavailable: Option<String>,
    points: Vec<Point>,
}

#[tauri::command]
pub async fn restore_points(
    state: State<'_, AppState>,
    project_id: String,
) -> CmdResult<PointsView> {
    if let Err(reason) = restore::git_available() {
        return Ok(PointsView {
            unavailable: Some(reason),
            points: Vec::new(),
        });
    }
    let repo = open(&state, &project_id)?;
    let points = tauri::async_runtime::spawn_blocking(move || repo.list())
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    Ok(PointsView {
        unavailable: None,
        points,
    })
}

#[tauri::command]
pub async fn restore_changes(
    state: State<'_, AppState>,
    project_id: String,
    point: String,
    from: Option<String>,
) -> CmdResult<Vec<FileChange>> {
    let repo = open(&state, &project_id)?;
    tauri::async_runtime::spawn_blocking(move || repo.changes(from.as_deref(), &point))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn restore_patch(
    state: State<'_, AppState>,
    project_id: String,
    point: String,
    path: String,
    from: Option<String>,
) -> CmdResult<String> {
    let repo = open(&state, &project_id)?;
    tauri::async_runtime::spawn_blocking(move || repo.patch(from.as_deref(), &point, &path))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// What UNDO TO HERE would change, for the confirmation.
#[tauri::command]
pub async fn restore_plan(
    state: State<'_, AppState>,
    project_id: String,
    point: String,
) -> CmdResult<RestorePlan> {
    let repo = open(&state, &project_id)?;
    tauri::async_runtime::spawn_blocking(move || repo.plan_restore(&point))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// UNDO TO HERE: restores the project's files to a point. Refused while an
/// agent works in the project.
#[tauri::command]
pub async fn restore_to(
    state: State<'_, AppState>,
    project_id: String,
    point: String,
) -> CmdResult<RestoreOutcome> {
    if busy(&state, &project_id) {
        return Err("An agent is working in this project. Stop it, or wait until it's done, before undoing.".into());
    }
    let repo = open(&state, &project_id)?;
    let root = repo.work_tree().to_path_buf();
    let outcome = tauri::async_runtime::spawn_blocking(move || repo.restore(&point))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    // The project's files changed on the user's request: that's the new
    // baseline, not an outside edit.
    crate::commands::save_snapshot(&state, &ProjectId::new(&project_id), &root);
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_repositories_live_outside_the_project_with_safe_names() {
        let data = Path::new("/data");
        assert_eq!(
            git_dir(data, "proj_ab12"),
            PathBuf::from("/data/restore/proj_ab12.git")
        );
        assert_eq!(
            git_dir(data, "../../etc"),
            PathBuf::from("/data/restore/etc.git")
        );
        assert_eq!(
            label_text("Codex:\n  build   the\tsite"),
            "Codex: build the site"
        );
    }

    #[test]
    fn a_point_is_recorded_after_work_and_skipped_when_nothing_changed() {
        if restore::git_available().is_err() {
            return;
        }
        let data = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("index.html"), "x").unwrap();
        let first = record(data.path(), "p1", project.path(), "Codex: start").unwrap();
        assert!(first.is_some());
        assert!(record(data.path(), "p1", project.path(), "again")
            .unwrap()
            .is_none());
        assert!(git_dir(data.path(), "p1").join("HEAD").is_file());
        assert!(
            !project.path().join(".git").exists(),
            "the project got no repository of Continuum's"
        );
    }
}
