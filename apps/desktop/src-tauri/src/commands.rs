//! Commands the window can call. Everything goes through the engine; the
//! window never touches files or agents directly.

use crate::resolver::ApprovalPrompt;
use crate::state::{AppState, UiEvent, ViewEvent, ENGINE_EVENT};
use crate::validate;
use continuum_agents::{AgentAdapter, Availability};
use continuum_context::handoff::{guided_handoff_text, HandoffInput};
use continuum_context::import::read_export;
use continuum_core::capability::{
    evaluate, Assurance, AuthMethod, BillingAssurance, OverageRisk, SecurityRequirements,
};
use continuum_core::{
    AcceptanceCriterion, AgentEvent, AgentId, Decision, GrantScope, MemoryNote, ProjectId, Subtask,
    TaskId, TaskSpec, UserDecision,
};
use continuum_orchestrator::TaskOutcome;
use continuum_storage::{EventSource, ImportFailure, NewMemory, ProjectRecord};
use continuum_workspace::{snapshot, Snapshot};
use serde::Serialize;
use serde_json::json;
use std::fmt::Display;
use std::path::{Path, PathBuf};
use tauri::{Emitter, State};

type CmdResult<T> = Result<T, String>;

fn text<E: Display>(e: E) -> String {
    e.to_string()
}

fn preview(body: &str, max_chars: usize) -> String {
    if body.chars().count() <= max_chars {
        return body.to_owned();
    }
    let cut: String = body.chars().take(max_chars).collect();
    format!("{}…", cut.trim_end())
}

// ------------------------------------------------------------------ agents

#[derive(Serialize)]
pub struct UsageView {
    window: String,
    percent: f64,
    resets_at: Option<i64>,
}

#[derive(Serialize)]
pub struct AgentStatusView {
    id: String,
    name: String,
    experimental: bool,
    /// `ready`, `blocked`, `not_installed`, `not_signed_in` or `unavailable`.
    status: String,
    detail: String,
    usage: Vec<UsageView>,
    /// Plain-language sign-in and billing summary.
    billing: String,
    /// Why the agent can't be used under the default project requirements.
    blockers: Vec<String>,
    /// Allowed, but worth knowing (e.g. possible extra charges).
    warnings: Vec<String>,
    /// How the capability claims were established: live, documented or simulated.
    verification: String,
}

fn status_of(availability: &Availability) -> (String, String) {
    match availability {
        Availability::Available => ("ready".into(), "Ready".into()),
        Availability::NotInstalled => ("not_installed".into(), "Not installed".into()),
        Availability::NotAuthenticated => ("not_signed_in".into(), "Not signed in".into()),
        Availability::Unavailable { reason } => ("unavailable".into(), reason.clone()),
    }
}

fn billing_summary(assurance: &Assurance) -> String {
    match &assurance.billing {
        BillingAssurance::SubscriptionVerified { overage, .. } => {
            let plan = match &assurance.auth {
                AuthMethod::Subscription { plan: Some(p) } => format!(" ({p})"),
                _ => String::new(),
            };
            let extra = match overage {
                OverageRisk::NotDetected => "no extra charges detected",
                OverageRisk::Possible { .. } => "extra charges possible",
                OverageRisk::Unknown { .. } => "extra charges can't be ruled out",
            };
            format!("Subscription sign-in verified{plan}; {extra}")
        }
        BillingAssurance::PaidUsage { reason } => format!("Would be billed per use: {reason}"),
        BillingAssurance::Unverified { reason } => format!("Billing not verified: {reason}"),
        BillingAssurance::NotApplicable => "Simulated agent".into(),
    }
}

/// Status of one agent: availability, then (if installed and signed in)
/// sign-in/billing assurance and eligibility under the default project
/// requirements.
async fn agent_status(
    adapter: &dyn AgentAdapter,
    name: &str,
    experimental: bool,
    usage: Vec<UsageView>,
    workspace: &Path,
) -> AgentStatusView {
    let availability = adapter.availability().await;
    let (mut status, detail) = status_of(&availability);
    let caps = &adapter.descriptor().capabilities;
    let (billing, blockers, warnings) = if availability == Availability::Available {
        let assurance = adapter.assurance(workspace).await;
        let eligibility = evaluate(caps, &assurance, &SecurityRequirements::default());
        if !eligibility.is_eligible() {
            status = "blocked".into();
        }
        (
            billing_summary(&assurance),
            eligibility.blockers,
            eligibility.warnings,
        )
    } else {
        (String::new(), Vec::new(), Vec::new())
    };
    AgentStatusView {
        id: adapter.id().to_string(),
        name: name.into(),
        experimental,
        status,
        detail,
        usage,
        billing,
        blockers,
        warnings,
        verification: format!("{:?}", caps.verification).to_lowercase(),
    }
}

#[tauri::command]
pub async fn agents_status(state: State<'_, AppState>) -> CmdResult<Vec<AgentStatusView>> {
    // Without a project, sign-in is checked from the home folder; each task
    // re-checks inside its own project folder before running.
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let usage = state
        .codex
        .read_usage()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|r| {
            Some(UsageView {
                window: r.window,
                percent: r.used_percent?,
                resets_at: r.resets_at,
            })
        })
        .collect();
    let codex = agent_status(state.codex.as_ref(), "Codex", false, usage, &home).await;
    // Claude runs inside Continuum through the user's own Claude Code CLI;
    // its usage comes from Claude Code's own `/usage` (no model call).
    let claude_usage = state
        .claude
        .read_usage()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|r| {
            Some(UsageView {
                window: r.window,
                percent: r.used_percent?,
                resets_at: r.resets_at,
            })
        })
        .collect();
    let claude = agent_status(
        state.claude.as_ref(),
        "Claude Code",
        false,
        claude_usage,
        &home,
    )
    .await;
    let mut statuses = vec![codex, claude];
    for adapter in &state.acp {
        statuses.push(
            agent_status(
                adapter.as_ref(),
                &adapter.descriptor().display_name,
                true,
                Vec::new(),
                &home,
            )
            .await,
        );
    }
    if let Some(error) = &state.acp_error {
        if let Some(status) = statuses.first_mut() {
            status.warnings.push(format!("ACP settings: {error}"));
        }
    }
    Ok(statuses)
}

// ---------------------------------------------------------------- projects

#[derive(Serialize)]
pub struct ProjectView {
    pub id: String,
    pub name: String,
    root: String,
    agent: String,
    allow_mixed_handoffs: bool,
    /// The stack the project started from (`continuum_core::stack`), if any.
    stack: Option<String>,
    /// `running` while Continuum sets the project up, else absent.
    setup: Option<String>,
}

pub(crate) fn project_view(p: &ProjectRecord) -> ProjectView {
    ProjectView {
        stack: p
            .settings
            .get("stack")
            .and_then(|v| v.as_str())
            .map(str::to_owned),
        setup: p
            .settings
            .get("setup")
            .and_then(|v| v.as_str())
            .map(str::to_owned),
        allow_mixed_handoffs: p.settings["security"]["allow_weaker_handoff"]
            .as_bool()
            .unwrap_or(false),
        id: p.id.to_string(),
        name: p.name.clone(),
        root: p.root.display().to_string(),
        agent: p
            .settings
            .get("agent")
            .and_then(|v| v.as_str())
            .unwrap_or("auto")
            .to_owned(),
    }
}

pub(crate) fn save_snapshot(state: &AppState, project: &ProjectId, root: &Path) {
    if let Ok(snap) = snapshot(root) {
        if let Ok(value) = serde_json::to_value(&snap) {
            let _ = state.store.set_project_snapshot(project, &value);
        }
    }
}

fn open_folder(state: &AppState, root: &str) -> CmdResult<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    validate::project_folder(root, home.as_deref(), Some(&state.data_dir))
}

fn require_project(state: &AppState, project_id: &str) -> CmdResult<ProjectRecord> {
    state
        .store
        .project(&ProjectId::new(project_id))
        .map_err(|_| "That project no longer exists.".to_owned())
}

fn project_name(name: &str, folder: &Path) -> CmdResult<String> {
    let name = validate::text("Project name", name, validate::MAX_NAME_CHARS, false)?;
    Ok(if name.is_empty() {
        folder
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Project".into())
    } else {
        name
    })
}

fn create_project_record(state: &AppState, name: &str, root: &str) -> CmdResult<ProjectRecord> {
    let path = open_folder(state, root)?;
    let name = project_name(name, &path)?;
    let id = state
        .store
        .create_named_project(&path, &name)
        .map_err(text)?;
    save_snapshot(state, &id, &path);
    state.store.project(&id).map_err(text)
}

#[tauri::command]
pub fn list_projects(state: State<'_, AppState>) -> CmdResult<Vec<ProjectView>> {
    Ok(state
        .store
        .list_projects()
        .map_err(text)?
        .iter()
        .map(project_view)
        .collect())
}

/// Archived projects, most recently archived first.
#[tauri::command]
pub fn list_archived_projects(state: State<'_, AppState>) -> CmdResult<Vec<ProjectView>> {
    Ok(state
        .store
        .list_archived_projects()
        .map_err(text)?
        .iter()
        .map(project_view)
        .collect())
}

/// Archives a project, or restores it. Archiving only hides the project:
/// its folder, history, memory and restore points stay as they are. It is
/// refused while a task or team run in the project hasn't finished, and the
/// project's preview, if one is running, is stopped.
#[tauri::command]
pub async fn set_project_archived(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    project_id: String,
    archived: bool,
) -> CmdResult<()> {
    let id = ProjectId::new(&project_id);
    match state.store.set_project_archived(&id, archived) {
        Ok(_) => {}
        Err(continuum_storage::StoreError::ProjectBusy(why)) => {
            return Err(format!(
                "This project can't be archived yet: {why}. Stop it or let it finish first."
            ))
        }
        Err(continuum_storage::StoreError::ProjectNotFound(_)) => {
            return Err("That project no longer exists.".into())
        }
        Err(e) => return Err(text(e)),
    }
    // Only this project's own preview: the Preview window is shared, and
    // another project's preview may be showing in it.
    if archived && crate::preview::current_url(&project_id).is_some() {
        crate::preview::preview_stop(app, project_id).await?;
    }
    Ok(())
}

#[tauri::command]
pub fn create_project(
    state: State<'_, AppState>,
    name: String,
    root: String,
) -> CmdResult<ProjectView> {
    Ok(project_view(&create_project_record(&state, &name, &root)?))
}

#[tauri::command]
pub fn set_project_agent(
    state: State<'_, AppState>,
    project_id: String,
    agent: String,
) -> CmdResult<()> {
    let agent = if state.acp.iter().any(|a| a.id().as_str() == agent) {
        agent
    } else {
        validate::agent_choice(&agent)?
    };
    let project = require_project(&state, &project_id)?;
    let id = project.id;
    let mut settings = project.settings;
    settings["agent"] = json!(agent);
    state
        .store
        .set_project_settings(&id, &settings)
        .map_err(text)
}

#[tauri::command]
pub fn set_project_handoffs(
    state: State<'_, AppState>,
    project_id: String,
    enabled: bool,
) -> CmdResult<()> {
    let project = require_project(&state, &project_id)?;
    let mut settings = project.settings;
    let mut requirements: continuum_core::capability::SecurityRequirements = settings
        .get("security")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(text)?
        .unwrap_or_default();
    requirements.allow_weaker_handoff = enabled;
    settings["security"] = serde_json::to_value(requirements).map_err(text)?;
    state
        .store
        .set_project_settings(&project.id, &settings)
        .map_err(text)
}

#[derive(Serialize)]
pub struct TaskView {
    id: String,
    request: String,
    state: String,
    agent: Option<String>,
    created_at: i64,
    /// Operation ledger (ADR 0007): what ran, and how certain its outcome is.
    operations: Vec<continuum_core::operation::OperationSummary>,
}

#[derive(Serialize)]
pub struct MemoryView {
    id: i64,
    kind: String,
    title: String,
    preview: String,
    source: String,
    at: i64,
    shared: bool,
}

#[derive(Serialize)]
pub struct ProjectDetail {
    project: ProjectView,
    tasks: Vec<TaskView>,
    memory: Vec<MemoryView>,
    events: Vec<UiEvent>,
    running: bool,
    approvals: Vec<ApprovalPrompt>,
}

#[tauri::command]
pub fn project_detail(state: State<'_, AppState>, project_id: String) -> CmdResult<ProjectDetail> {
    let id = ProjectId::new(project_id.clone());
    let project = state.store.project(&id).map_err(text)?;
    let tasks = state.store.tasks_for_project(&id).map_err(text)?;
    let mut operations = std::collections::HashMap::new();
    for task in &tasks {
        let summaries = state
            .orchestrator
            .operation_summaries(&task.id)
            .map_err(text)?;
        operations.insert(task.id.clone(), summaries);
    }
    let mut events = Vec::new();
    for task in &tasks {
        for stored in state.store.events(&task.id).map_err(text)? {
            let body = match stored.source {
                EventSource::Agent => match serde_json::from_value::<AgentEvent>(stored.payload) {
                    Ok(event) => ViewEvent::Agent {
                        agent: stored.agent.unwrap_or_else(|| AgentId::new("agent")),
                        event,
                    },
                    Err(_) => continue,
                },
                EventSource::System => ViewEvent::System {
                    kind: stored.kind,
                    detail: stored.payload,
                },
            };
            events.push(UiEvent {
                project_id: project_id.clone(),
                task_id: task.id.to_string(),
                body,
            });
        }
    }
    let memory = state
        .store
        .memory(&id)
        .map_err(text)?
        .into_iter()
        .map(|m| MemoryView {
            id: m.id,
            preview: preview(&m.body, 280),
            kind: m.kind,
            title: m.title,
            source: m.source,
            at: m.at,
            shared: m.shared,
        })
        .collect();
    let running = state
        .running
        .lock()
        .map(|r| r.contains(&id))
        .unwrap_or(false);
    Ok(ProjectDetail {
        project: project_view(&project),
        tasks: tasks
            .iter()
            .map(|t| TaskView {
                id: t.id.to_string(),
                request: t.spec.objective.clone(),
                state: t.state.to_string(),
                agent: t.current_agent.as_ref().map(ToString::to_string),
                created_at: t.created_at,
                operations: operations.remove(&t.id).unwrap_or_default(),
            })
            .collect(),
        memory,
        events,
        running,
        approvals: state
            .resolver
            .waiting()
            .into_iter()
            .filter(|a| a.project_id == project_id)
            .collect(),
    })
}

// ------------------------------------------------------------------- tasks

fn spawn_run(state: &AppState, project: ProjectId, task: TaskId) -> CmdResult<()> {
    {
        let mut running = state.running.lock().map_err(text)?;
        if !running.insert(project.clone()) {
            return Err("Continuum is already working on something in this project.".into());
        }
    }
    let orchestrator = state.orchestrator.clone();
    let store = state.store.clone();
    let app = state.app.clone();
    tauri::async_runtime::spawn(async move {
        let result = orchestrator.run_task(&task).await;
        let (outcome, detail) = match result {
            Ok(TaskOutcome::Completed) => ("completed".to_owned(), None),
            Ok(TaskOutcome::Paused { reason }) => ("paused".to_owned(), Some(reason)),
            Ok(TaskOutcome::Failed { reason }) => ("failed".to_owned(), Some(reason)),
            Ok(TaskOutcome::Cancelled) => ("cancelled".to_owned(), None),
            Err(e) => ("error".to_owned(), Some(e.to_string())),
        };
        if let Ok(record) = store.project(&project) {
            if let Ok(snap) = snapshot(&record.root) {
                if let Ok(value) = serde_json::to_value(&snap) {
                    let _ = store.set_project_snapshot(&project, &value);
                }
            }
            // A restore point after every agent turn, before the project
            // counts as idle (so an undo can't start half-way through).
            if let Ok(data_dir) = tauri::Manager::path(&app).app_data_dir() {
                let label = store
                    .task(&task)
                    .map(|t| {
                        let who = match t.current_agent.as_ref().map(|a| a.as_str()) {
                            Some("claude-code") => "Claude",
                            Some("codex") => "Codex",
                            _ => "Agent",
                        };
                        format!("{who}: {}", t.spec.objective)
                    })
                    .unwrap_or_else(|_| "Agent turn".into());
                let (project_id, root) = (project.to_string(), record.root.clone());
                let _ = tauri::async_runtime::spawn_blocking(move || {
                    crate::points::record(&data_dir, &project_id, &root, &label)
                })
                .await;
            }
        }
        use tauri::Manager;
        if let Some(state) = app.try_state::<AppState>() {
            if let Ok(mut running) = state.running.lock() {
                running.remove(&project);
            }
        }
        let _ = app.emit(
            ENGINE_EVENT,
            UiEvent {
                project_id: project.to_string(),
                task_id: task.to_string(),
                body: ViewEvent::TaskFinished { outcome, detail },
            },
        );
    });
    Ok(())
}

/// Starts work on a new request. `agent` is `auto`, `codex` or `claude-code`.
#[tauri::command]
pub fn send_message(
    state: State<'_, AppState>,
    project_id: String,
    text_input: String,
    agent: String,
    role_id: Option<String>,
    seat_id: Option<String>,
) -> CmdResult<String> {
    send_to_project(
        &state,
        &project_id,
        &text_input,
        &agent,
        role_id.as_deref(),
        seat_id.as_deref(),
    )
}

/// Sends one message to a project's agents (the console in project mode,
/// and the first message of a chat once its project is set up).
pub(crate) fn send_to_project(
    state: &AppState,
    project_id: &str,
    text_input: &str,
    agent: &str,
    role_id: Option<&str>,
    seat_id: Option<&str>,
) -> CmdResult<String> {
    let request = validate::text(
        "Your request",
        text_input,
        validate::MAX_REQUEST_CHARS,
        true,
    )?;
    // A command-center screen's role travels with the task as its first
    // constraint, so whichever agent works on it (including after a
    // handoff) gets the same brief.
    let role_brief = match role_id {
        Some(id) => Some(
            state
                .store
                .role(id)
                .map_err(text)?
                .ok_or("That role no longer exists.")?
                .brief(),
        ),
        None => None,
    };
    let agent: String = if state.acp.iter().any(|a| a.id().as_str() == agent) {
        agent.to_owned()
    } else {
        validate::agent_choice(agent)?
    };
    let project = require_project(state, project_id)?.id;
    let preferred = match agent.as_str() {
        "auto" => Vec::new(),
        other => vec![AgentId::new(other)],
    };
    let spec = TaskSpec {
        objective: request.clone(),
        acceptance_criteria: vec![AcceptanceCriterion::AllSubtasksCompleted],
        constraints: role_brief
            .into_iter()
            .chain([
                "Work only inside the project folder.".to_owned(),
                "Do not repeat work that is already listed as done.".to_owned(),
            ])
            .chain(crate::preview::current_url(project_id).map(|url| {
                format!("The app is running for preview at {url}; it reloads as you change files, so check your work there when you can.")
            }))
            .collect(),
        subtasks: vec![Subtask {
            id: "request".into(),
            title: request,
            // A free-form request can do anything (migrations, pushes,
            // deployments). Repeating it after an interruption needs the
            // user's decision; it is never assumed safe.
            idempotent: false,
        }],
        preferred_agents: preferred,
        // The screen's model and effort go with the task, for the agent the
        // screen is set up for.
        models: seat_id
            .and_then(|id| state.store.seat(id).ok().flatten())
            .filter(|s| s.agent == agent)
            .map(|s| (s.agent.clone(), s.model_pick()))
            .filter(|(_, pick)| !pick.is_default())
            .into_iter()
            .collect(),
    };
    let task = state
        .orchestrator
        .submit_task(&project, &spec)
        .map_err(text)?;
    spawn_run(state, project, task.clone())?;
    Ok(task.to_string())
}

#[tauri::command]
pub fn resume_task(state: State<'_, AppState>, task_id: String) -> CmdResult<()> {
    let task = TaskId::new(task_id);
    let record = state.store.task(&task).map_err(text)?;
    spawn_run(&state, record.project_id, task)
}

#[tauri::command]
pub fn cancel_task(state: State<'_, AppState>, task_id: String) -> CmdResult<bool> {
    let task = TaskId::new(task_id);
    state
        .store
        .task(&task)
        .map_err(|_| "That task no longer exists.".to_owned())?;
    state.orchestrator.cancel(&task).map_err(text)
}

#[tauri::command]
pub fn answer_approval(
    state: State<'_, AppState>,
    request_id: String,
    approve: bool,
    remember: bool,
) -> CmdResult<bool> {
    Ok(state.resolver.answer(
        &request_id,
        UserDecision {
            decision: if approve {
                Decision::Approve
            } else {
                Decision::Deny
            },
            scope: if remember {
                GrantScope::Task
            } else {
                GrantScope::Once
            },
        },
    ))
}

// ------------------------------------------------------------------ import

#[derive(Serialize)]
pub struct ImportPreview {
    index: usize,
    source: String,
    title: String,
    created: Option<String>,
    messages: usize,
}

#[tauri::command]
pub async fn preview_import(path: String) -> CmdResult<Vec<ImportPreview>> {
    let path = validate::export_file(&path)?;
    let conversations = tauri::async_runtime::spawn_blocking(move || read_export(&path))
        .await
        .map_err(text)?
        .map_err(|e| format!("This export can't be imported: {e}."))?;
    Ok(conversations
        .into_iter()
        .enumerate()
        .map(|(index, c)| ImportPreview {
            index,
            source: c.source.label().to_owned(),
            title: c.title,
            created: c.created,
            messages: c.messages.len(),
        })
        .collect())
}

#[tauri::command]
pub async fn import_chats(
    state: State<'_, AppState>,
    path: String,
    indices: Vec<usize>,
    name: String,
    root: String,
    share: bool,
) -> CmdResult<ProjectView> {
    let path = validate::export_file(&path)?;
    let conversations = tauri::async_runtime::spawn_blocking(move || read_export(&path))
        .await
        .map_err(text)?
        .map_err(|e| format!("This export can't be imported: {e}. Nothing was imported."))?;
    let chosen = validate::import_selection(&indices, conversations.len())?;
    // Validate the folder and name before writing anything.
    let folder = open_folder(&state, &root)?;
    let name = project_name(&name, &folder)?;
    // Imported text is untrusted third-party data: it is stored as reference
    // material and only sent to agents if the user allows it. Project and
    // memories are written in one transaction, so a failure leaves nothing.
    let entries = chosen.into_iter().map(|index| {
        let c = conversations
            .get(index)
            .ok_or_else(|| "The selection doesn't match the export file.".to_owned())?;
        Ok::<_, String>(NewMemory {
            kind: "imported_chat".into(),
            title: format!("{} chat: {}", c.source.label(), c.title),
            body: c.transcript(),
            source: c.source.label().into(),
            shared: share,
        })
    });
    let id = state
        .store
        .create_project_with_memories(&folder, &name, entries)
        .map_err(|failure| match failure {
            ImportFailure::Entry(message) => format!("Nothing was imported: {message}"),
            ImportFailure::Store(e) => format!("Nothing was imported: {e}"),
        })?;
    save_snapshot(&state, &id, &folder);
    let project = state.store.project(&id).map_err(text)?;
    Ok(project_view(&project))
}

#[tauri::command]
pub fn add_note(state: State<'_, AppState>, project_id: String, note: String) -> CmdResult<()> {
    require_project(&state, &project_id)?;
    let note = validate::text("The note", &note, validate::MAX_NOTE_CHARS, true)?;
    let note = note.as_str();
    let title: String = note
        .lines()
        .next()
        .unwrap_or(note)
        .chars()
        .take(80)
        .collect();
    state
        .store
        .add_memory(&ProjectId::new(project_id), "note", &title, note, "you")
        .map(|_| ())
        .map_err(text)
}

#[tauri::command]
pub fn delete_memory(
    state: State<'_, AppState>,
    project_id: String,
    memory_id: i64,
) -> CmdResult<bool> {
    let project = require_project(&state, &project_id)?;
    state
        .store
        .delete_memory(&project.id, memory_id)
        .map_err(text)
}

/// Whether a memory entry may be sent to agents (imported chats can be kept
/// private so they never leave this Mac).
#[tauri::command]
pub fn set_memory_shared(
    state: State<'_, AppState>,
    project_id: String,
    memory_id: i64,
    shared: bool,
) -> CmdResult<bool> {
    let project = require_project(&state, &project_id)?;
    state
        .store
        .set_memory_shared(&project.id, memory_id, shared)
        .map_err(text)
}

// ---------------------------------------------------------- guided handoff

#[tauri::command]
pub fn handoff_text(state: State<'_, AppState>, project_id: String) -> CmdResult<String> {
    let id = ProjectId::new(project_id);
    let project = state.store.project(&id).map_err(text)?;
    let tasks = state.store.tasks_for_project(&id).map_err(text)?;
    let recent: Vec<(String, String)> = tasks
        .iter()
        .rev()
        .take(8)
        .map(|t| (t.spec.objective.clone(), t.state.to_string()))
        .collect();
    let mut changed: Vec<String> = Vec::new();
    for task in tasks.iter().rev().take(5) {
        for e in state.store.events(&task.id).map_err(text)? {
            if e.kind == "file_written" {
                if let Some(path) = e.payload.get("path").and_then(|p| p.as_str()) {
                    if !changed.iter().any(|c| c == path) {
                        changed.push(path.to_owned());
                    }
                }
            }
        }
    }
    changed.truncate(40);
    let memory: Vec<MemoryNote> = state
        .store
        .memory(&id)
        .map_err(text)?
        .into_iter()
        .filter(|m| m.shared)
        .take(6)
        .map(|m| MemoryNote {
            kind: m.kind,
            title: m.title,
            body: continuum_context::trim(&m.body, 3_000),
        })
        .collect();
    Ok(guided_handoff_text(&HandoffInput {
        project_name: &project.name,
        folder: &project.root.display().to_string(),
        recent_requests: &recent,
        memory: &memory,
        changed_files: &changed,
    }))
}

/// Opens the user's own Claude Code in Terminal, in the project folder, for
/// them to drive. Continuum sends it nothing.
#[tauri::command]
pub fn open_claude_code(state: State<'_, AppState>, project_id: String) -> CmdResult<()> {
    let project = require_project(&state, &project_id)?;
    crate::claude_code::open_in_terminal(&project.root)
}

#[derive(Serialize)]
pub struct SyncResult {
    changed: Vec<String>,
    deleted: Vec<String>,
}

/// Records changes made outside Continuum (e.g. while working in the Claude
/// app) so the next agent knows about them.
#[tauri::command]
pub fn sync_external_changes(
    state: State<'_, AppState>,
    project_id: String,
    note: String,
) -> CmdResult<SyncResult> {
    let project = require_project(&state, &project_id)?;
    let id = project.id.clone();
    let note = validate::text("The note", &note, validate::MAX_NOTE_CHARS, false)?;
    let before: Snapshot = state
        .store
        .project_snapshot(&id)
        .map_err(text)?
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    let now = snapshot(&project.root).map_err(text)?;
    let diff = before.diff(&now);
    let changed: Vec<String> = diff.changed.iter().map(|(p, _)| p.clone()).collect();
    let deleted = diff.deleted.clone();
    if changed.is_empty() && deleted.is_empty() && note.trim().is_empty() {
        return Ok(SyncResult { changed, deleted });
    }
    let mut body = String::new();
    if !note.trim().is_empty() {
        body.push_str(&format!("What the user said happened: {}\n\n", note.trim()));
    }
    if !changed.is_empty() {
        body.push_str(&format!("Files added or changed: {}\n", changed.join(", ")));
    }
    if !deleted.is_empty() {
        body.push_str(&format!("Files deleted: {}\n", deleted.join(", ")));
    }
    state
        .store
        .add_memory(
            &id,
            "external_changes",
            "Work done outside Continuum",
            &body,
            "you",
        )
        .map_err(text)?;
    save_snapshot(&state, &id, &project.root);
    Ok(SyncResult { changed, deleted })
}
