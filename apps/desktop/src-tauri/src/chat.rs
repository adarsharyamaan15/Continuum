//! Every chat is a project (ADR 0009).
//!
//! The first message of a new chat creates a project folder under the
//! projects root (`~/Continuum Projects` unless the user picked another),
//! sets it up with the chosen stack (its official command when the tool is
//! installed, otherwise a built-in starter), writes `AGENTS.md` and
//! `CLAUDE.md`, installs the project's skills, starts a local git
//! repository, and then sends the message to the project's agents, alone
//! or as a team. Later messages go to the same project until the user
//! starts a new one.

use crate::commands::{project_view, save_snapshot, send_to_project, ProjectView};
use crate::desk::TeamProject;
use crate::state::AppState;
use crate::validate;
use continuum_agents::discovery;
use continuum_core::stack::{self, Scaffold, Stack, StackInfo, Vars};
use continuum_core::ProjectId;
use continuum_storage::Store;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::io::{AsyncBufReadExt, BufReader};

type CmdResult<T> = Result<T, String>;

/// Progress of a project's setup, for the main display.
pub const SETUP_EVENT: &str = "continuum-setup";
const PROJECTS_ROOT_KEY: &str = "projects_root";
const SCAFFOLD_TIMEOUT: Duration = Duration::from_secs(600);
/// Lines of a setup command's output shown, at most.
const MAX_SETUP_LINES: usize = 400;

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

pub fn default_projects_root() -> PathBuf {
    home().join("Continuum Projects")
}

/// Where new projects are created.
pub fn projects_root(store: &Store) -> PathBuf {
    store
        .setting(PROJECTS_ROOT_KEY)
        .ok()
        .flatten()
        .map(PathBuf::from)
        .unwrap_or_else(default_projects_root)
}

#[derive(Serialize)]
pub struct SettingsView {
    projects_root: String,
    default_projects_root: String,
}

fn settings_view(store: &Store) -> SettingsView {
    SettingsView {
        projects_root: projects_root(store).display().to_string(),
        default_projects_root: default_projects_root().display().to_string(),
    }
}

#[tauri::command]
pub fn app_settings(state: State<'_, AppState>) -> CmdResult<SettingsView> {
    Ok(settings_view(&state.store))
}

/// Sets where new projects go (`None` restores the default). The folder
/// must exist and be a place agents may work (not the home folder itself,
/// not system folders).
#[tauri::command]
pub fn set_projects_root(
    state: State<'_, AppState>,
    path: Option<String>,
) -> CmdResult<SettingsView> {
    match path {
        Some(p) => {
            let folder = validate::project_folder(&p, Some(&home()), Some(&state.data_dir))?;
            state
                .store
                .set_setting(PROJECTS_ROOT_KEY, Some(&folder.to_string_lossy()))
                .map_err(text)?;
        }
        None => state
            .store
            .set_setting(PROJECTS_ROOT_KEY, None)
            .map_err(text)?,
    }
    Ok(settings_view(&state.store))
}

/// A stack as the picker shows it, with the tools this Mac is missing.
#[derive(Serialize)]
pub struct StackChoice {
    #[serde(flatten)]
    info: StackInfo,
    missing: Vec<&'static str>,
}

fn missing_tools(s: &Stack) -> Vec<&'static str> {
    let mut missing: Vec<&'static str> = s
        .needs
        .iter()
        .filter(|t| discovery::find_on_path(t).is_none())
        .map(|t| stack::tool_label(t))
        .collect();
    missing.dedup();
    missing
}

#[tauri::command]
pub async fn stack_catalog() -> CmdResult<Vec<StackChoice>> {
    tauri::async_runtime::spawn_blocking(|| {
        stack::catalog()
            .iter()
            .map(|s| StackChoice {
                info: s.info(),
                missing: missing_tools(s),
            })
            .collect()
    })
    .await
    .map_err(text)
}

/// What the console sends to start a chat.
#[derive(Clone, Debug, Deserialize)]
pub struct ChatStart {
    pub request: String,
    /// A stack id from the catalog.
    #[serde(default)]
    pub stack: Option<String>,
    /// A stack typed by the user ("Other…"): the agents set it up.
    #[serde(default)]
    pub other_stack: Option<String>,
    /// Skills to install besides the stack's and the screen role's.
    #[serde(default)]
    pub skills: Vec<String>,
    pub agent: String,
    #[serde(default)]
    pub role_id: Option<String>,
    #[serde(default)]
    pub team: bool,
    #[serde(default)]
    pub seat_id: Option<String>,
    /// The roles of every member of the team the project starts with
    /// (their default skills are installed).
    #[serde(default)]
    pub roles: Vec<String>,
    /// Files and folders the user picked for the first message; copied
    /// into the project's `inputs/` before the agents start.
    #[serde(default)]
    pub inputs: Vec<String>,
}

/// Creates the chat's project and returns it at once; setup and the first
/// message follow in the background, reported on [`SETUP_EVENT`].
#[tauri::command]
pub fn start_chat(
    app: AppHandle,
    state: State<'_, AppState>,
    start: ChatStart,
) -> CmdResult<ProjectView> {
    let request = validate::text(
        "Your request",
        &start.request,
        validate::MAX_REQUEST_CHARS,
        true,
    )?;
    let stack = match start.stack.as_deref() {
        Some(id) => Some(stack::find(id).ok_or("That stack isn't in the catalog.")?),
        None => None,
    };
    let other = start
        .other_stack
        .as_deref()
        .map(|o| validate::text("Stack", o, 200, false))
        .transpose()?
        .filter(|o| !o.is_empty());
    let title = crate::desk::name_from_request(&request);
    let slug = crate::desk::safe_name(&title, "project");
    let root = projects_root(&state.store);
    std::fs::create_dir_all(&root).map_err(text)?;
    let folder = new_folder(&root, &slug)?;
    let folder = match validate::project_folder(
        &folder.to_string_lossy(),
        Some(&home()),
        Some(&state.data_dir),
    ) {
        Ok(f) => f,
        Err(e) => {
            let _ = std::fs::remove_dir(&folder);
            return Err(e);
        }
    };
    let id = state
        .store
        .create_named_project(&folder, &title)
        .map_err(text)?;
    let mut settings = json!({ "setup": "running" });
    if let Some(s) = stack {
        settings["stack"] = json!(s.id);
    }
    if let Some(o) = &other {
        settings["other_stack"] = json!(o);
    }
    state
        .store
        .set_project_settings(&id, &settings)
        .map_err(text)?;
    let project = state.store.project(&id).map_err(text)?;
    let vars = Vars::new(
        &title,
        folder.file_name().and_then(|n| n.to_str()).unwrap_or(&slug),
    );
    // The user's picks first, then the stack's, then every team member's
    // role, then how each agent works best (earlier ones win the cap).
    let mut skills = start.skills.clone();
    if let Some(s) = stack {
        skills.extend(s.skills.iter().map(|s| (*s).to_owned()));
    }
    for role in start.role_id.iter().chain(start.roles.iter()) {
        skills.extend(crate::skills::role_defaults(role));
    }
    for agent in ["claude-code", "codex"] {
        skills.extend(
            continuum_core::skills::agent_defaults(agent)
                .iter()
                .map(|s| (*s).to_owned()),
        );
    }
    let skills = crate::skills::ordered(skills);
    let skill_files = crate::skills::files_for(&state.store, &skills);
    let start = ChatStart { request, ..start };
    tauri::async_runtime::spawn(async move {
        setup_and_send(app, id, folder, vars, stack, other, skill_files, start).await;
    });
    Ok(project_view(&project))
}

/// A folder under `root` named `slug`, or `slug-2`, `slug-3`…, created now.
fn new_folder(root: &Path, slug: &str) -> CmdResult<PathBuf> {
    for n in 1..=99 {
        let name = if n == 1 {
            slug.to_owned()
        } else {
            format!("{slug}-{n}")
        };
        let candidate = root.join(&name);
        match std::fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("Couldn't find a free folder name for the project.".into())
}

type Emit = Arc<dyn Fn(&str, &str) + Send + Sync>;

#[allow(clippy::too_many_arguments)]
async fn setup_and_send(
    app: AppHandle,
    id: ProjectId,
    root: PathBuf,
    vars: Vars,
    stack: Option<&'static Stack>,
    other: Option<String>,
    skills: Vec<crate::skills::SkillFile>,
    start: ChatStart,
) {
    let emit: Emit = {
        let app = app.clone();
        let project = id.to_string();
        Arc::new(move |kind: &str, line: &str| {
            let _ = app.emit(
                SETUP_EVENT,
                json!({ "project_id": project, "kind": kind, "text": line }),
            );
        })
    };
    let report = setup_project(&root, &vars, stack, other.as_deref(), &skills, emit.clone()).await;
    let state = app.state::<AppState>();
    if let Ok(project) = state.store.project(&id) {
        let mut settings = project.settings.clone();
        if let Some(obj) = settings.as_object_mut() {
            obj.remove("setup");
            obj.insert("setup_note".into(), json!(report.note));
        }
        let _ = state.store.set_project_settings(&id, &settings);
    }
    if !start.inputs.is_empty() {
        let (root, paths) = (root.clone(), start.inputs.clone());
        match tokio::task::spawn_blocking(move || copy_inputs(&root, &paths)).await {
            Ok(Ok(added)) => emit("line", &format!("Added to inputs/: {}", added.join(", "))),
            Ok(Err(e)) => emit("line", &format!("Couldn't copy the files you picked: {e}")),
            Err(e) => emit("line", &e.to_string()),
        }
    }
    save_snapshot(state.inner(), &id, &root);
    {
        let (data_dir, project, root) = (state.data_dir.clone(), id.to_string(), root.clone());
        let _ = tokio::task::spawn_blocking(move || {
            crate::points::record(&data_dir, &project, &root, "Project created")
        })
        .await;
    }
    emit("done", &report.note);
    let sent = if start.team {
        let project = state.store.project(&id).map(|p| TeamProject::of(&p));
        match (project, start.seat_id.as_deref()) {
            (Ok(p), Some(seat)) => state
                .desk
                .start_team(&start.request, seat, &[], Some(&p))
                .map(|t| t.id),
            (Ok(_), None) => Err("Pick a screen to coordinate the team.".to_owned()),
            (Err(e), _) => Err(e.to_string()),
        }
    } else {
        send_to_project(
            state.inner(),
            id.as_str(),
            &start.request,
            &start.agent,
            start.role_id.as_deref(),
            start.seat_id.as_deref(),
        )
    };
    if let Err(e) = sent {
        emit(
            "failed",
            &format!("The project is ready, but the message wasn't sent: {e}"),
        );
    }
}

/// What setting a project up did.
#[derive(Debug, Default)]
pub struct SetupReport {
    /// The stack's official command ran and finished.
    pub used_command: bool,
    pub note: String,
}

/// Sets a new, empty project folder up: the stack's command or starter,
/// `AGENTS.md` and `CLAUDE.md`, skills, and a local git repository.
pub async fn setup_project(
    root: &Path,
    vars: &Vars,
    stack: Option<&'static Stack>,
    other: Option<&str>,
    skills: &[crate::skills::SkillFile],
    emit: Emit,
) -> SetupReport {
    let mut report = SetupReport::default();
    if let Some(s) = stack {
        match s.scaffold {
            Some(cmd) => {
                let missing = missing_tools(s);
                if missing.is_empty() {
                    emit("line", &format!("$ {}", cmd.command_line(vars)));
                    match run_scaffold(&cmd, vars, root, emit.clone()).await {
                        Ok(()) => {
                            report.used_command = true;
                            report.note = format!("Set up with {}'s official tool.", s.name);
                        }
                        Err(e) => {
                            clear_folder(root);
                            report.note = format!(
                                "{}'s setup command didn't finish ({e}), so Continuum wrote a small starter instead.",
                                s.name
                            );
                        }
                    }
                } else {
                    report.note = format!(
                        "{} isn't installed, so Continuum wrote a small {} starter; install it to run the project.",
                        missing.join(" and "),
                        s.name
                    );
                }
            }
            None => report.note = format!("Started from the {} starter.", s.name),
        }
        if !report.used_command {
            if let Err(e) = write_starter(root, s, vars) {
                report.note = format!("Couldn't write the starter: {e}");
            }
        }
    } else if let Some(o) = other {
        report.note = format!("The agents will set up {o}.");
    } else {
        report.note = "Started an empty project.".into();
    }
    emit("line", &report.note);
    if let Err(e) = write_project_notes(root, &vars.title, stack, other) {
        emit("line", &format!("Couldn't write AGENTS.md: {e}"));
    }
    let installed = crate::skills::install(root, skills);
    if installed > 0 {
        emit(
            "line",
            &format!("Installed {installed} skill(s) for Codex and Claude."),
        );
    }
    if let Some(line) = init_git(root, &vars.title).await {
        emit("line", &line);
    }
    report
}

/// Runs a stack's official command, streaming its output. A command that
/// creates its own folder runs in a temporary sibling folder; its result is
/// then moved into the project.
async fn run_scaffold(cmd: &Scaffold, vars: &Vars, root: &Path, emit: Emit) -> Result<(), String> {
    let program = discovery::find_on_path(cmd.program)
        .ok_or_else(|| format!("{} isn't on PATH", cmd.program))?;
    let args: Vec<String> = cmd.args.iter().map(|a| vars.fill(a)).collect();
    let temp = if cmd.creates_dir {
        let parent = root.parent().ok_or("the project folder has no parent")?;
        let t = parent.join(format!(".continuum-setup-{}", vars.name));
        let _ = std::fs::remove_dir_all(&t);
        std::fs::create_dir_all(&t).map_err(text)?;
        Some(t)
    } else {
        None
    };
    let cwd = temp.clone().unwrap_or_else(|| root.to_path_buf());
    let mut command = tokio::process::Command::new(&program);
    command
        .args(&args)
        .current_dir(&cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // Setup tools ask fewer questions, and print no colour codes, in CI.
        .env("CI", "1")
        .env("npm_config_yes", "true")
        .env("NO_COLOR", "1")
        .env("FORCE_COLOR", "0");
    continuum_agents::process::prepare_agent_command(&mut command, &program);
    let mut process = continuum_supervisor::SupervisedProcess::spawn(&mut command).map_err(text)?;
    let shown = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut readers = Vec::new();
    let child = process.child_mut();
    let outs: Vec<Box<dyn tokio::io::AsyncRead + Unpin + Send>> = [
        child
            .stdout
            .take()
            .map(|o| Box::new(o) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
        child
            .stderr
            .take()
            .map(|e| Box::new(e) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
    ]
    .into_iter()
    .flatten()
    .collect();
    for out in outs {
        let emit = emit.clone();
        let shown = shown.clone();
        readers.push(tokio::spawn(async move {
            let mut lines = BufReader::new(out).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                if shown.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < MAX_SETUP_LINES {
                    emit("line", &continuum_agents::process::excerpt(line, 300));
                }
            }
        }));
    }
    let outcome = tokio::time::timeout(SCAFFOLD_TIMEOUT, process.child_mut().wait()).await;
    // Whatever happened, nothing it started may keep running.
    let _ = process
        .terminate(continuum_supervisor::TerminationPolicy::quick())
        .await;
    for r in readers {
        let _ = r.await;
    }
    let result = match outcome {
        Ok(Ok(status)) if status.success() => Ok(()),
        Ok(Ok(status)) => Err(format!("it exited with {status}")),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("it took longer than 10 minutes".into()),
    };
    if let Some(t) = temp {
        let made = t.join(&vars.name);
        let moved = if result.is_ok() {
            move_children(&made, root)
        } else {
            Ok(())
        };
        let _ = std::fs::remove_dir_all(&t);
        moved?;
    }
    result
}

/// Moves everything in `from` into `to` (same file system).
fn move_children(from: &Path, to: &Path) -> Result<(), String> {
    let entries =
        std::fs::read_dir(from).map_err(|e| format!("the tool made no {}: {e}", from.display()))?;
    for entry in entries {
        let entry = entry.map_err(text)?;
        let target = to.join(entry.file_name());
        if std::fs::symlink_metadata(&target).is_ok() {
            continue;
        }
        std::fs::rename(entry.path(), target).map_err(text)?;
    }
    Ok(())
}

/// Empties a project folder Continuum created moments ago, after a setup
/// command failed half-way (nothing else has written there).
fn clear_folder(root: &Path) {
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            let path = entry.path();
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            let _ = if is_dir {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
        }
    }
}

/// Writes a stack's starter files; existing files are left alone.
pub fn write_starter(root: &Path, s: &Stack, vars: &Vars) -> std::io::Result<usize> {
    let mut written = 0;
    for (path, contents) in s.starter {
        let target = root.join(vars.fill(path));
        if target.exists() {
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&target, vars.fill(contents))?;
        written += 1;
    }
    Ok(written)
}

/// `AGENTS.md` (Codex) and `CLAUDE.md` (Claude Code, importing AGENTS.md).
/// A file a setup tool already wrote is kept, with Continuum's notes added.
pub fn write_project_notes(
    root: &Path,
    title: &str,
    stack: Option<&Stack>,
    other: Option<&str>,
) -> std::io::Result<()> {
    let notes = stack::agents_md(title, stack, other);
    let agents = root.join("AGENTS.md");
    match std::fs::read_to_string(&agents) {
        Ok(existing) => std::fs::write(&agents, format!("{}\n\n{notes}", existing.trim_end()))?,
        Err(_) => std::fs::write(&agents, notes)?,
    }
    let claude = root.join("CLAUDE.md");
    match std::fs::read_to_string(&claude) {
        Ok(existing) if existing.contains("@AGENTS.md") => {}
        Ok(existing) => {
            std::fs::write(&claude, format!("{}\n\n@AGENTS.md\n", existing.trim_end()))?
        }
        Err(_) => std::fs::write(&claude, stack::CLAUDE_MD)?,
    }
    Ok(())
}

/// Starts a local git repository with a first commit, unless the setup tool
/// already made one (then Continuum's files are committed on top). Never
/// pushes and never runs hooks. Returns a line for the setup log.
async fn init_git(root: &Path, title: &str) -> Option<String> {
    let git = discovery::find_on_path("git")?;
    let root = root.to_path_buf();
    let title = title.to_owned();
    tokio::task::spawn_blocking(move || {
        let run = |args: &[&str]| {
            std::process::Command::new(&git)
                .args([
                    "-c",
                    "user.name=Continuum",
                    "-c",
                    "user.email=continuum@localhost",
                    "-c",
                    "commit.gpgsign=false",
                    "-c",
                    "core.hooksPath=/dev/null",
                ])
                .args(args)
                .current_dir(&root)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
        };
        let fresh = !root.join(".git").exists();
        if fresh && !run(&["init", "-q"]) {
            return None;
        }
        run(&["add", "-A"]);
        let message = if fresh {
            format!("Start {title}")
        } else {
            "Add Continuum project notes and skills".to_owned()
        };
        let committed = run(&["commit", "-q", "--no-verify", "-m", &message]);
        Some(if fresh && committed {
            "Started a local git repository (nothing is pushed).".to_owned()
        } else if fresh {
            "Started a local git repository.".to_owned()
        } else {
            "Added the project notes to the setup tool's git repository.".to_owned()
        })
    })
    .await
    .ok()
    .flatten()
}

/// Copies files and folders the user picked into the project's `inputs/`,
/// where the project's agents can read them. Folders follow the same rules
/// as saved outputs: no links, no `.git`/`node_modules`, size limits.
#[tauri::command]
pub async fn project_add_inputs(
    state: State<'_, AppState>,
    project_id: String,
    paths: Vec<String>,
) -> CmdResult<Vec<String>> {
    let project = state
        .store
        .project(&ProjectId::new(&project_id))
        .map_err(|_| "That project no longer exists.".to_owned())?;
    let root = project.root.clone();
    tauri::async_runtime::spawn_blocking(move || copy_inputs(&root, &paths))
        .await
        .map_err(text)?
}

/// Copies picked files and folders into `<root>/inputs/`; returns their
/// paths relative to the project.
pub fn copy_inputs(root: &Path, paths: &[String]) -> CmdResult<Vec<String>> {
    let inputs = root.join("inputs");
    std::fs::create_dir_all(&inputs).map_err(text)?;
    let mut added = Vec::new();
    for p in paths {
        let from = PathBuf::from(p)
            .canonicalize()
            .map_err(|_| format!("{p} wasn't found"))?;
        let name = from
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| format!("{p} has no name"))?;
        let target = free_name(&inputs, &name);
        if from.is_dir() {
            crate::desk::copy_tree(&from, &target)?;
        } else {
            std::fs::copy(&from, &target).map_err(text)?;
        }
        added.push(
            target
                .strip_prefix(root)
                .map(|r| r.display().to_string())
                .unwrap_or(name),
        );
    }
    Ok(added)
}

/// `dir/name`, or `dir/name (2)`, … when taken.
fn free_name(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if std::fs::symlink_metadata(&first).is_err() {
        return first;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_owned(), format!(".{e}")),
        _ => (name.to_owned(), String::new()),
    };
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| std::fs::symlink_metadata(p).is_err())
        .unwrap_or(first)
}

/// Shows the project's folder in Finder.
#[tauri::command]
pub fn reveal_project(state: State<'_, AppState>, project_id: String) -> CmdResult<()> {
    let project = state
        .store
        .project(&ProjectId::new(&project_id))
        .map_err(|_| "That project no longer exists.".to_owned())?;
    std::process::Command::new("/usr/bin/open")
        .arg("-R")
        .arg(&project.root)
        .spawn()
        .map(|_| ())
        .map_err(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quiet() -> Emit {
        Arc::new(|_: &str, _: &str| {})
    }

    #[test]
    fn new_folders_get_a_free_name() {
        let dir = tempfile::tempdir().unwrap();
        let a = new_folder(dir.path(), "coffee").unwrap();
        let b = new_folder(dir.path(), "coffee").unwrap();
        assert_eq!(a.file_name().unwrap(), "coffee");
        assert_eq!(b.file_name().unwrap(), "coffee-2");
        std::fs::write(dir.path().join("notes.txt"), "x").unwrap();
        assert_eq!(
            free_name(dir.path(), "notes.txt"),
            dir.path().join("notes (2).txt")
        );
        assert_eq!(
            free_name(dir.path(), "fresh.txt"),
            dir.path().join("fresh.txt")
        );
    }

    #[tokio::test]
    async fn a_starter_project_gets_notes_skills_and_git() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("bloom-atlas");
        std::fs::create_dir(&root).unwrap();
        let vars = Vars::new("Bloom Atlas", "bloom-atlas");
        let skills = vec![crate::skills::SkillFile {
            name: "seo".to_owned(),
            md: "---\nname: seo\ndescription: d\n---\nBody\n".to_owned(),
            target: continuum_core::skills::Target::Both,
        }];
        let s = stack::find("static-site").unwrap();
        let report = setup_project(&root, &vars, Some(s), None, &skills, quiet()).await;
        assert!(!report.used_command);
        assert!(report.note.contains("starter"));
        let html = std::fs::read_to_string(root.join("index.html")).unwrap();
        assert!(html.contains("<title>Bloom Atlas</title>"));
        let agents = std::fs::read_to_string(root.join("AGENTS.md")).unwrap();
        assert!(agents.contains("# Bloom Atlas") && agents.contains("HTML, CSS & JavaScript"));
        assert!(std::fs::read_to_string(root.join("CLAUDE.md"))
            .unwrap()
            .starts_with("@AGENTS.md"));
        assert!(root.join(".agents/skills/seo/SKILL.md").is_file());
        assert!(root.join(".claude/skills/seo/SKILL.md").is_file());
        if discovery::find_on_path("git").is_some() {
            assert!(root.join(".git").is_dir(), "a local repository was started");
        }
    }

    #[tokio::test]
    async fn a_setup_tool_that_fails_leaves_a_clean_starter() {
        // A fake toolchain: a stack whose command exits with an error after
        // writing a half-made file.
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("p");
        std::fs::create_dir(&root).unwrap();
        static FAILING: Stack = Stack {
            id: "failing",
            name: "Failing",
            group: stack::StackGroup::Start,
            summary: "s",
            needs: &["sh"],
            scaffold: Some(Scaffold {
                program: "sh",
                args: &["-c", "echo half > half-made.txt; echo working; exit 3"],
                creates_dir: false,
            }),
            starter: &[("README.md", "# {title}\n")],
            conventions: stack::NO_CONVENTIONS,
            notes: "",
            skills: &[],
        };
        let lines = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let seen = lines.clone();
        let emit: Emit = Arc::new(move |_: &str, l: &str| seen.lock().unwrap().push(l.to_owned()));
        let report =
            setup_project(&root, &Vars::new("P", "p"), Some(&FAILING), None, &[], emit).await;
        assert!(!report.used_command);
        assert!(report.note.contains("didn't finish"), "{}", report.note);
        assert!(
            !root.join("half-made.txt").exists(),
            "the half-made setup was cleared"
        );
        assert!(root.join("README.md").is_file());
        assert!(
            lines.lock().unwrap().iter().any(|l| l == "working"),
            "its output was shown"
        );
    }

    #[tokio::test]
    async fn a_setup_tool_that_makes_its_own_folder_is_moved_into_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("p");
        std::fs::create_dir(&root).unwrap();
        static MAKES_DIR: Stack = Stack {
            id: "makes-dir",
            name: "Makes dir",
            group: stack::StackGroup::Start,
            summary: "s",
            needs: &["sh"],
            scaffold: Some(Scaffold {
                program: "sh",
                args: &["-c", "mkdir -p p/src && echo ok > p/src/main.txt"],
                creates_dir: true,
            }),
            starter: &[],
            conventions: stack::NO_CONVENTIONS,
            notes: "",
            skills: &[],
        };
        let report = setup_project(
            &root,
            &Vars::new("P", "p"),
            Some(&MAKES_DIR),
            None,
            &[],
            quiet(),
        )
        .await;
        assert!(report.used_command, "{}", report.note);
        assert_eq!(
            std::fs::read_to_string(root.join("src/main.txt")).unwrap(),
            "ok\n"
        );
        assert!(
            !dir.path().join(".continuum-setup-p").exists(),
            "the temporary folder is gone"
        );
    }

    #[test]
    fn picked_files_and_folders_land_in_inputs_without_links() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("project");
        std::fs::create_dir(&root).unwrap();
        let docs = dir.path().join("Reports");
        std::fs::create_dir(&docs).unwrap();
        std::fs::write(docs.join("q1.csv"), "a,b").unwrap();
        std::os::unix::fs::symlink("/etc/hosts", docs.join("hosts")).unwrap();
        std::fs::write(dir.path().join("notes.txt"), "hi").unwrap();
        let picked = vec![
            docs.display().to_string(),
            dir.path().join("notes.txt").display().to_string(),
            dir.path().join("notes.txt").display().to_string(),
        ];
        let added = copy_inputs(&root, &picked).unwrap();
        assert_eq!(
            added,
            vec!["inputs/Reports", "inputs/notes.txt", "inputs/notes (2).txt"]
        );
        assert!(root.join("inputs/Reports/q1.csv").is_file());
        assert!(
            !root.join("inputs/Reports/hosts").exists(),
            "links aren't copied"
        );
    }

    #[test]
    fn a_setup_tools_own_agents_md_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("AGENTS.md"), "# From the tool\n").unwrap();
        std::fs::write(dir.path().join("CLAUDE.md"), "Tool notes\n").unwrap();
        write_project_notes(dir.path(), "X", stack::find("nextjs"), None).unwrap();
        let agents = std::fs::read_to_string(dir.path().join("AGENTS.md")).unwrap();
        assert!(agents.starts_with("# From the tool") && agents.contains("Next.js"));
        let claude = std::fs::read_to_string(dir.path().join("CLAUDE.md")).unwrap();
        assert!(claude.starts_with("Tool notes") && claude.contains("@AGENTS.md"));
    }
}
