//! The command center: agent seats (one screen each) and the role library.
//! See `docs/design/COMMAND_CENTER.md`.

use crate::state::AppState;
use continuum_core::models::{self, ModelCatalog, ModelPick, UsageHistory};
use continuum_core::role::{builtin_roles, Role, RoleCategory};
use continuum_core::team_builder::{self, AgentHealth, ExistingSeat, TeamSuggestion};
use continuum_storage::{RoleDraft, Seat, MAX_SEATS};
use serde::{Deserialize, Serialize};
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

/// What the console knows about the two agents (from the HUD's status).
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct HealthInput {
    codex_ready: bool,
    claude_ready: bool,
    codex_used: f64,
    claude_used: f64,
}

impl From<HealthInput> for AgentHealth {
    fn from(h: HealthInput) -> Self {
        let clamp = |p: f64| {
            if p.is_finite() {
                p.clamp(0.0, 100.0)
            } else {
                0.0
            }
        };
        AgentHealth {
            codex_ready: h.codex_ready,
            claude_ready: h.claude_ready,
            codex_used: clamp(h.codex_used),
            claude_used: clamp(h.claude_used),
        }
    }
}

#[derive(Serialize)]
pub struct SuggestionView {
    /// Best result, balanced and lowest usage, in that order.
    plans: Vec<TeamSuggestion>,
    /// How many more screens can be added.
    room: usize,
    /// The models each agent offers (for the pickers).
    models: ModelCatalog,
    /// Tokens per run in the user's own recent runs.
    history: UsageHistory,
}

/// How many past runs the usage history is taken from.
const HISTORY_RUNS: usize = 40;

/// The models Codex and Claude offer now. Codex's list comes from its app
/// server (cached with its usage probe); if Codex can't be asked, its
/// screens keep the default model and only the effort is set.
pub async fn model_catalog(state: &AppState) -> ModelCatalog {
    let codex =
        tokio::time::timeout(std::time::Duration::from_secs(6), state.codex.list_models()).await;
    let (codex, codex_note) = match codex {
        Ok(Ok(list)) if !list.is_empty() => (list, None),
        Ok(Ok(_)) => (
            Vec::new(),
            Some("Codex didn't list its models, so it keeps its default model.".to_owned()),
        ),
        Ok(Err(e)) => (
            Vec::new(),
            Some(format!(
                "Codex's models couldn't be read ({e}), so it keeps its default model."
            )),
        ),
        Err(_) => (
            Vec::new(),
            Some(
                "Codex took too long to list its models, so it keeps its default model.".to_owned(),
            ),
        ),
    };
    ModelCatalog {
        codex,
        claude: models::claude_models(),
        codex_note,
    }
}

fn usage_history(state: &AppState) -> UsageHistory {
    let runs = state.store.run_usage(HISTORY_RUNS).unwrap_or_default();
    models::usage_history(runs.iter().map(|(a, u)| (a.as_str(), u)))
}

/// The teams Continuum suggests for a new project's first request, under
/// three plans: which roles, on Codex or Claude, with which model and
/// effort, reusing screens the user already has. Local: no agent does any
/// work (Codex is only asked which models it offers).
#[tauri::command]
pub async fn team_suggest(
    state: State<'_, AppState>,
    request: String,
    stack: Option<String>,
    health: HealthInput,
) -> CmdResult<SuggestionView> {
    let request = crate::validate::text(
        "Your request",
        &request,
        crate::validate::MAX_REQUEST_CHARS,
        true,
    )?;
    let stack = match stack.as_deref() {
        Some(id) => {
            Some(continuum_core::stack::find(id).ok_or("That stack isn't in the catalog.")?)
        }
        None => None,
    };
    let catalog = model_catalog(&state).await;
    let seats = state.store.seats().map_err(text)?;
    let existing: Vec<ExistingSeat<'_>> = seats
        .iter()
        .map(|s| ExistingSeat {
            id: &s.id,
            agent: &s.agent,
            role_id: s.role_id.as_deref(),
        })
        .collect();
    let room = MAX_SEATS.saturating_sub(seats.len());
    let plans = team_builder::suggest_plans(team_builder::Inputs {
        request: &request,
        stack,
        seats: &existing,
        health: health.into(),
        room,
        models: &catalog,
    });
    Ok(SuggestionView {
        plans,
        room,
        history: usage_history(&state),
        models: catalog,
    })
}

/// The models each agent offers, and the user's usage history (for the
/// screen editor).
#[tauri::command]
pub async fn models_catalog(state: State<'_, AppState>) -> CmdResult<serde_json::Value> {
    let catalog = model_catalog(&state).await;
    Ok(serde_json::json!({ "models": catalog, "history": usage_history(&state) }))
}

/// Sets the model and effort a screen runs with (empty for the default).
#[tauri::command]
pub fn seat_model(
    state: State<'_, AppState>,
    seat_id: String,
    model: Option<String>,
    effort: Option<String>,
) -> CmdResult<bool> {
    let seat = state
        .store
        .seat(&seat_id)
        .map_err(text)?
        .ok_or("That screen was removed.")?;
    let pick = ModelPick { model, effort }.validated(&seat.agent)?;
    let changed = state.store.set_seat_model(&seat_id, &pick).map_err(text)?;
    notify(&state);
    Ok(changed)
}

/// One member of a team the user accepted.
#[derive(Clone, Debug, Deserialize)]
pub struct MemberChoice {
    role_id: String,
    agent: String,
    /// A screen the user already has; `None` adds one.
    #[serde(default)]
    seat_id: Option<String>,
    /// The model and effort the plan (or the user) gave this member.
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    effort: Option<String>,
}

/// `name`, or `name 2`, `name 3`… when a screen already has that label.
fn unique_label(name: &str, taken: &[String]) -> String {
    let base: String = name.chars().take(36).collect();
    let base = base.trim().to_owned();
    if !taken.contains(&base) {
        return base;
    }
    (2..)
        .map(|n| format!("{base} {n}"))
        .find(|l| !taken.contains(l))
        .unwrap_or(base)
}

/// Adds the screens an accepted team needs and returns every member's
/// screen, in the members' order. Checks everything before adding any.
#[tauri::command]
pub fn team_setup(state: State<'_, AppState>, members: Vec<MemberChoice>) -> CmdResult<Vec<Seat>> {
    if members.is_empty() || members.len() > team_builder::MAX_MEMBERS {
        return Err(format!(
            "A team has one to {} members.",
            team_builder::MAX_MEMBERS
        ));
    }
    let seats = state.store.seats().map_err(text)?;
    let new = members.iter().filter(|m| m.seat_id.is_none()).count();
    let room = MAX_SEATS.saturating_sub(seats.len());
    if new > room {
        return Err(format!(
            "There's room for {room} more screen(s) ({MAX_SEATS} at most). Remove a member or a screen."
        ));
    }
    // Check everything before adding anything: each member's screen or
    // role, agent, and model.
    let mut plan: Vec<(Option<Seat>, String, ModelPick)> = Vec::with_capacity(members.len());
    for m in &members {
        let (existing, agent, name) = match &m.seat_id {
            Some(id) => {
                let seat = seats
                    .iter()
                    .find(|s| &s.id == id)
                    .cloned()
                    .ok_or("A screen in this team was removed. Ask for a new suggestion.")?;
                let agent = seat.agent.clone();
                (Some(seat), agent, String::new())
            }
            None => {
                check_agent(&m.agent)?;
                let role = state
                    .store
                    .role(&m.role_id)
                    .map_err(text)?
                    .ok_or("That role no longer exists.")?;
                (None, m.agent.clone(), role.name)
            }
        };
        let pick = ModelPick {
            model: m.model.clone(),
            effort: m.effort.clone(),
        }
        .validated(&agent)?;
        plan.push((existing, name, pick));
    }
    let mut taken: Vec<String> = seats.iter().map(|s| s.label.clone()).collect();
    let mut out = Vec::with_capacity(members.len());
    let mut changed = false;
    let result = (|| -> CmdResult<()> {
        for (m, (existing, name, pick)) in members.iter().zip(plan) {
            let mut seat = match existing {
                Some(seat) => seat,
                None => {
                    let label = unique_label(&name, &taken);
                    taken.push(label.clone());
                    let seat = state
                        .store
                        .add_seat(&label, &m.agent, Some(&m.role_id))
                        .map_err(text)?;
                    changed = true;
                    seat
                }
            };
            // Every member runs with the model the panel showed.
            if seat.model_pick() != pick {
                state.store.set_seat_model(&seat.id, &pick).map_err(text)?;
                seat.model = pick.model.clone();
                seat.effort = pick.effort.clone();
                changed = true;
            }
            out.push(seat);
        }
        Ok(())
    })();
    if changed {
        notify(&state);
    }
    result.map(|()| out)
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
    fn new_screens_get_unique_labels() {
        let taken = vec![
            "Frontend developer".to_owned(),
            "Frontend developer 2".to_owned(),
        ];
        assert_eq!(unique_label("UI designer", &taken), "UI designer");
        assert_eq!(
            unique_label("Frontend developer", &taken),
            "Frontend developer 3"
        );
        let long = "A role with a really very long name that goes on";
        assert!(unique_label(long, &[]).chars().count() <= 36);
        assert!(
            unique_label(long, &[unique_label(long, &[])])
                .chars()
                .count()
                <= 40
        );
    }

    #[test]
    fn health_from_the_console_is_clamped() {
        let h: AgentHealth = HealthInput {
            codex_ready: true,
            claude_ready: false,
            codex_used: f64::NAN,
            claude_used: 250.0,
        }
        .into();
        assert_eq!((h.codex_used, h.claude_used), (0.0, 100.0));
        assert!(h.codex_ready && !h.claude_ready);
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
