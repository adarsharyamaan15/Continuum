//! The command center: agent seats (one screen each) and the role library.
//! See `docs/design/COMMAND_CENTER.md`.

use crate::state::AppState;
use continuum_core::role::{builtin_roles, Role, RoleCategory};
use continuum_storage::{RoleDraft, Seat};
use serde::Serialize;
use tauri::{Emitter, State};

type CmdResult<T> = Result<T, String>;

const AGENTS: &[&str] = &["codex", "claude-code"];
const MAX_SKILLS: usize = 20;

fn text<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

#[derive(Serialize)]
pub struct CategoryView {
    id: RoleCategory,
    label: &'static str,
}

#[derive(Serialize)]
pub struct CommandCenterView {
    seats: Vec<Seat>,
    roles: Vec<Role>,
    categories: Vec<CategoryView>,
    max_seats: usize,
}

fn notify(state: &AppState) {
    let _ = state.app.emit("continuum-command-center", ());
}

fn check_agent(agent: &str) -> CmdResult<()> {
    if AGENTS.contains(&agent) {
        Ok(())
    } else {
        Err(format!("{agent} isn't an agent Continuum can seat."))
    }
}

fn check_role(state: &AppState, role: Option<&str>) -> CmdResult<()> {
    match role {
        None => Ok(()),
        Some(id) => match state.store.role(id).map_err(text)? {
            Some(_) => Ok(()),
            None => Err("That role no longer exists.".into()),
        },
    }
}

/// Validates a role draft entered by the user.
pub fn validate_draft(draft: &RoleDraft) -> CmdResult<RoleDraft> {
    let name = crate::validate::text("Role name", &draft.name, 80, true)?;
    let summary = crate::validate::text("Summary", &draft.summary, 200, false)?;
    let instructions = crate::validate::text("Instructions", &draft.instructions, 8_000, true)?;
    if draft.skills.len() > MAX_SKILLS {
        return Err(format!("A role can have at most {MAX_SKILLS} skills."));
    }
    let mut skills = Vec::new();
    for skill in &draft.skills {
        let name = crate::validate::text("Skill name", &skill.name, 80, true)?;
        let prompt = crate::validate::text("Skill prompt", &skill.prompt, 4_000, true)?;
        skills.push(continuum_core::role::Skill { name, prompt });
    }
    if !matches!(
        draft.suggested_agent.as_str(),
        "codex" | "claude-code" | "any"
    ) {
        return Err("Suggested agent must be Codex, Claude Code or either.".into());
    }
    Ok(RoleDraft {
        name,
        category: draft.category,
        summary,
        instructions,
        skills,
        suggested_agent: draft.suggested_agent.clone(),
    })
}

#[tauri::command]
pub fn command_center(state: State<'_, AppState>) -> CmdResult<CommandCenterView> {
    let mut roles = builtin_roles();
    roles.extend(state.store.custom_roles().map_err(text)?);
    Ok(CommandCenterView {
        seats: state.store.seats().map_err(text)?,
        roles,
        categories: RoleCategory::ALL
            .iter()
            .map(|c| CategoryView {
                id: *c,
                label: c.label(),
            })
            .collect(),
        max_seats: continuum_storage::MAX_SEATS,
    })
}

#[tauri::command]
pub fn seat_add(
    state: State<'_, AppState>,
    label: String,
    agent: String,
    role_id: Option<String>,
) -> CmdResult<Seat> {
    check_agent(&agent)?;
    check_role(&state, role_id.as_deref())?;
    let label = crate::validate::text("Screen name", &label, 40, true)?;
    let seat = state
        .store
        .add_seat(&label, &agent, role_id.as_deref())
        .map_err(text)?;
    notify(&state);
    Ok(seat)
}

#[tauri::command]
pub fn seat_update(
    state: State<'_, AppState>,
    seat_id: String,
    label: String,
    agent: String,
    role_id: Option<String>,
) -> CmdResult<bool> {
    check_agent(&agent)?;
    check_role(&state, role_id.as_deref())?;
    let label = crate::validate::text("Screen name", &label, 40, true)?;
    let changed = state
        .store
        .update_seat(&seat_id, &label, &agent, role_id.as_deref())
        .map_err(text)?;
    notify(&state);
    Ok(changed)
}

/// Removes a screen. Tasks it already started keep running and stay in the
/// conversation; stop them there if needed.
#[tauri::command]
pub fn seat_remove(state: State<'_, AppState>, seat_id: String) -> CmdResult<bool> {
    let removed = state.store.remove_seat(&seat_id).map_err(text)?;
    notify(&state);
    Ok(removed)
}

#[tauri::command]
pub fn role_save(
    state: State<'_, AppState>,
    role_id: Option<String>,
    draft: RoleDraft,
) -> CmdResult<Role> {
    let draft = validate_draft(&draft)?;
    let role = state
        .store
        .save_custom_role(role_id.as_deref(), &draft)
        .map_err(text)?;
    notify(&state);
    Ok(role)
}

#[tauri::command]
pub fn role_delete(state: State<'_, AppState>, role_id: String) -> CmdResult<bool> {
    if role_id.starts_with("builtin:") {
        return Err("Built-in roles can't be deleted.".into());
    }
    let deleted = state.store.delete_custom_role(&role_id).map_err(text)?;
    notify(&state);
    Ok(deleted)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use continuum_core::role::Skill;

    fn draft() -> RoleDraft {
        RoleDraft {
            name: "  Market scout ".into(),
            category: RoleCategory::Research,
            summary: "Finds competitors".into(),
            instructions: "Look for competitors.".into(),
            skills: vec![Skill {
                name: "Cite".into(),
                prompt: "Cite sources.".into(),
            }],
            suggested_agent: "codex".into(),
        }
    }

    #[test]
    fn drafts_are_trimmed_and_bounded() {
        let ok = validate_draft(&draft()).unwrap();
        assert_eq!(ok.name, "Market scout");
        let mut bad = draft();
        bad.instructions = "   ".into();
        assert!(validate_draft(&bad).is_err());
        let mut bad = draft();
        bad.suggested_agent = "gpt-api".into();
        assert!(validate_draft(&bad).is_err());
        let mut bad = draft();
        bad.skills = (0..21)
            .map(|i| Skill {
                name: format!("s{i}"),
                prompt: "p".into(),
            })
            .collect();
        assert!(validate_draft(&bad).is_err());
    }
}
