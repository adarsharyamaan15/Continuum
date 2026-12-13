//! General desktop work (ADR 0008): conversation-first tasks on files and
//! folders the user granted, without a code project.
//!
//! - Codex runs with the verified, grant-bounded profile
//!   (`continuum_agents::codex::desk`) and writes only to a private staging
//!   folder.
//! - Continuum performs every change to the user's files itself (saving an
//!   output, moving files) after re-checking the grants at that moment, and
//!   asks first before overwriting anything. Nothing is deleted.
//! - Revoking a grant blocks new access at once, stops running tasks that
//!   used it and discards their queued changes.

use continuum_agents::claude::desk::{self as claude_desk, ClaudeDeskPolicy};
use continuum_agents::claude::ClaudeCodeAdapter;
use continuum_agents::codex::desk::{self as codex_desk, DeskOutcome, DeskProfile, DeskProgress};
use continuum_agents::codex::CodexAdapter;
use continuum_agents::{discovery, AgentAdapter, Availability};
use continuum_core::capability::{evaluate, AuthMethod, SecurityRequirements};
use continuum_core::grant::{Access, AppGrant, Grant, GrantKind, Need};
use continuum_core::role::Role;
use continuum_core::router::{self, Candidate, PlannedStep, Route};
use continuum_storage::{
    DeskAction, DeskTask, NewStep, Seat, Store, TeamRun, TERMINAL_DESK_STATES,
};
use continuum_workspace::grants::{
    hard_linked_files, list_files, resolve_destination, resolve_existing,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, State};

/// Tells the window a desk task changed (a no-op in tests).
pub type Notifier = Arc<dyn Fn(&str) + Send + Sync>;

/// A notifier that emits the window event.
pub fn window_notifier(app: AppHandle) -> Notifier {
    Arc::new(move |task: &str| {
        let _ = app.emit(DESK_EVENT, json!({ "task_id": task }));
    })
}
use tokio::sync::{mpsc, watch};

use crate::state::AppState;

pub const DESK_EVENT: &str = "continuum-desk";
const MOVES_FILE: &str = "continuum-moves.json";
/// The coordinator's plan, written in its staging folder.
const PLAN_FILE: &str = "continuum-plan.json";
/// Notes a team step leaves for the steps after it.
const NOTES_FILE: &str = "continuum-notes.md";
/// `plan_key` of a team run's planning step.
const PLAN_KEY: &str = "plan";
/// An agent asks the orchestrator to pass part of a request to another
/// screen by writing this file; the user is asked before anything moves.
const HANDOFF_FILE: &str = "continuum-handoff.json";
/// A handoff chain longer than this is not offered again (no ping-pong).
const MAX_HANDOFF_DEPTH: usize = 3;
/// How often one step may be moved to another agent after a usage limit.
const MAX_REROUTES: usize = 2;
/// A usage window this full counts as used up: new work goes elsewhere
/// rather than provoking the provider's limit.
const USAGE_CEILING: f64 = 98.0;
const MAX_HANDOFF_CHARS: usize = 4_000;
const MAX_FILES_PER_GRANT: usize = 500;
const HARD_LINK_SCAN_LIMIT: usize = 20_000;
const MAX_EXTRACT_BYTES: u64 = 25 * 1024 * 1024;

pub const CODEX: &str = "codex";
pub const CLAUDE: &str = "claude-code";

type CmdResult<T> = Result<T, String>;

fn text<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// Runs desk tasks and keeps their cancel switches.
pub struct DeskManager {
    notifier: Notifier,
    store: Arc<Store>,
    root: PathBuf,
    codex: Arc<CodexAdapter>,
    claude: Arc<ClaudeCodeAdapter>,
    running: Mutex<HashMap<String, watch::Sender<bool>>>,
    /// Serializes team scheduling, so two steps finishing at once can't
    /// start the same next step twice.
    team_lock: Mutex<()>,
    /// What the orchestrator last learned about each agent: why it can't
    /// take work (if it can't), and until when that answer stands.
    health: Mutex<HashMap<String, Health>>,
}

#[derive(Clone)]
struct Health {
    reason: Option<String>,
    until: Instant,
}

/// What `run` asks of `start` once it returns.
enum Next {
    Done,
    /// The orchestrator moved the task to another screen: start it again.
    Restart,
}

/// The screens, their roles and whether their agents can take work: what
/// the orchestrator decides from.
struct Roster {
    seats: Vec<Seat>,
    roles: Vec<Option<Role>>,
    why: Vec<Option<String>>,
}

impl Roster {
    fn candidates(&self) -> Vec<Candidate<'_>> {
        self.seats
            .iter()
            .zip(&self.roles)
            .zip(&self.why)
            .map(|((s, r), w)| Candidate {
                seat_id: &s.id,
                label: &s.label,
                agent: &s.agent,
                role: r.as_ref(),
                unavailable: w.as_deref(),
            })
            .collect()
    }

    fn seat(&self, id: &str) -> Option<&Seat> {
        self.seats.iter().find(|s| s.id == id)
    }

    /// "Codex 2 · Researcher".
    fn title(&self, id: &str) -> String {
        self.candidates()
            .iter()
            .find(|c| c.seat_id == id)
            .map(Candidate::title)
            .unwrap_or_else(|| "a removed screen".into())
    }
}

impl DeskManager {
    pub fn new(
        notifier: Notifier,
        store: Arc<Store>,
        data_dir: &Path,
        codex: Arc<CodexAdapter>,
        claude: Arc<ClaudeCodeAdapter>,
    ) -> Self {
        // Nothing is ever re-run automatically after a restart.
        let _ = store.interrupt_unfinished_desk_tasks();
        let _ = store.interrupt_unfinished_team_runs();
        Self {
            notifier,
            store,
            root: data_dir.join("desk"),
            codex,
            claude,
            running: Mutex::new(HashMap::new()),
            team_lock: Mutex::new(()),
            health: Mutex::new(HashMap::new()),
        }
    }

    fn notify(&self, task: &str) {
        (self.notifier)(task);
    }

    fn event(&self, task: &str, kind: &str, payload: serde_json::Value) {
        let _ = self.store.append_desk_event(task, kind, &payload);
        self.notify(task);
    }

    fn task_dir(&self, task: &str) -> PathBuf {
        self.root.join(task)
    }

    /// Whether Codex can run desk work right now, and if not, why.
    async fn codex_blocker(&self) -> Option<String> {
        let Some(exe) = discovery::find_on_path("codex") else {
            return Some("Codex isn't installed.".into());
        };
        match discovery::version_of(&exe).await {
            Some(v) if codex_desk::version_supported(&v) => {}
            Some(v) => {
                return Some(format!(
                    "{v} hasn't been verified for desk work. Continuum only runs desk tasks on the Codex version whose file limits were tested (0.175)."
                ))
            }
            None => return Some("Couldn't read the Codex version.".into()),
        }
        match self.codex.availability().await {
            Availability::Available => None,
            other => Some(format!("Codex: {}", other.describe())),
        }
    }

    /// Whether Claude Code can run desk work right now, and if not, why.
    /// Only a Claude plan sign-in is accepted: never an API key.
    async fn claude_blocker(&self) -> Option<String> {
        let Some(exe) = discovery::find_on_path("claude") else {
            return Some(
                "Claude Code isn't installed. Install it from code.claude.com/docs/en/setup."
                    .into(),
            );
        };
        match discovery::version_of(&exe).await {
            Some(v) if claude_desk::version_supported(&v) => {}
            Some(v) => {
                return Some(format!(
                    "Claude Code {v} hasn't been verified for desk work (tested with 2.1)."
                ))
            }
            None => return Some("Couldn't read the Claude Code version.".into()),
        }
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let assurance = self.claude.assurance(&home).await;
        let eligibility = evaluate(
            &self.claude.descriptor().capabilities,
            &assurance,
            &SecurityRequirements::default(),
        );
        if eligibility.is_eligible() {
            None
        } else if matches!(assurance.auth, AuthMethod::NotSignedIn) {
            Some("Claude Code isn't signed in. Open Terminal, run `claude`, and sign in with your Claude plan.".into())
        } else {
            Some(format!(
                "Claude Code can't be used: {}",
                eligibility.blockers.join("; ")
            ))
        }
    }

    async fn blocker(&self, agent: &str) -> Option<String> {
        match agent {
            CODEX => self.codex_blocker().await,
            CLAUDE => self.claude_blocker().await,
            other => Some(format!("{other} can't run desk tasks.")),
        }
    }

    /// Why `agent` can't take work right now (not installed, an unverified
    /// version, not signed in, or a usage window used up), or `None`.
    /// Checked at most once a minute per agent; a usage-limit failure keeps
    /// the agent marked for longer.
    async fn unavailable(&self, agent: &str) -> Option<String> {
        let cached = self.health.lock().ok().and_then(|m| m.get(agent).cloned());
        if let Some(h) = cached {
            if Instant::now() < h.until {
                return h.reason;
            }
        }
        let reason = match self.blocker(agent).await {
            Some(r) => Some(r),
            None => self.usage_block(agent).await,
        };
        self.set_health(agent, reason.clone(), Duration::from_secs(60));
        reason
    }

    fn set_health(&self, agent: &str, reason: Option<String>, ttl: Duration) {
        if let Ok(mut m) = self.health.lock() {
            m.insert(
                agent.to_owned(),
                Health {
                    reason,
                    until: Instant::now() + ttl,
                },
            );
        }
    }

    /// The last answer `unavailable` gave, without checking again (for
    /// decisions that can't wait on a subprocess).
    fn known_unavailable(&self, agent: &str) -> Option<String> {
        self.health
            .lock()
            .ok()
            .and_then(|m| m.get(agent).and_then(|h| h.reason.clone()))
    }

    /// A usage window at or past the ceiling, from each CLI's own usage
    /// report (Claude Code's `/usage` makes no model call).
    async fn usage_block(&self, agent: &str) -> Option<String> {
        let readings = if agent == CLAUDE {
            self.claude.read_usage().await
        } else {
            self.codex.read_usage().await
        }
        .ok()?;
        readings
            .iter()
            .filter_map(|r| r.used_percent.map(|p| (r, p)))
            .find(|(_, p)| *p >= USAGE_CEILING)
            .map(|(r, p)| {
                let window = match r.window.as_str() {
                    "five_hour" => "5-hour",
                    "weekly" => "weekly",
                    w if w.starts_with("weekly_") => "weekly model",
                    other => other,
                };
                format!("its {window} usage is {}% used.", p.round())
            })
    }

    fn roster(&self, why: impl Fn(&str) -> Option<String>) -> Result<Roster, String> {
        let seats = self.store.seats().map_err(text)?;
        let mut roles = Vec::new();
        let mut reasons = Vec::new();
        for seat in &seats {
            roles.push(match &seat.role_id {
                Some(id) => self.store.role(id).map_err(text)?,
                None => None,
            });
            reasons.push(why(&seat.agent));
        }
        Ok(Roster {
            seats,
            roles,
            why: reasons,
        })
    }

    /// The roster with both agents checked now (cached for a minute).
    async fn live_roster(&self) -> Result<Roster, String> {
        let (codex, claude) = tokio::join!(self.unavailable(CODEX), self.unavailable(CLAUDE));
        self.roster(|a| {
            if a == CLAUDE {
                claude.clone()
            } else {
                codex.clone()
            }
        })
    }

    /// Checks both agents in the background, so the orchestrator already
    /// knows about them when the first request arrives.
    pub fn warm(self: &Arc<Self>) {
        let me = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            let _ = me.live_roster().await;
        });
    }

    /// The roster for routing a new request: what's known (refreshed in the
    /// background when it's over a minute old), or a live check the first
    /// time. A stale answer is safe: each task checks its agent again right
    /// before it runs, and moves or asks if the agent can't take it.
    async fn routing_roster(self: &Arc<Self>) -> Result<Roster, String> {
        let known = self
            .health
            .lock()
            .map(|m| m.contains_key(CODEX) && m.contains_key(CLAUDE))
            .unwrap_or(false);
        if known {
            self.warm();
            return self.known_roster();
        }
        self.live_roster().await
    }

    /// The roster from what is already known (no subprocess).
    fn known_roster(&self) -> Result<Roster, String> {
        self.roster(|a| self.known_unavailable(a))
    }

    /// The orchestrator's first look at a request sent to one screen: run
    /// it there, or ask the user about handing it to a better screen or to
    /// the whole team.
    pub fn route_new(self: &Arc<Self>, task_id: String) {
        let me = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            if let Err(e) = me.route_task(&task_id).await {
                let _ = me.store.set_desk_state(&task_id, "failed", Some(&e));
            }
            me.notify(&task_id);
        });
    }

    async fn route_task(self: &Arc<Self>, id: &str) -> Result<(), String> {
        let task = self.store.desk_task(id).map_err(text)?;
        let roster = self.routing_roster().await?;
        // "Claude, …" names the agent outright: no second-guessing.
        let decision = match &task.seat_id {
            Some(seat) if addressed_agent(&task.request).is_none() => {
                router::route(&task.request, seat, &roster.candidates())
            }
            _ => Route::Proceed,
        };
        self.apply_route(&task, &roster, decision, "orchestrator")
    }

    fn apply_route(
        self: &Arc<Self>,
        task: &DeskTask,
        roster: &Roster,
        decision: Route,
        origin: &str,
    ) -> Result<(), String> {
        let from = task.seat_id.clone().unwrap_or_default();
        match decision {
            Route::Proceed => {
                self.event(
                    &task.id,
                    "routed",
                    json!({ "to_seat": task.seat_id, "to_title": roster.title(&from) }),
                );
                if self
                    .store
                    .set_desk_state(&task.id, "queued", None)
                    .map_err(text)?
                {
                    self.start(self.store.desk_task(&task.id).map_err(text)?);
                }
            }
            Route::Seat { to, reason } => {
                self.store
                    .set_desk_state(&task.id, "handoff", Some(&reason))
                    .map_err(text)?;
                self.event(
                    &task.id,
                    "handoff",
                    json!({
                        "suggest": "seat", "origin": origin,
                        "to_seat": to, "to_title": roster.title(&to),
                        "from_seat": from, "from_title": roster.title(&from),
                        "reason": reason,
                    }),
                );
            }
            Route::Team { reason } => {
                self.store
                    .set_desk_state(&task.id, "handoff", Some(&reason))
                    .map_err(text)?;
                self.event(
                    &task.id,
                    "handoff",
                    json!({
                        "suggest": "team", "origin": origin,
                        "from_seat": from, "from_title": roster.title(&from),
                        "reason": reason,
                    }),
                );
            }
        }
        Ok(())
    }

    /// The user's answer to a handoff the orchestrator or an agent
    /// suggested: `accept` (hand it over), `keep` (run it where it is, or
    /// for an agent's suggestion, don't hand it over) or `team`.
    pub fn decide_handoff(self: &Arc<Self>, id: &str, choice: &str) -> Result<String, String> {
        let task = self.store.desk_task(id).map_err(text)?;
        if task.state != "handoff" {
            return Err("This was already answered.".into());
        }
        let offer = self
            .store
            .desk_events(id)
            .map_err(text)?
            .into_iter()
            .rev()
            .find(|e| e.kind == "handoff")
            .map(|e| e.payload)
            .ok_or("There's no handoff to answer.")?;
        let suggest = offer["suggest"].as_str().unwrap_or("seat");
        let from_agent = offer["origin"].as_str() == Some("agent");
        match (choice, suggest) {
            ("accept", "seat") => {
                let to = offer["to_seat"].as_str().unwrap_or_default();
                let seat = self
                    .store
                    .seat(to)
                    .map_err(text)?
                    .ok_or("That screen was removed.")?;
                self.store
                    .route_desk_task(id, &seat.id, &seat.agent, seat.role_id.as_deref(), "queued")
                    .map_err(text)?;
                self.event(
                    id,
                    "handoff_answered",
                    json!({ "choice": "accept", "to_seat": seat.id }),
                );
                self.start(self.store.desk_task(id).map_err(text)?);
                Ok(format!("Handed to {}.", seat.label))
            }
            ("accept" | "team", "team") | ("team", _) => {
                let preferred = task.seat_id.clone().unwrap_or_default();
                let team = self.start_team(&task.request, &preferred, &task.grant_ids)?;
                self.store
                    .set_desk_state(id, "handed_off", Some("Sent to the team."))
                    .map_err(text)?;
                self.event(
                    id,
                    "handoff_answered",
                    json!({ "choice": "team", "team": team.id }),
                );
                Ok("Sent to the team.".into())
            }
            ("keep", _) if from_agent => {
                self.store
                    .set_desk_state(id, "cancelled", Some("Not handed over."))
                    .map_err(text)?;
                self.event(id, "handoff_answered", json!({ "choice": "keep" }));
                Ok("Not handed over.".into())
            }
            ("keep", _) => {
                self.store
                    .set_desk_state(id, "queued", None)
                    .map_err(text)?;
                self.event(id, "handoff_answered", json!({ "choice": "keep" }));
                self.start(self.store.desk_task(id).map_err(text)?);
                Ok("Kept where you sent it.".into())
            }
            _ => Err(format!("{choice} isn't an answer to this handoff.")),
        }
    }

    /// What the orchestrator would do with a request, from what it already
    /// knows (no subprocess): for the console hint and code projects.
    pub fn preview_route(&self, request: &str, seat: &str) -> Result<serde_json::Value, String> {
        let roster = self.known_roster()?;
        let decision = if addressed_agent(request).is_some() {
            Route::Proceed
        } else {
            router::route(request, seat, &roster.candidates())
        };
        Ok(match decision {
            Route::Proceed => json!({ "suggest": "none" }),
            Route::Seat { to, reason } => json!({
                "suggest": "seat", "to_seat": to, "to_title": roster.title(&to), "reason": reason,
            }),
            Route::Team { reason } => json!({ "suggest": "team", "reason": reason }),
        })
    }

    /// A task whose agent can't run when it's due to start. Team steps move
    /// to the best screen that can run (the orchestrator assigns team work
    /// itself); a solo task asks the user, once.
    async fn when_unavailable(
        self: &Arc<Self>,
        task: &DeskTask,
        reason: &str,
    ) -> Result<Next, String> {
        let roster = self.live_roster().await?;
        let candidates = roster.candidates();
        let here = task.seat_id.clone().unwrap_or_default();
        let label = roster
            .seat(&here)
            .map(|s| s.label.clone())
            .unwrap_or_else(|| agent_name(&task.agent).into());
        if task.team_id.is_some() {
            let is_plan = task.plan_key.as_deref() == Some(PLAN_KEY);
            let target = if is_plan {
                router::coordinator(&candidates, &here).map(|c| c.seat_id.to_owned())
            } else {
                let none: Vec<String> = Vec::new();
                router::assign(
                    &[PlannedStep {
                        key: task.plan_key.as_deref().unwrap_or("step"),
                        text: task.request.clone(),
                        seat: &here,
                        depends_on: &none,
                    }],
                    &candidates,
                )
                .first()
                .map(|a| a.seat.clone())
            };
            if let Some(to) = target.filter(|t| t != &here) {
                if let Some(seat) = roster.seat(&to) {
                    let role = if is_plan {
                        Some("builtin:project-coordinator")
                    } else {
                        seat.role_id.as_deref()
                    };
                    self.store
                        .route_desk_task(&task.id, &seat.id, &seat.agent, role, "queued")
                        .map_err(text)?;
                    self.event(
                        &task.id,
                        "rerouted",
                        json!({
                            "from_seat": here, "to_seat": seat.id, "to_title": roster.title(&seat.id),
                            "reason": format!("{label} can't take work right now: {reason}"),
                        }),
                    );
                    return Ok(Next::Restart);
                }
            }
        } else if task.seat_id.is_some() && !self.user_kept(&task.id) {
            let decision = router::route(&task.request, &here, &candidates);
            if decision != Route::Proceed {
                self.apply_route(task, &roster, decision, "orchestrator")?;
                return Ok(Next::Done);
            }
        }
        // Nobody can take it: it waits, and the user can reassign it.
        self.store
            .set_desk_state(&task.id, "waiting_agent", Some(reason))
            .map_err(text)?;
        Ok(Next::Done)
    }

    /// Whether the user already chose to keep this task where it was.
    fn user_kept(&self, id: &str) -> bool {
        self.store
            .desk_events(id)
            .map(|events| {
                events
                    .iter()
                    .any(|e| e.kind == "handoff_answered" && e.payload["choice"] == "keep")
            })
            .unwrap_or(false)
    }

    /// After a usage limit stopped a step mid-run: the screen that should
    /// take it over (a different agent's), if any. Team steps move at once;
    /// a solo task gets a handoff suggestion.
    fn after_limit(self: &Arc<Self>, done: &DeskTask) -> Option<DeskTask> {
        let roster = self.known_roster().ok()?;
        let candidates = roster.candidates();
        let here = done.seat_id.clone().unwrap_or_default();
        let label = roster
            .seat(&here)
            .map(|s| s.label.clone())
            .unwrap_or_else(|| agent_name(&done.agent).into());
        let reason = format!(
            "{label} hit its usage limit: {}",
            done.detail.clone().unwrap_or_default()
        );
        if done.team_id.is_none() {
            if done.seat_id.is_some() {
                let decision = router::route(&done.request, &here, &candidates);
                if let Route::Seat { to, .. } = decision {
                    let _ = self.store.route_desk_task(
                        &done.id,
                        &here,
                        &done.agent,
                        done.role_id.as_deref(),
                        "handoff",
                    );
                    let _ =
                        self.apply_route(done, &roster, Route::Seat { to, reason }, "orchestrator");
                }
            }
            return None;
        }
        let rerouted = self
            .store
            .desk_events(&done.id)
            .map(|e| e.iter().filter(|e| e.kind == "rerouted").count())
            .unwrap_or(0);
        if rerouted >= MAX_REROUTES {
            return None;
        }
        let none: Vec<String> = Vec::new();
        let assigned = router::assign(
            &[PlannedStep {
                key: done.plan_key.as_deref().unwrap_or("step"),
                text: done.request.clone(),
                seat: &here,
                depends_on: &none,
            }],
            &candidates,
        );
        let to = assigned.first().map(|a| a.seat.clone())?;
        let seat = roster.seat(&to)?;
        if seat.agent == done.agent {
            return None;
        }
        let role = if done.plan_key.as_deref() == Some(PLAN_KEY) {
            Some("builtin:project-coordinator")
        } else {
            seat.role_id.as_deref()
        };
        self.store
            .route_desk_task(&done.id, &seat.id, &seat.agent, role, "queued")
            .ok()?;
        self.event(
            &done.id,
            "rerouted",
            json!({ "from_seat": here, "to_seat": seat.id, "to_title": roster.title(&seat.id), "reason": reason }),
        );
        self.store.desk_task(&done.id).ok()
    }

    /// Starts a queued task in the background.
    pub fn start(self: &Arc<Self>, task: DeskTask) {
        let (cancel_tx, cancel_rx) = watch::channel(false);
        if let Ok(mut running) = self.running.lock() {
            running.insert(task.id.clone(), cancel_tx);
        }
        let me = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            let id = task.id.clone();
            let outcome = me.run(task, cancel_rx).await;
            if let Ok(mut running) = me.running.lock() {
                running.remove(&id);
            }
            match outcome {
                Ok(Next::Restart) => {
                    me.notify(&id);
                    if let Ok(t) = me.store.desk_task(&id) {
                        me.start(t);
                    }
                    return;
                }
                Ok(Next::Done) => {}
                Err(e) => {
                    let _ = me.store.set_desk_state(&id, "failed", Some(&e));
                }
            }
            me.notify(&id);
            // A usage limit hit mid-run: the agent is marked used up for a
            // while, and the orchestrator moves the work to one that isn't.
            if let Ok(done) = me.store.desk_task(&id) {
                let limited = done.state == "failed"
                    && done
                        .detail
                        .as_deref()
                        .map(router::is_limit_failure)
                        .unwrap_or(false);
                if limited {
                    me.set_health(
                        &done.agent,
                        Some("it reported a usage limit.".into()),
                        Duration::from_secs(15 * 60),
                    );
                    if let Some(next) = me.after_limit(&done) {
                        me.notify(&id);
                        me.start(next);
                        return;
                    }
                    me.notify(&id);
                }
            }
            // Team steps: read the plan, or hand results to the next steps.
            if let Ok(done) = me.store.desk_task(&id) {
                if let Some(team) = done.team_id.clone() {
                    if done.plan_key.as_deref() == Some(PLAN_KEY) {
                        me.on_plan_done(&team, &done);
                    } else {
                        me.advance_team(&team);
                    }
                }
            }
        });
    }

    async fn run(
        self: &Arc<Self>,
        task: DeskTask,
        cancel: watch::Receiver<bool>,
    ) -> Result<Next, String> {
        let id = task.id.clone();
        let agent = task.agent.clone();
        if let Some(reason) = self.unavailable(&agent).await {
            return self.when_unavailable(&task, &reason).await;
        }
        let exe_name = if agent == CLAUDE { "claude" } else { "codex" };
        let exe = discovery::find_on_path(exe_name).ok_or("The agent isn't installed.")?;
        if !self
            .store
            .set_desk_state(&id, "running", None)
            .map_err(text)?
        {
            return Ok(Next::Done); // cancelled before it started
        }
        // Grants are re-read now: anything revoked since the request is out.
        let grants: Vec<Grant> = self
            .store
            .active_grants()
            .map_err(text)?
            .into_iter()
            .filter(|g| task.grant_ids.contains(&g.id))
            .collect();
        let dir = self.task_dir(&id);
        let out = dir.join("out");
        let inputs = dir.join("inputs");
        std::fs::create_dir_all(&out).map_err(text)?;
        std::fs::create_dir_all(&inputs).map_err(text)?;
        let out = out.canonicalize().map_err(text)?;
        let inputs = inputs.canonicalize().map_err(text)?;
        self.store.set_desk_staging(&id, &out).map_err(text)?;

        let mut readable = Vec::new();
        let mut denied = Vec::new();
        let mut extracted = Vec::new();
        let mut notes = Vec::new();
        for grant in grants.iter().filter(|g| g.allows(Need::Send)) {
            let (links, complete) =
                hard_linked_files(&grant.path, HARD_LINK_SCAN_LIMIT).map_err(text)?;
            if !complete {
                notes.push(format!(
                    "{} is too large to check fully, so it wasn't shared.",
                    grant.path.display()
                ));
                continue;
            }
            if grant.kind == GrantKind::File && !links.is_empty() {
                notes.push(format!(
                    "{} has other hard links, so it wasn't shared.",
                    grant.path.display()
                ));
                continue;
            }
            denied.extend(links);
            readable.push(grant.path.clone());
            for file in list_files(&grant.path, MAX_FILES_PER_GRANT).map_err(text)? {
                if denied.contains(&file) {
                    continue;
                }
                if let Some(text_copy) = extract_text(&grants, &file, &inputs).await {
                    extracted.push((file, text_copy));
                }
            }
        }
        readable.push(inputs.clone());
        // A team step can read its prerequisites' outputs (Continuum's own
        // staging folders) and is told what they reported.
        let is_plan = task.plan_key.as_deref() == Some(PLAN_KEY);
        let context = match &task.team_id {
            Some(team) if !is_plan => {
                let (section, dirs) = self.team_context(team, &task)?;
                readable.extend(dirs);
                Some((section, "Your step:"))
            }
            // Work another screen handed over: its results come along.
            None if !task.depends_on.is_empty() => {
                let (section, dirs) = self.handoff_context(&task)?;
                readable.extend(dirs);
                Some((section, "What you're asked to do:"))
            }
            _ => None,
        };
        // A solo task learns which other screens exist, so the agent can ask
        // the orchestrator to pass on work that belongs to another role.
        let others = if task.team_id.is_none() && self.handoff_depth(&task) < MAX_HANDOFF_DEPTH {
            self.other_screens(&task)?
        } else {
            None
        };
        for note in &notes {
            self.event(&id, "note", json!({ "text": note }));
        }
        let modifiable: Vec<&Grant> = grants
            .iter()
            .filter(|g| g.allows(Need::Modify) && g.kind == GrantKind::Folder)
            .collect();
        let role_brief = match &task.role_id {
            Some(role) => self.store.role(role).map_err(text)?.map(|r| r.brief()),
            None => None,
        };
        let prompt = if is_plan {
            self.build_plan_prompt(&task.request, &grants, &extracted)?
        } else {
            build_prompt(
                &task.request,
                role_brief.as_deref(),
                context.as_ref().map(|(s, h)| (s.as_str(), *h)),
                others.as_deref(),
                &grants,
                &extracted,
                &modifiable,
                &out,
            )
        };
        self.event(
            &id,
            "started",
            json!({
                "agent": agent,
                "readable": readable,
                "denied": denied,
                "writable": out,
            }),
        );

        let (tx, mut rx) = mpsc::channel::<DeskProgress>(64);
        let run = async {
            if agent == CLAUDE {
                let policy = ClaudeDeskPolicy {
                    readable,
                    denied,
                    staging: out.clone(),
                };
                claude_desk::run(&exe, &policy, &prompt, tx, cancel).await
            } else {
                let profile = DeskProfile {
                    readable,
                    denied,
                    writable: out.clone(),
                };
                codex_desk::run(&exe, &profile, &prompt, tx, cancel).await
            }
        };
        let forward = async {
            while let Some(p) = rx.recv().await {
                let (kind, payload) = match p {
                    DeskProgress::Started { thread } => ("thread", json!({ "thread": thread })),
                    DeskProgress::Message(text) => ("message", json!({ "text": text })),
                    DeskProgress::Command { command, exit_code } => (
                        "command",
                        json!({ "command": command, "exit_code": exit_code }),
                    ),
                    DeskProgress::FileChange(paths) => ("file_change", json!({ "paths": paths })),
                    DeskProgress::Unexpected(kind) => ("unexpected", json!({ "item": kind })),
                    DeskProgress::Refused {
                        tool,
                        target,
                        reason,
                    } => (
                        "refused_access",
                        json!({ "tool": tool, "target": target, "reason": reason }),
                    ),
                    DeskProgress::Error(text) => ("error", json!({ "text": text })),
                    DeskProgress::Finished { usage } => ("finished", json!({ "usage": usage })),
                };
                self.event(&id, kind, payload);
            }
        };
        let (outcome, ()) = tokio::join!(run, forward);
        match outcome {
            DeskOutcome::Cancelled { verified } => {
                let detail = if verified {
                    "Stopped. The agent and everything it started have exited."
                } else {
                    "Stopped, but Continuum couldn't confirm every agent process exited."
                };
                self.store
                    .set_desk_state(&id, "cancelled", Some(detail))
                    .map_err(text)?;
            }
            DeskOutcome::Failed(reason) => {
                self.store
                    .set_desk_state(&id, "failed", Some(&reason))
                    .map_err(text)?;
            }
            DeskOutcome::Completed { last_message } => {
                if let Some(m) = &last_message {
                    self.store.set_desk_result(&id, m).map_err(text)?;
                }
                // A task cancelled at the last moment doesn't get its changes applied.
                if self.store.desk_task(&id).map_err(text)?.state != "running" {
                    return Ok(Next::Done);
                }
                if is_plan {
                    // The plan is read once this step has finished.
                } else if task.team_id.is_some() {
                    // Only the team's final step saves files for the user;
                    // moves wait until the whole team has finished, so no
                    // step loses a file another is still reading.
                    let is_final = self.is_final_step(&task);
                    self.collect_outputs_with(&id, &out, is_final, false)?;
                    let files = output_names(&out);
                    self.event(&id, "outputs", json!({ "files": files, "folder": out }));
                } else {
                    self.collect_outputs(&id, &out)?;
                }
                self.store
                    .set_desk_state(&id, "completed", None)
                    .map_err(text)?;
                if task.team_id.is_none() {
                    self.take_agent_handoff(&task, &out)?;
                }
            }
        }
        Ok(Next::Done)
    }

    /// How many screens handed this work on before it got here.
    fn handoff_depth(&self, task: &DeskTask) -> usize {
        let mut depth = 0;
        let mut next = task.depends_on.first().cloned();
        while let Some(id) = next {
            depth += 1;
            if depth >= MAX_HANDOFF_DEPTH {
                break;
            }
            next = self
                .store
                .desk_task(&id)
                .ok()
                .and_then(|t| t.depends_on.first().cloned());
        }
        depth
    }

    /// The other screens a solo task's agent may hand work to.
    fn other_screens(&self, task: &DeskTask) -> Result<Option<String>, String> {
        let Some(here) = &task.seat_id else {
            return Ok(None);
        };
        let roster = self.known_roster()?;
        let mut lines = Vec::new();
        for c in roster.candidates() {
            if c.seat_id == here || c.unavailable.is_some() {
                continue;
            }
            lines.push(match c.role {
                Some(r) => format!("- \"{}\" — {}: {}", c.label, r.name, r.summary),
                None => format!("- \"{}\" — general", c.label),
            });
        }
        Ok((!lines.is_empty()).then(|| lines.join("\n")))
    }

    /// What a screen is told about work handed to it: the earlier screen's
    /// request, summary, notes and files (which it may read).
    fn handoff_context(&self, task: &DeskTask) -> Result<(String, Vec<PathBuf>), String> {
        let roster = self.known_roster()?;
        let mut p = String::from(
            "Continuum's orchestrator handed you this work from another agent screen, with the user's approval.\n",
        );
        let mut dirs = Vec::new();
        for dep in &task.depends_on {
            let Ok(u) = self.store.desk_task(dep) else {
                continue;
            };
            let from = roster.title(u.seat_id.as_deref().unwrap_or_default());
            p.push_str(&format!(
                "\nThe user asked {from}:\n{}\n",
                continuum_context::trim(&u.request, MAX_HANDOFF_CHARS)
            ));
            describe_upstream(&u, &format!("What {from} reported"), &mut p, &mut dirs);
        }
        Ok((p, dirs))
    }

    /// Reads an agent's request to pass work on (`continuum-handoff.json`)
    /// and turns it into a suggestion the user answers on screen. Nothing
    /// runs until they accept.
    fn take_agent_handoff(&self, from: &DeskTask, out: &Path) -> Result<(), String> {
        #[derive(Deserialize)]
        struct HandoffFile {
            to: String,
            task: String,
            #[serde(default)]
            reason: String,
        }
        let path = out.join(HANDOFF_FILE);
        let small = path
            .metadata()
            .map(|m| m.len() <= 64 * 1024)
            .unwrap_or(false);
        let Some(raw) = small.then(|| std::fs::read_to_string(&path).ok()).flatten() else {
            return Ok(());
        };
        let Ok(asked) = serde_json::from_str::<HandoffFile>(&raw) else {
            self.event(
                &from.id,
                "note",
                json!({ "text": "The agent asked to hand work on, but its handoff note couldn't be read." }),
            );
            return Ok(());
        };
        let roster = self.known_roster()?;
        let wanted = asked.to.trim().trim_matches('"').to_lowercase();
        let Some(seat) = roster
            .seats
            .iter()
            .find(|s| s.id == asked.to.trim() || s.label.to_lowercase() == wanted)
        else {
            self.event(
                &from.id,
                "note",
                json!({ "text": format!("The agent asked to hand work to “{}”, but there's no such screen.", asked.to.trim()) }),
            );
            return Ok(());
        };
        let work = asked.task.trim();
        if work.is_empty() || from.seat_id.as_deref() == Some(seat.id.as_str()) {
            return Ok(());
        }
        let work = continuum_context::trim(work, 8_000);
        let reason = continuum_context::trim(asked.reason.trim(), 300);
        let from_title = roster.title(from.seat_id.as_deref().unwrap_or_default());
        let to_title = roster.title(&seat.id);
        let created = self
            .store
            .create_desk_task(
                &work,
                &seat.agent,
                "handoff",
                &from.grant_ids,
                Some(&reason),
            )
            .map_err(text)?;
        self.store
            .set_desk_assignment(&created.id, Some(&seat.id), seat.role_id.as_deref())
            .map_err(text)?;
        self.store
            .set_desk_depends_on(&created.id, std::slice::from_ref(&from.id))
            .map_err(text)?;
        self.event(
            &created.id,
            "handoff",
            json!({
                "suggest": "seat", "origin": "agent",
                "to_seat": seat.id, "to_title": to_title,
                "from_seat": from.seat_id, "from_title": from_title, "from_task": from.id,
                "reason": reason,
            }),
        );
        self.event(
            &from.id,
            "handed_on",
            json!({ "to_seat": seat.id, "to_title": to_title, "task": work }),
        );
        Ok(())
    }

    /// Turns what Codex left in the staging folder into actions: files to
    /// save, and moves to apply. Routine ones (no overwrite, clear
    /// destination) are applied at once; the rest wait for the user.
    fn collect_outputs(&self, id: &str, out: &Path) -> Result<(), String> {
        self.collect_outputs_with(id, out, true, true)
    }

    /// `saves`: offer the output files for saving. `auto_moves`: apply
    /// routine moves now (team steps defer them to the end of the run).
    fn collect_outputs_with(
        &self,
        id: &str,
        out: &Path,
        saves: bool,
        auto_moves: bool,
    ) -> Result<(), String> {
        let grants = self.store.active_grants().map_err(text)?;
        let modifiable: Vec<&Grant> = grants
            .iter()
            .filter(|g| g.allows(Need::Modify) && g.kind == GrantKind::Folder)
            .collect();
        let mut entries: Vec<_> = std::fs::read_dir(out)
            .map_err(text)?
            .filter_map(Result::ok)
            .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
            .collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == MOVES_FILE {
                self.propose_moves(id, &entry.path(), &grants, auto_moves)?;
                continue;
            }
            if name == NOTES_FILE || name == PLAN_FILE || name == HANDOFF_FILE || !saves {
                continue;
            }
            let dest = (modifiable.len() == 1).then(|| modifiable[0].path.join(&name));
            let overwrite = dest.as_ref().map(|d| d.exists()).unwrap_or(false);
            let action = self
                .store
                .propose_desk_action(
                    id,
                    "save",
                    &json!({ "from": entry.path(), "to": dest, "name": name, "overwrite": overwrite }),
                    overwrite || dest.is_none(),
                )
                .map_err(text)?;
            if !action.needs_approval {
                let _ = self.apply(action.id, None);
            }
        }
        Ok(())
    }

    fn propose_moves(
        &self,
        id: &str,
        file: &Path,
        grants: &[Grant],
        auto_apply: bool,
    ) -> Result<(), String> {
        #[derive(Deserialize)]
        struct Moves {
            moves: Vec<Move>,
        }
        #[derive(Deserialize)]
        struct Move {
            from: PathBuf,
            to: PathBuf,
        }
        let parsed: Result<Moves, _> = std::fs::read_to_string(file)
            .map_err(text)
            .and_then(|t| serde_json::from_str(&t).map_err(text));
        let moves = match parsed {
            Ok(m) => m.moves,
            Err(e) => {
                self.event(
                    id,
                    "note",
                    json!({ "text": format!("Codex's list of file moves couldn't be read: {e}") }),
                );
                return Ok(());
            }
        };
        let mut auto = Vec::new();
        for m in moves.into_iter().take(1000) {
            let check = resolve_existing(grants, &m.from, Need::Modify)
                .map_err(text)
                .and_then(|from| {
                    // The destination folder may not exist yet: it must be
                    // inside a grant that allows changes.
                    let parent = m.to.parent().map(Path::to_path_buf).unwrap_or_default();
                    let folder_ok = grants
                        .iter()
                        .any(|g| g.allows(Need::Modify) && normalize(&parent).starts_with(&g.path));
                    if !folder_ok {
                        return Err(format!(
                            "{} isn't in a folder you allowed Continuum to change",
                            m.to.display()
                        ));
                    }
                    Ok(from)
                });
            match check {
                Ok(from) => {
                    let to = normalize(&m.to);
                    let overwrite = to.exists();
                    let action = self
                        .store
                        .propose_desk_action(
                            id,
                            "move",
                            &json!({ "from": from, "to": to, "overwrite": overwrite }),
                            overwrite,
                        )
                        .map_err(text)?;
                    if !overwrite {
                        auto.push(action.id);
                    }
                }
                Err(reason) => {
                    self.event(
                        id,
                        "refused",
                        json!({ "from": m.from, "to": m.to, "reason": reason }),
                    );
                }
            }
        }
        if auto_apply {
            for action in auto {
                let _ = self.apply(action, None);
            }
        }
        Ok(())
    }

    /// Applies a proposed action after re-checking the grants as they are
    /// now. `dest_folder` supplies a folder for a save that had none.
    pub fn apply(&self, action_id: i64, dest_folder: Option<PathBuf>) -> Result<String, String> {
        let action = self.store.desk_action(action_id).map_err(text)?;
        if action.state != "proposed" {
            return Err("That change was already handled.".into());
        }
        let grants = self.store.active_grants().map_err(text)?;
        let result = match action.kind.as_str() {
            "save" => self.apply_save(&action, &grants, dest_folder),
            "move" => apply_move(&action, &grants),
            other => Err(format!("unknown action {other}")),
        };
        match &result {
            Ok(outcome) => {
                self.store
                    .settle_desk_action(action_id, "applied", outcome)
                    .map_err(text)?;
                self.event(
                    &action.task_id,
                    "applied",
                    json!({ "action": action_id, "outcome": outcome }),
                );
            }
            Err(reason) => {
                self.store
                    .settle_desk_action(action_id, "failed", reason)
                    .map_err(text)?;
                self.event(
                    &action.task_id,
                    "action_failed",
                    json!({ "action": action_id, "reason": reason }),
                );
            }
        }
        result
    }

    fn apply_save(
        &self,
        action: &DeskAction,
        grants: &[Grant],
        dest_folder: Option<PathBuf>,
    ) -> Result<String, String> {
        let from = PathBuf::from(action.payload["from"].as_str().unwrap_or_default());
        let name = action.payload["name"].as_str().unwrap_or_default();
        let chose_folder = dest_folder.is_some();
        let to = match (dest_folder, action.payload["to"].as_str()) {
            (Some(folder), _) => folder.join(name),
            (None, Some(to)) => PathBuf::from(to),
            (None, None) => return Err("Choose a folder to save it in.".into()),
        };
        // The source must be this task's own staging output.
        let staging = self.task_dir(&action.task_id).join("out");
        let from_real = from.canonicalize().map_err(text)?;
        if !from_real.starts_with(staging.canonicalize().map_err(text)?) {
            return Err("That file isn't one Continuum produced for this task.".into());
        }
        // Only the exact overwrite the user was shown can be approved.
        let approved_overwrite =
            !chose_folder && action.payload["overwrite"].as_bool() == Some(true);
        let dest = resolve_destination(grants, &to, Need::Modify).map_err(text)?;
        if dest.exists() && !approved_overwrite {
            return Err(format!(
                "{} already exists; it wasn't overwritten.",
                dest.display()
            ));
        }
        std::fs::copy(&from_real, &dest).map_err(text)?;
        Ok(format!("Saved {}", dest.display()))
    }

    pub fn discard(&self, action_id: i64, why: &str) -> Result<(), String> {
        let action = self.store.desk_action(action_id).map_err(text)?;
        if self
            .store
            .settle_desk_action(action_id, "discarded", why)
            .map_err(text)?
        {
            self.event(
                &action.task_id,
                "discarded",
                json!({ "action": action_id, "reason": why }),
            );
        }
        Ok(())
    }

    pub fn cancel(&self, task: &str, why: &str) -> Result<bool, String> {
        let switch = self.running.lock().ok().and_then(|r| r.get(task).cloned());
        let changed = match switch {
            Some(tx) => {
                let _ = tx.send(true);
                // The run loop records the final state once the process is gone.
                let _ = self.store.append_desk_event(
                    task,
                    "cancel_requested",
                    &json!({ "reason": why }),
                );
                true
            }
            None => self
                .store
                .set_desk_state(task, "cancelled", Some(why))
                .map_err(text)?,
        };
        self.notify(task);
        Ok(changed)
    }

    /// Revokes a grant: no new access from now on, running tasks that used it
    /// are stopped, and proposed changes that touch it are discarded.
    pub fn revoke(&self, grant_id: i64) -> Result<String, String> {
        let grant = self.store.grant(grant_id).map_err(text)?;
        self.store.revoke_grant(grant_id).map_err(text)?;
        let mut stopped = 0;
        for task in self.store.desk_tasks().map_err(text)? {
            if task.grant_ids.contains(&grant_id)
                && matches!(task.state.as_str(), "running" | "queued" | "blocked")
            {
                let _ = self.cancel(
                    &task.id,
                    &format!("Access to {} was revoked.", grant.path.display()),
                );
                stopped += 1;
            }
        }
        let mut discarded = 0;
        for action in self.store.proposed_desk_actions().map_err(text)? {
            let touches = ["from", "to"].iter().any(|k| {
                action.payload[*k]
                    .as_str()
                    .map(|p| grant.covers(Path::new(p)))
                    .unwrap_or(false)
            });
            if touches {
                self.discard(action.id, "Access was revoked before this change was made.")?;
                discarded += 1;
            }
        }
        Ok(format!(
            "Revoked. {stopped} running task(s) stopped and {discarded} pending change(s) discarded. Content already sent to a provider can't be recalled."
        ))
    }

    // ------------------------------------------------------------ team runs

    /// Starts a team run. The orchestrator picks the coordinator (a
    /// project coordinator if one is seated and can run, else the screen
    /// the user picked, else any screen that can run), which plans first.
    pub fn start_team(
        self: &Arc<Self>,
        request: &str,
        preferred_seat: &str,
        grant_ids: &[i64],
    ) -> Result<TeamRun, String> {
        let seats = self.store.seats().map_err(text)?;
        let first = seats
            .iter()
            .find(|s| s.id == preferred_seat)
            .or_else(|| seats.first())
            .ok_or("Add an agent screen first.")?
            .clone();
        let team = self
            .store
            .create_team_run(request, Some(&first.id))
            .map_err(text)?;
        let planner = self
            .store
            .create_team_step(
                &team.id,
                &NewStep {
                    request,
                    agent: &first.agent,
                    seat_id: Some(&first.id),
                    role_id: Some("builtin:project-coordinator"),
                    grant_ids,
                    depends_on: &[],
                    plan_key: PLAN_KEY,
                    state: "routing",
                },
            )
            .map_err(text)?;
        let me = Arc::clone(self);
        let (team_id, preferred) = (team.id.clone(), preferred_seat.to_owned());
        tauri::async_runtime::spawn(async move {
            if let Err(e) = me.pick_coordinator(&team_id, &planner, &preferred).await {
                let _ = me.store.set_desk_state(&planner.id, "failed", Some(&e));
                let _ = me
                    .store
                    .set_team_state(&team_id, "failed", Some(&e), None, false);
            }
            me.notify(&planner.id);
        });
        Ok(team)
    }

    async fn pick_coordinator(
        self: &Arc<Self>,
        team_id: &str,
        planner: &DeskTask,
        preferred: &str,
    ) -> Result<(), String> {
        let roster = self.routing_roster().await?;
        let candidates = roster.candidates();
        let Some(chosen) = router::coordinator(&candidates, preferred) else {
            let why: Vec<String> = [CODEX, CLAUDE]
                .iter()
                .filter_map(|a| {
                    self.known_unavailable(a)
                        .map(|w| format!("{}: {w}", agent_name(a)))
                })
                .collect();
            let reason = format!("No agent can take work right now. {}", why.join(" "));
            self.store
                .set_desk_state(&planner.id, "waiting_agent", Some(&reason))
                .map_err(text)?;
            self.store
                .set_team_state(team_id, "failed", Some(&reason), None, false)
                .map_err(text)?;
            return Ok(());
        };
        let why = match chosen.role.map(|r| r.id.as_str()) {
            Some("builtin:project-coordinator") => "its role is coordinating projects",
            Some("builtin:product-planner") => "its role is planning",
            _ if chosen.seat_id == preferred => "you picked it",
            _ => "it can take work right now",
        };
        let (seat_id, agent, title) = (
            chosen.seat_id.to_owned(),
            chosen.agent.to_owned(),
            chosen.title(),
        );
        self.store
            .route_desk_task(
                &planner.id,
                &seat_id,
                &agent,
                Some("builtin:project-coordinator"),
                "queued",
            )
            .map_err(text)?;
        self.store
            .set_team_coordinator(team_id, &seat_id)
            .map_err(text)?;
        self.event(
            &planner.id,
            "coordinator",
            json!({ "seat": seat_id, "title": title, "reason": why }),
        );
        self.start(self.store.desk_task(&planner.id).map_err(text)?);
        Ok(())
    }

    /// The coordinator's prompt: plan, don't do the work.
    fn build_plan_prompt(
        &self,
        request: &str,
        grants: &[Grant],
        extracted: &[(PathBuf, PathBuf)],
    ) -> Result<String, String> {
        let seats = self.store.seats().map_err(text)?;
        let mut p = String::new();
        p.push_str("You are the coordinator of a team of AI agents working for the user inside Continuum, a desktop assistant on their Mac. Plan how the team handles the user's request. Do not do the work yourself.\n\n");
        p.push_str(&format!("The user's request:\n{request}\n\n"));
        let shared: Vec<&Grant> = grants.iter().filter(|g| g.allows(Need::Send)).collect();
        if shared.is_empty() {
            p.push_str("No files are shared with the team.\n");
        } else {
            p.push_str("Files and folders shared with the team (you may look at them to plan):\n");
            for g in &shared {
                p.push_str(&format!("- {}\n", g.path.display()));
            }
            for (original, copy) in extracted {
                p.push_str(&format!(
                    "  (text of {} is in {})\n",
                    original.display(),
                    copy.display()
                ));
            }
        }
        p.push_str("\nTeam members (use these exact seat ids). Every member works at the same time as the others:\n");
        for seat in &seats {
            let unavailable = self.known_unavailable(&seat.agent);
            let role = match &seat.role_id {
                Some(r) => self
                    .store
                    .role(r)
                    .map_err(text)?
                    .map(|r| format!("{}: {}", r.name, r.summary)),
                None => None,
            };
            let agent = if seat.agent == CLAUDE {
                "Claude Code"
            } else {
                "Codex"
            };
            p.push_str(&format!(
                "- {} — \"{}\", {agent}{}{}\n",
                seat.id,
                seat.label,
                role.map(|r| format!(", role {r}"))
                    .unwrap_or_else(|| ", general".into()),
                unavailable
                    .map(|w| format!(" — CAN'T TAKE WORK RIGHT NOW ({w}) Don't give it steps."))
                    .unwrap_or_default()
            ));
        }
        p.push_str(&format!(
            "\nWrite the plan to {PLAN_FILE} in your current folder, as JSON:\n\
             {{\"steps\": [{{\"key\": \"short-name\", \"seat\": \"<seat id>\", \"title\": \"one line\", \"instructions\": \"what this member must do, complete and self-contained\", \"depends_on\": [\"keys of steps whose results it needs\"]}}], \"final_step\": \"<key of the step that produces the final result>\"}}\n\n\
             Rules:\n\
             - At most {} steps. Use as few as the work needs; one step is fine for small requests.\n\
             - Give each step to the member whose role fits it best.\n\
             - Spread steps that don't depend on each other across different members, so the team works in parallel instead of one member doing everything.\n\
             - Steps that don't need each other's results must not depend on each other, so they run at the same time.\n\
             - A step that needs another step's output lists it in depends_on; it will receive that step's summary, notes and files.\n\
             - If the work produces several pieces, end with one step that combines them into the final deliverable.\n\
             - Agents can only read the shared files and write into their own working folder; Continuum saves the final step's files for the user. Never plan deletions.\n\
             - End with one sentence summarizing the plan.\n",
            continuum_core::team::MAX_STEPS
        ));
        Ok(p)
    }

    /// Reads and checks the coordinator's plan, then creates the steps and
    /// starts every step that doesn't wait for another.
    fn on_plan_done(self: &Arc<Self>, team_id: &str, planner: &DeskTask) {
        let fail = |reason: &str| {
            let _ = self
                .store
                .set_team_state(team_id, "failed", Some(reason), None, false);
            self.notify(&planner.id);
        };
        if planner.state != "completed" {
            let why = planner
                .detail
                .clone()
                .unwrap_or_else(|| "The coordinator didn't finish.".into());
            let state = if planner.state == "cancelled" {
                "cancelled"
            } else {
                "failed"
            };
            let _ = self
                .store
                .set_team_state(team_id, state, Some(&why), None, false);
            self.notify(&planner.id);
            return;
        }
        let Some(staging) = &planner.staging else {
            return fail("The coordinator left no plan.");
        };
        let raw = match std::fs::read_to_string(staging.join(PLAN_FILE)) {
            Ok(r) => r,
            Err(_) => return fail("The coordinator didn't write a plan."),
        };
        let seats = match self.store.seats() {
            Ok(s) => s,
            Err(e) => return fail(&e.to_string()),
        };
        let seat_ids: Vec<String> = seats.iter().map(|s| s.id.clone()).collect();
        let plan = match continuum_core::team::parse(&raw) {
            Ok(p) => p,
            Err(e) => return fail(&format!("The plan couldn't be used: {e}.")),
        };
        let order = match continuum_core::team::validate(&plan, &seat_ids) {
            Ok(o) => o,
            Err(e) => return fail(&format!("The plan was refused: {e}.")),
        };
        let final_key = continuum_core::team::final_step(&plan, &order);
        // The orchestrator checks who does what: steps move off agents that
        // can't run, off roles that don't fit, and onto idle screens.
        let roster = match self.known_roster() {
            Ok(r) => r,
            Err(e) => return fail(&e),
        };
        let planned: Vec<PlannedStep> = order
            .iter()
            .filter_map(|k| plan.steps.iter().find(|s| &s.key == k))
            .map(|s| PlannedStep {
                key: &s.key,
                text: format!("{}\n{}", s.title, s.instructions),
                seat: &s.seat,
                depends_on: &s.depends_on,
            })
            .collect();
        let assignments = router::assign(&planned, &roster.candidates());
        let moves: Vec<serde_json::Value> = assignments
            .iter()
            .filter(|a| a.moved_from.is_some())
            .map(|a| {
                json!({
                    "key": a.key,
                    "from_title": roster.title(a.moved_from.as_deref().unwrap_or_default()),
                    "to_title": roster.title(&a.seat),
                    "reason": a.reason,
                })
            })
            .collect();
        let screens: std::collections::HashSet<&str> =
            assignments.iter().map(|a| a.seat.as_str()).collect();
        let mut ids: HashMap<String, String> = HashMap::new();
        for key in &order {
            let Some(step) = plan.steps.iter().find(|s| &s.key == key) else {
                continue;
            };
            let seat_id = assignments
                .iter()
                .find(|a| &a.key == key)
                .map(|a| a.seat.as_str())
                .unwrap_or(step.seat.as_str());
            let Some(seat) = seats.iter().find(|s| s.id == seat_id) else {
                continue;
            };
            let depends: Vec<String> = step
                .depends_on
                .iter()
                .filter_map(|d| ids.get(d).cloned())
                .collect();
            let created = self.store.create_team_step(
                team_id,
                &NewStep {
                    request: &step.instructions,
                    agent: &seat.agent,
                    seat_id: Some(&seat.id),
                    role_id: seat.role_id.as_deref(),
                    grant_ids: &planner.grant_ids,
                    depends_on: &depends,
                    plan_key: key,
                    state: if depends.is_empty() {
                        "queued"
                    } else {
                        "blocked"
                    },
                },
            );
            match created {
                Ok(t) => {
                    ids.insert(key.clone(), t.id);
                }
                Err(e) => return fail(&e.to_string()),
            }
        }
        let stored = json!({
            "steps": plan.steps,
            "final_step": final_key,
            "task_ids": ids,
        });
        let _ = self
            .store
            .set_team_state(team_id, "running", None, Some(&stored), false);
        self.event(
            &planner.id,
            "plan",
            json!({ "steps": order.len(), "final_step": final_key }),
        );
        self.event(
            &planner.id,
            "assigned",
            json!({ "screens": screens.len(), "moves": moves }),
        );
        self.advance_team(team_id);
    }

    fn is_final_step(&self, task: &DeskTask) -> bool {
        let Some(team) = &task.team_id else {
            return false;
        };
        self.store
            .team_run(team)
            .ok()
            .and_then(|t| t.plan)
            .and_then(|p| {
                p.get("final_step")
                    .and_then(|f| f.as_str())
                    .map(str::to_owned)
            })
            .map(|f| Some(f.as_str()) == task.plan_key.as_deref())
            .unwrap_or(true)
    }

    /// What a step is told about the team, and the prerequisite folders it
    /// may read.
    fn team_context(
        &self,
        team_id: &str,
        task: &DeskTask,
    ) -> Result<(String, Vec<PathBuf>), String> {
        let team = self.store.team_run(team_id).map_err(text)?;
        let steps = self.store.team_steps(team_id).map_err(text)?;
        let seats = self.store.seats().map_err(text)?;
        let seat_label = |id: &Option<String>| {
            id.as_ref()
                .and_then(|i| seats.iter().find(|s| &s.id == i))
                .map(|s| s.label.clone())
                .unwrap_or_else(|| "a teammate".into())
        };
        let mut p = format!(
            "You are one member of a team of AI agents working together on this request from the user:\n{}\n\nThe team's plan:\n",
            team.request
        );
        for s in steps
            .iter()
            .filter(|s| s.plan_key.as_deref() != Some(PLAN_KEY))
        {
            let waits: Vec<String> = s
                .depends_on
                .iter()
                .filter_map(|d| steps.iter().find(|x| &x.id == d))
                .filter_map(|x| x.plan_key.clone())
                .collect();
            p.push_str(&format!(
                "- {} ({}){}{}\n",
                s.plan_key.clone().unwrap_or_default(),
                seat_label(&s.seat_id),
                if waits.is_empty() {
                    String::new()
                } else {
                    format!(", after {}", waits.join(", "))
                },
                if s.id == task.id {
                    "  ← this is you"
                } else {
                    ""
                }
            ));
        }
        let mut dirs = Vec::new();
        let upstream: Vec<&DeskTask> = task
            .depends_on
            .iter()
            .filter_map(|d| steps.iter().find(|x| &x.id == d))
            .collect();
        if !upstream.is_empty() {
            p.push_str("\nResults from the steps you build on:\n");
            for u in upstream {
                let heading = format!(
                    "{} by {}",
                    u.plan_key.clone().unwrap_or_default(),
                    seat_label(&u.seat_id)
                );
                describe_upstream(u, &heading, &mut p, &mut dirs);
            }
        }
        p.push_str(&format!(
            "\nWork only on your step. If later steps should know something, write it in {NOTES_FILE} in your current folder; they will receive it with your summary and files.\n"
        ));
        Ok((p, dirs))
    }

    /// Moves the team forward: starts steps whose prerequisites all
    /// finished, skips steps whose prerequisites failed, and closes the run
    /// (applying deferred file moves) when every step is done.
    pub fn advance_team(self: &Arc<Self>, team_id: &str) {
        let Ok(_guard) = self.team_lock.lock() else {
            return;
        };
        let Ok(team) = self.store.team_run(team_id) else {
            return;
        };
        if matches!(team.state.as_str(), "cancelled" | "failed") {
            return;
        }
        let Ok(steps) = self.store.team_steps(team_id) else {
            return;
        };
        let next = plan_advance(&steps);
        for id in &next.queue {
            let _ = self.store.set_desk_state(id, "queued", None);
        }
        for (id, name) in &next.skip {
            let _ = self.store.set_desk_state(
                id,
                "skipped",
                Some(&format!(
                    "Skipped: the `{name}` step it needs didn't finish."
                )),
            );
        }
        // Start everything that's ready, in parallel.
        let Ok(steps) = self.store.team_steps(team_id) else {
            return;
        };
        let running: Vec<String> = self
            .running
            .lock()
            .map(|r| r.keys().cloned().collect())
            .unwrap_or_default();
        for step in steps
            .iter()
            .filter(|s| s.state == "queued" && !running.contains(&s.id))
        {
            self.start(step.clone());
        }
        let work: Vec<&DeskTask> = steps
            .iter()
            .filter(|s| s.plan_key.as_deref() != Some(PLAN_KEY))
            .collect();
        if !work.is_empty()
            && work
                .iter()
                .all(|s| TERMINAL_DESK_STATES.contains(&s.state.as_str()))
        {
            // Every step is done: apply the routine moves they proposed.
            for step in &work {
                for action in self.store.desk_actions(&step.id).unwrap_or_default() {
                    if action.kind == "move" && action.state == "proposed" && !action.needs_approval
                    {
                        let _ = self.apply(action.id, None);
                    }
                }
            }
            let all_ok = work.iter().all(|s| s.state == "completed");
            let _ = self.store.set_team_state(
                team_id,
                if all_ok { "completed" } else { "partial" },
                (!all_ok).then_some("Some steps didn't finish. Resume to run them again."),
                None,
                false,
            );
        }
        if let Some(first) = steps.first() {
            self.notify(&first.id);
        }
    }

    /// Stops every unfinished step of a team run.
    pub fn cancel_team(&self, team_id: &str) -> Result<(), String> {
        self.store
            .set_team_state(team_id, "cancelled", Some("Stopped by you."), None, false)
            .map_err(text)?;
        for step in self.store.team_steps(team_id).map_err(text)? {
            if !TERMINAL_DESK_STATES.contains(&step.state.as_str()) {
                let _ = self.cancel(&step.id, "The team was stopped.");
            }
        }
        Ok(())
    }

    /// Runs the unfinished steps of a team run again. Finished steps are
    /// never repeated; a run that never got a plan plans again.
    pub fn resume_team(self: &Arc<Self>, team_id: &str) -> Result<(), String> {
        let steps = self.store.team_steps(team_id).map_err(text)?;
        let planner = steps
            .iter()
            .find(|s| s.plan_key.as_deref() == Some(PLAN_KEY));
        let planned = steps
            .iter()
            .any(|s| s.plan_key.as_deref() != Some(PLAN_KEY));
        if !planned {
            if let Some(p) = planner {
                self.store
                    .requeue_team_step(&p.id, "queued")
                    .map_err(text)?;
                self.store
                    .set_team_state(team_id, "planning", None, None, true)
                    .map_err(text)?;
                // The orchestrator chooses the coordinator again: the screen
                // that couldn't plan before may still be unable to.
                let p = self.store.desk_task(&p.id).map_err(text)?;
                let preferred = p.seat_id.clone().unwrap_or_default();
                let me = Arc::clone(self);
                let team = team_id.to_owned();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = me.pick_coordinator(&team, &p, &preferred).await {
                        let _ = me.store.set_desk_state(&p.id, "failed", Some(&e));
                        let _ = me
                            .store
                            .set_team_state(&team, "failed", Some(&e), None, false);
                    }
                    me.notify(&p.id);
                });
            }
            return Ok(());
        }
        for step in steps
            .iter()
            .filter(|s| s.plan_key.as_deref() != Some(PLAN_KEY))
        {
            let next = if step.depends_on.is_empty() {
                "queued"
            } else {
                "blocked"
            };
            let _ = self.store.requeue_team_step(&step.id, next);
        }
        self.store
            .set_team_state(team_id, "running", None, None, true)
            .map_err(text)?;
        self.advance_team(team_id);
        Ok(())
    }
}

fn apply_move(action: &DeskAction, grants: &[Grant]) -> Result<String, String> {
    let from = PathBuf::from(action.payload["from"].as_str().unwrap_or_default());
    let to = PathBuf::from(action.payload["to"].as_str().unwrap_or_default());
    let from = resolve_existing(grants, &from, Need::Modify).map_err(text)?;
    if let Some(parent) = to.parent() {
        let parent = normalize(parent);
        if !grants
            .iter()
            .any(|g| g.allows(Need::Modify) && parent.starts_with(&g.path))
        {
            return Err(format!(
                "{} isn't in a folder you allowed Continuum to change",
                to.display()
            ));
        }
        std::fs::create_dir_all(&parent).map_err(text)?;
    }
    let dest = resolve_destination(grants, &normalize(&to), Need::Modify).map_err(text)?;
    if dest.exists() && action.payload["overwrite"].as_bool() != Some(true) {
        return Err(format!(
            "{} already exists; nothing was moved.",
            dest.display()
        ));
    }
    std::fs::rename(&from, &dest).map_err(text)?;
    Ok(format!("Moved {} → {}", from.display(), dest.display()))
}

/// Resolves the deepest existing ancestor of an absolute path, so a
/// symlinked parent can't hide where a not-yet-existing file would go.
/// Relative paths and any `.` or `..` component are refused outright.
fn normalize(path: &Path) -> PathBuf {
    let invalid = PathBuf::from("/nonexistent-invalid-path");
    if !path.is_absolute()
        || path.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir | std::path::Component::CurDir
            )
        })
    {
        return invalid;
    }
    let mut existing = path.to_path_buf();
    let mut rest = Vec::new();
    while !existing.exists() {
        match (existing.file_name(), existing.parent()) {
            (Some(name), Some(parent)) => {
                rest.push(name.to_owned());
                existing = parent.to_path_buf();
            }
            _ => return invalid,
        }
    }
    let mut out = match existing.canonicalize() {
        Ok(p) => p,
        Err(_) => return invalid,
    };
    for name in rest.into_iter().rev() {
        out.push(name);
    }
    out
}

/// What scheduling should do next for a team's steps.
#[derive(Debug, Default, PartialEq, Eq)]
struct Advance {
    /// Blocked steps whose prerequisites all completed.
    queue: Vec<String>,
    /// Blocked steps with a prerequisite that won't complete: (id, its key).
    skip: Vec<(String, String)>,
}

fn plan_advance(steps: &[DeskTask]) -> Advance {
    let state_of = |id: &str| steps.iter().find(|s| s.id == id).map(|s| s.state.as_str());
    let mut next = Advance::default();
    for step in steps
        .iter()
        .filter(|s| s.state == "blocked" && s.plan_key.as_deref() != Some(PLAN_KEY))
    {
        if step
            .depends_on
            .iter()
            .all(|d| state_of(d) == Some("completed"))
        {
            next.queue.push(step.id.clone());
        } else if let Some(bad) = step.depends_on.iter().find(|d| {
            matches!(
                state_of(d),
                Some("failed" | "cancelled" | "interrupted" | "skipped")
            )
        }) {
            let name = steps
                .iter()
                .find(|s| &s.id == bad)
                .and_then(|s| s.plan_key.clone())
                .unwrap_or_default();
            next.skip.push((step.id.clone(), name));
        }
    }
    next
}

/// Adds what an earlier task produced (summary, notes, files) to a prompt,
/// and its staging folder to the folders the next agent may read.
fn describe_upstream(u: &DeskTask, heading: &str, p: &mut String, dirs: &mut Vec<PathBuf>) {
    p.push_str(&format!("\n### {heading}\n"));
    if let Some(result) = &u.result {
        p.push_str(&format!(
            "Summary: {}\n",
            continuum_context::trim(result, MAX_HANDOFF_CHARS)
        ));
    }
    if let Some(out) = &u.staging {
        if let Ok(real) = out.canonicalize() {
            if let Ok(n) = std::fs::read_to_string(real.join(NOTES_FILE)) {
                p.push_str(&format!(
                    "Notes: {}\n",
                    continuum_context::trim(&n, MAX_HANDOFF_CHARS)
                ));
            }
            let files = output_names(&real);
            if !files.is_empty() {
                p.push_str("Files you can read:\n");
                for f in files {
                    p.push_str(&format!("- {}\n", real.join(f).display()));
                }
            }
            dirs.push(real);
        }
    }
}

fn agent_name(agent: &str) -> &'static str {
    if agent == CLAUDE {
        "Claude"
    } else {
        "Codex"
    }
}

/// Names of the plain files a step left in its staging folder.
fn output_names(out: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(out)
        .map(|it| {
            it.filter_map(Result::ok)
                .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n != PLAN_FILE && n != MOVES_FILE && n != HANDOFF_FILE)
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

const TEXTUTIL_TYPES: &[&str] = &[
    "doc",
    "docx",
    "rtf",
    "rtfd",
    "odt",
    "html",
    "htm",
    "webarchive",
    "wordml",
];

/// Extracts text from a rich document Codex can't read inside its sandbox.
/// Runs natively, outside the sandbox, after checking the file may be sent.
async fn extract_text(grants: &[Grant], file: &Path, inputs: &Path) -> Option<PathBuf> {
    let ext = file.extension()?.to_string_lossy().to_lowercase();
    let is_pdf = ext == "pdf";
    if !is_pdf && !TEXTUTIL_TYPES.contains(&ext.as_str()) {
        return None;
    }
    let real = resolve_existing(grants, file, Need::Send).ok()?;
    if std::fs::metadata(&real).ok()?.len() > MAX_EXTRACT_BYTES {
        return None;
    }
    let output = if is_pdf {
        tokio::process::Command::new("/usr/bin/osascript")
            .args([
                "-l",
                "JavaScript",
                "-e",
                "ObjC.import('PDFKit'); function run(argv) { const d = $.PDFDocument.alloc.initWithURL($.NSURL.fileURLWithPath(argv[0])); return d.isNil() ? '' : ObjC.unwrap(d.string); }",
            ])
            .arg(&real)
            .output()
            .await
            .ok()?
    } else {
        tokio::process::Command::new("/usr/bin/textutil")
            .args(["-convert", "txt", "-stdout"])
            .arg(&real)
            .output()
            .await
            .ok()?
    };
    if !output.status.success() || output.stdout.is_empty() {
        return None;
    }
    let stem = real.file_name()?.to_string_lossy().into_owned();
    let dest = inputs.join(format!("{stem}.txt"));
    std::fs::write(&dest, &output.stdout).ok()?;
    Some(dest)
}

#[allow(clippy::too_many_arguments)]
fn build_prompt(
    request: &str,
    role_brief: Option<&str>,
    context: Option<(&str, &str)>,
    other_screens: Option<&str>,
    grants: &[Grant],
    extracted: &[(PathBuf, PathBuf)],
    modifiable: &[&Grant],
    out: &Path,
) -> String {
    let mut p = String::new();
    p.push_str(
        "You are working for the user inside Continuum, a desktop assistant on their Mac.\n\n",
    );
    // A role shapes how the agent works. The rules at the end, and the
    // native enforcement behind them, still decide what it may touch.
    if let Some(brief) = role_brief {
        p.push_str(brief.trim());
        p.push_str("\n\n");
    }
    if let Some((section, heading)) = context {
        p.push_str(section.trim());
        p.push_str(&format!("\n\n{heading}\n"));
        p.push_str(request);
        p.push_str("\n\n");
    } else {
        p.push_str(&format!("The user's request:\n{request}\n\n"));
    }
    let shared: Vec<&Grant> = grants.iter().filter(|g| g.allows(Need::Send)).collect();
    if shared.is_empty() {
        p.push_str("The user hasn't shared any files for this request.\n");
    } else {
        p.push_str(
            "Files and folders the user shared with you (you can read these and nothing else):\n",
        );
        for g in &shared {
            p.push_str(&format!("- {} ({:?})\n", g.path.display(), g.kind).to_lowercase());
        }
    }
    if !extracted.is_empty() {
        p.push_str("\nText versions Continuum extracted from documents you can't open directly:\n");
        for (original, copy) in extracted {
            p.push_str(&format!("- {} ← {}\n", copy.display(), original.display()));
        }
    }
    if let Some(screens) = other_screens {
        p.push_str(&format!(
            "\nOther agent screens in Continuum (its orchestrator can pass work to them):\n{screens}\n\
             If part of the request clearly belongs to one of those roles rather than yours, do your own part first, then write {HANDOFF_FILE} in the current folder as {{\"to\": \"<screen name>\", \"task\": \"<complete, self-contained instructions for the rest>\", \"reason\": \"<one line>\"}}. Continuum asks the user before handing it over, and that screen receives your summary and files. Don't write it when you did all of the work yourself.\n"
        ));
    }
    p.push_str(&format!(
        "\nRules:\n- You can't change the user's files. Write anything you produce into the current folder ({}). Continuum shows it to the user and saves it where they allow.\n",
        out.display()
    ));
    if modifiable.is_empty() {
        p.push_str("- The user hasn't allowed any files to be moved or renamed.\n");
    } else {
        p.push_str(&format!(
            "- To move or rename the user's files, write {MOVES_FILE} in the current folder as {{\"moves\":[{{\"from\":\"<absolute path>\",\"to\":\"<absolute path>\"}}]}}. Continuum checks and applies it. Moves are only possible inside:\n"
        ));
        for g in modifiable {
            p.push_str(&format!("  - {}\n", g.path.display()));
        }
        p.push_str("- Never plan to delete or overwrite files.\n");
    }
    p.push_str(
        "- End with a short summary of what you did and the names of any files you created.\n",
    );
    p
}

/// Who a request is addressed to, from a leading "Codex," or "Claude,".
pub fn addressed_agent(request: &str) -> Option<&'static str> {
    let head: String = request
        .trim_start()
        .trim_start_matches('@')
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == ' ')
        .collect::<String>()
        .to_lowercase();
    let first = head.split_whitespace().next().unwrap_or("");
    let rest = request
        .trim_start()
        .trim_start_matches('@')
        .get(first.len()..)
        .unwrap_or("");
    let addressed = rest.starts_with(',') || rest.starts_with(':');
    match first {
        "codex" if addressed => Some(CODEX),
        "claude" if addressed => Some(CLAUDE),
        _ => None,
    }
}

// ------------------------------------------------------------------ commands

#[derive(Serialize)]
pub struct DeskTaskView {
    #[serde(flatten)]
    task: TaskJson,
    events: Vec<serde_json::Value>,
    actions: Vec<serde_json::Value>,
}

#[derive(Serialize)]
struct TaskJson {
    id: String,
    request: String,
    agent: String,
    state: String,
    grant_ids: Vec<i64>,
    staging: Option<PathBuf>,
    result: Option<String>,
    detail: Option<String>,
    created_at: i64,
    seat_id: Option<String>,
    role_id: Option<String>,
    team_id: Option<String>,
    depends_on: Vec<String>,
    plan_key: Option<String>,
}

#[derive(Serialize)]
pub struct TeamView {
    id: String,
    request: String,
    coordinator_seat: Option<String>,
    state: String,
    detail: Option<String>,
    final_step: Option<String>,
    created_at: i64,
}

#[derive(Serialize)]
pub struct DeskView {
    grants: Vec<Grant>,
    apps: Vec<AppGrant>,
    tasks: Vec<DeskTaskView>,
    teams: Vec<TeamView>,
}

#[tauri::command]
pub fn desk_state(state: State<'_, AppState>) -> CmdResult<DeskView> {
    let store = &state.store;
    let mut tasks = Vec::new();
    for t in store.desk_tasks().map_err(text)? {
        let events = store
            .desk_events(&t.id)
            .map_err(text)?
            .into_iter()
            .map(|e| json!({ "seq": e.seq, "kind": e.kind, "payload": e.payload, "at": e.at }))
            .collect();
        let actions = store
            .desk_actions(&t.id)
            .map_err(text)?
            .into_iter()
            .map(|a| {
                json!({
                    "id": a.id, "kind": a.kind, "payload": a.payload,
                    "needs_approval": a.needs_approval, "state": a.state, "outcome": a.outcome
                })
            })
            .collect();
        tasks.push(DeskTaskView {
            task: TaskJson {
                id: t.id,
                request: t.request,
                agent: t.agent,
                state: t.state,
                grant_ids: t.grant_ids,
                staging: t.staging,
                result: t.result,
                detail: t.detail,
                created_at: t.created_at,
                seat_id: t.seat_id,
                role_id: t.role_id,
                team_id: t.team_id,
                depends_on: t.depends_on,
                plan_key: t.plan_key,
            },
            events,
            actions,
        });
    }
    let teams = store
        .team_runs()
        .map_err(text)?
        .into_iter()
        .map(|t| TeamView {
            final_step: t.plan.as_ref().and_then(|p| {
                p.get("final_step")
                    .and_then(|f| f.as_str())
                    .map(str::to_owned)
            }),
            id: t.id,
            request: t.request,
            coordinator_seat: t.coordinator_seat,
            state: t.state,
            detail: t.detail,
            created_at: t.created_at,
        })
        .collect();
    Ok(DeskView {
        grants: store.active_grants().map_err(text)?,
        apps: store.active_app_grants().map_err(text)?,
        tasks,
        teams,
    })
}

#[tauri::command]
pub fn desk_grant(
    state: State<'_, AppState>,
    path: String,
    read: bool,
    send: bool,
    modify: bool,
) -> CmdResult<Grant> {
    let raw = PathBuf::from(path.trim());
    let meta = std::fs::metadata(&raw).map_err(|_| format!("{} doesn't exist", raw.display()))?;
    let kind = if meta.is_dir() {
        GrantKind::Folder
    } else {
        GrantKind::File
    };
    let real = if kind == GrantKind::Folder {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        crate::validate::project_folder(
            &raw.to_string_lossy(),
            home.as_deref(),
            Some(&state.data_dir),
        )?
    } else {
        let real = raw.canonicalize().map_err(text)?;
        if !meta.is_file() {
            return Err(format!("{} isn't a regular file", raw.display()));
        }
        real
    };
    state
        .store
        .add_grant(&real, kind, Access { read, send, modify })
        .map_err(text)
}

#[tauri::command]
pub fn desk_set_access(
    state: State<'_, AppState>,
    grant_id: i64,
    read: bool,
    send: bool,
    modify: bool,
) -> CmdResult<bool> {
    let before = state.store.grant(grant_id).map_err(text)?;
    let after = Access { read, send, modify }.normalized();
    // Taking a permission away acts like a revocation for that permission.
    let narrowed = (before.access.send && !after.send) || (before.access.modify && !after.modify);
    state
        .store
        .set_grant_access(grant_id, after)
        .map_err(text)?;
    if narrowed {
        for task in state.store.desk_tasks().map_err(text)? {
            if task.grant_ids.contains(&grant_id)
                && task.state == "running"
                && before.access.send
                && !after.send
            {
                let _ = state.desk.cancel(
                    &task.id,
                    "Sharing with the provider was turned off for a file it used.",
                );
            }
        }
        if before.access.modify && !after.modify {
            for action in state.store.proposed_desk_actions().map_err(text)? {
                let touches = ["from", "to"].iter().any(|k| {
                    action.payload[*k]
                        .as_str()
                        .map(|p| before.covers(Path::new(p)))
                        .unwrap_or(false)
                });
                if touches {
                    state.desk.discard(
                        action.id,
                        "Permission to change these files was turned off.",
                    )?;
                }
            }
        }
    }
    Ok(true)
}

#[tauri::command]
pub fn desk_revoke(state: State<'_, AppState>, grant_id: i64) -> CmdResult<String> {
    state.desk.revoke(grant_id)
}

#[tauri::command]
pub fn desk_grant_app(state: State<'_, AppState>, path: String) -> CmdResult<AppGrant> {
    let real = PathBuf::from(path.trim()).canonicalize().map_err(text)?;
    if real.extension().map(|e| e != "app").unwrap_or(true) || !real.is_dir() {
        return Err("Choose an application (.app).".into());
    }
    let name = real
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    state.store.add_app_grant(&real, &name).map_err(text)
}

#[tauri::command]
pub fn desk_revoke_app(state: State<'_, AppState>, app_id: i64) -> CmdResult<bool> {
    state.store.revoke_app_grant(app_id).map_err(text)
}

#[tauri::command]
pub fn desk_submit(
    state: State<'_, AppState>,
    request: String,
    agent: Option<String>,
    seat_id: Option<String>,
) -> CmdResult<String> {
    let request = crate::validate::text("Request", &request, 20_000, true)?;
    let grant_ids: Vec<i64> = state
        .store
        .active_grants()
        .map_err(text)?
        .iter()
        .map(|g| g.id)
        .collect();
    let seat = match &seat_id {
        Some(id) => Some(
            state
                .store
                .seat(id)
                .map_err(text)?
                .ok_or("That agent screen was removed.")?,
        ),
        None => None,
    };
    // "Claude, …" or "Codex, …" at the start wins; otherwise the seat's
    // agent, then the agent the user picked, then Codex.
    let chosen = seat.as_ref().map(|s| s.agent.clone()).or(agent);
    let agent = match (addressed_agent(&request), chosen.as_deref()) {
        (Some(named), _) => named,
        (None, Some(CLAUDE)) => CLAUDE,
        _ => CODEX,
    };
    // Every request goes through the orchestrator first: it runs it on
    // this screen, or asks about handing it to a better one or the team.
    let task = state
        .store
        .create_desk_task(&request, agent, "routing", &grant_ids, None)
        .map_err(text)?;
    let role = seat.as_ref().and_then(|s| s.role_id.clone());
    state
        .store
        .set_desk_assignment(&task.id, seat_id.as_deref(), role.as_deref())
        .map_err(text)?;
    state.desk.route_new(task.id.clone());
    Ok(task.id)
}

/// The user's answer to a handoff on screen: `accept`, `keep` or `team`.
#[tauri::command]
pub fn desk_handoff(
    state: State<'_, AppState>,
    task_id: String,
    choice: String,
) -> CmdResult<String> {
    state.desk.decide_handoff(&task_id, &choice)
}

/// Where the orchestrator would send a request (no agent is asked).
#[tauri::command]
pub fn desk_route_preview(
    state: State<'_, AppState>,
    request: String,
    seat_id: String,
) -> CmdResult<serde_json::Value> {
    let request = crate::validate::text("Request", &request, 20_000, true)?;
    state.desk.preview_route(&request, &seat_id)
}

/// Sends one request to the whole team: the chosen seat coordinates.
#[tauri::command]
pub fn desk_team_submit(
    state: State<'_, AppState>,
    request: String,
    coordinator_seat: String,
) -> CmdResult<String> {
    let request = crate::validate::text("Request", &request, 20_000, true)?;
    let grant_ids: Vec<i64> = state
        .store
        .active_grants()
        .map_err(text)?
        .iter()
        .map(|g| g.id)
        .collect();
    // The orchestrator picks the coordinator; the screen the user had
    // selected is only a preference.
    let team = state
        .desk
        .start_team(&request, &coordinator_seat, &grant_ids)?;
    Ok(team.id)
}

#[tauri::command]
pub fn desk_team_cancel(state: State<'_, AppState>, team_id: String) -> CmdResult<()> {
    state.desk.cancel_team(&team_id)
}

#[tauri::command]
pub fn desk_team_resume(state: State<'_, AppState>, team_id: String) -> CmdResult<()> {
    state.desk.resume_team(&team_id)
}

/// Gives a task that's waiting for an unavailable agent to the other one,
/// only when the user asks.
#[tauri::command]
pub fn desk_reassign(
    state: State<'_, AppState>,
    task_id: String,
    agent: String,
) -> CmdResult<bool> {
    if agent != CODEX && agent != CLAUDE {
        return Err(format!("{agent} can't run desk tasks."));
    }
    if !state
        .store
        .reassign_desk_task(&task_id, &agent)
        .map_err(text)?
    {
        return Ok(false);
    }
    let _ = state.store.append_desk_event(
        &task_id,
        "reassigned",
        &json!({ "to": agent, "by": "user" }),
    );
    let task = state.store.desk_task(&task_id).map_err(text)?;
    state.desk.start(task);
    Ok(true)
}

#[tauri::command]
pub fn desk_cancel(state: State<'_, AppState>, task_id: String) -> CmdResult<bool> {
    state.desk.cancel(&task_id, "Stopped by you.")
}

#[tauri::command]
pub fn desk_apply(
    state: State<'_, AppState>,
    action_id: i64,
    folder: Option<String>,
) -> CmdResult<String> {
    state.desk.apply(action_id, folder.map(PathBuf::from))
}

#[tauri::command]
pub fn desk_discard(state: State<'_, AppState>, action_id: i64) -> CmdResult<()> {
    state.desk.discard(action_id, "Declined by you.")
}

/// Opens a document in an app the user granted. The document must be in a
/// readable grant, or be an output Continuum produced. This only opens the
/// document; Continuum doesn't operate the app's interface.
#[tauri::command]
pub fn desk_open(state: State<'_, AppState>, path: String, app_id: i64) -> CmdResult<String> {
    let app = state
        .store
        .active_app_grants()
        .map_err(text)?
        .into_iter()
        .find(|a| a.id == app_id)
        .ok_or("That app isn't allowed any more.")?;
    let grants = state.store.active_grants().map_err(text)?;
    let candidate = PathBuf::from(&path);
    let real = match resolve_existing(&grants, &candidate, Need::Read) {
        Ok(p) => p,
        Err(e) => {
            let own = state.data_dir.join("desk").canonicalize().ok();
            match (candidate.canonicalize().ok(), own) {
                (Some(p), Some(own)) if p.starts_with(&own) && p.is_file() => p,
                _ => return Err(e.to_string()),
            }
        }
    };
    let status = std::process::Command::new("/usr/bin/open")
        .arg("-a")
        .arg(&app.path)
        .arg(&real)
        .status()
        .map_err(text)?;
    if !status.success() {
        return Err(format!("{} couldn't open it.", app.name));
    }
    Ok(format!("Opened {} in {}", real.display(), app.name))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn requests_addressed_to_an_agent_are_recognized() {
        assert_eq!(addressed_agent("Codex, organize these"), Some(CODEX));
        assert_eq!(addressed_agent("claude: summarize"), Some(CLAUDE));
        assert_eq!(addressed_agent("@Claude, summarize"), Some(CLAUDE));
        assert_eq!(addressed_agent("Claude Shannon's papers: summarize"), None);
        assert_eq!(addressed_agent("Summarize the reports"), None);
    }

    #[test]
    fn normalized_paths_cant_climb_out_through_missing_folders() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().canonicalize().unwrap();
        assert_eq!(
            normalize(&dir.path().join("new/sub/x.txt")),
            real.join("new/sub/x.txt")
        );
        assert_eq!(
            normalize(&dir.path().join("new/../../escape.txt")),
            PathBuf::from("/nonexistent-invalid-path")
        );
    }

    fn step(id: &str, key: &str, state: &str, deps: &[&str]) -> DeskTask {
        DeskTask {
            id: id.into(),
            request: "r".into(),
            agent: CODEX.into(),
            state: state.into(),
            grant_ids: vec![],
            staging: None,
            result: None,
            detail: None,
            created_at: 0,
            updated_at: 0,
            seat_id: None,
            role_id: None,
            team_id: Some("team".into()),
            depends_on: deps.iter().map(|d| (*d).to_owned()).collect(),
            plan_key: Some(key.into()),
        }
    }

    /// LIVE: a real team run with the installed Codex and Claude Code (uses a
    /// little of both plans). Run deliberately:
    /// `cargo test live_team -- --ignored --nocapture`
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "live: runs a small team with the installed Codex and Claude Code"]
    async fn live_team_runs_independent_steps_together_and_passes_results_on() {
        use continuum_core::{Clock, SystemClock};
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        let root = tempfile::Builder::new()
            .prefix(".continuum-live-team-")
            .tempdir_in(&home)
            .unwrap();
        let shared = root.path().join("notes");
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::write(
            shared.join("notes.txt"),
            "Shopping notes: apples and bananas from the market, carrots and spinach from the farm.\n",
        )
        .unwrap();
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let store = Arc::new(Store::open(&root.path().join("db.sqlite"), clock.clone()).unwrap());
        let grant = store
            .add_grant(
                &shared.canonicalize().unwrap(),
                GrantKind::Folder,
                Access {
                    read: true,
                    send: true,
                    modify: false,
                },
            )
            .unwrap();
        let desk = Arc::new(DeskManager::new(
            Arc::new(|_: &str| {}),
            store.clone(),
            &root.path().join("data"),
            Arc::new(CodexAdapter::new(clock.clone())),
            Arc::new(ClaudeCodeAdapter::new(clock.clone())),
        ));
        let seats = store.seats().unwrap();
        let codex = seats.iter().find(|s| s.agent == CODEX).unwrap().clone();
        let claude = seats.iter().find(|s| s.agent == CLAUDE).unwrap().clone();
        let request = format!(
            "Plan exactly three steps. Step `fruits` for seat {codex_id}: write fruits.md listing every fruit in notes.txt. \
             Step `vegetables` for seat {claude_id}: write vegetables.md listing every vegetable in notes.txt. \
             Step `index` for seat {codex_id}, after both: write index.md with a Fruits and a Vegetables heading, using the files the other two steps produced. \
             The final step is `index`.",
            codex_id = codex.id,
            claude_id = claude.id
        );
        let team = desk.start_team(&request, &codex.id, &[grant.id]).unwrap();
        let started = std::time::Instant::now();
        let team = loop {
            let t = store.team_run(&team.id).unwrap();
            if continuum_storage::TERMINAL_TEAM_STATES.contains(&t.state.as_str()) {
                break t;
            }
            assert!(
                started.elapsed() < std::time::Duration::from_secs(900),
                "team took too long"
            );
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        };
        let steps = store.team_steps(&team.id).unwrap();
        for st in &steps {
            println!(
                "{:<10} {:<10} {:<12} deps={:?} detail={:?}",
                st.plan_key.clone().unwrap_or_default(),
                st.agent,
                st.state,
                st.depends_on,
                st.detail
            );
        }
        println!(
            "team: {} {:?} after {:?}",
            team.state,
            team.detail,
            started.elapsed()
        );
        assert_eq!(team.state, "completed", "{:?}", team.detail);
        let work: Vec<&DeskTask> = steps
            .iter()
            .filter(|s| s.plan_key.as_deref() != Some(PLAN_KEY))
            .collect();
        assert_eq!(work.len(), 3);
        let at = |task: &DeskTask, kind: &str| {
            store
                .desk_events(&task.id)
                .unwrap()
                .into_iter()
                .find(|e| e.kind == kind)
                .map(|e| e.at)
                .unwrap()
        };
        let (finals, independent): (Vec<&DeskTask>, Vec<&DeskTask>) =
            work.iter().partition(|s| s.depends_on.len() == 2);
        assert_eq!(finals.len(), 1, "one step combines the other two");
        assert_eq!(independent.len(), 2);
        let (a, b) = (independent[0], independent[1]);
        assert_ne!(a.agent, b.agent, "the two lists go to Codex and Claude");
        // Parallel: each independent step started before the other finished.
        assert!(
            at(a, "started") < at(b, "finished") && at(b, "started") < at(a, "finished"),
            "independent steps overlapped"
        );
        // Ordering: the combining step started after both finished.
        let f = finals[0];
        assert!(at(f, "started") >= at(a, "finished") && at(f, "started") >= at(b, "finished"));
        // Handoff: the final file uses both teammates' results.
        let index = std::fs::read_to_string(f.staging.as_ref().unwrap().join("index.md"))
            .unwrap()
            .to_lowercase();
        println!("index.md:\n{index}");
        for word in ["apple", "banana", "carrot", "spinach"] {
            assert!(index.contains(word), "index.md is missing {word}");
        }
    }

    /// A throwaway desk for live tests: its own database and data folder
    /// in a temporary folder under the home folder, one shared folder with
    /// coffee notes, and the given screens (replacing the default two).
    struct LiveDesk {
        _root: tempfile::TempDir,
        store: Arc<Store>,
        desk: Arc<DeskManager>,
        grant: i64,
    }

    fn live_desk(seats: &[(&str, &str, Option<&str>)]) -> LiveDesk {
        use continuum_core::{Clock, SystemClock};
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        let root = tempfile::Builder::new()
            .prefix(".continuum-live-orchestrator-")
            .tempdir_in(&home)
            .unwrap();
        let shared = root.path().join("coffee");
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::write(
            shared.join("notes.txt"),
            "Coffee notes:\n- Coffee beans are the seeds of a cherry-like fruit.\n- Espresso was invented in Italy around 1900.\n- Finland drinks the most coffee per person.\n",
        )
        .unwrap();
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let store = Arc::new(Store::open(&root.path().join("db.sqlite"), clock.clone()).unwrap());
        let grant = store
            .add_grant(
                &shared.canonicalize().unwrap(),
                GrantKind::Folder,
                Access {
                    read: true,
                    send: true,
                    modify: false,
                },
            )
            .unwrap();
        for s in store.seats().unwrap() {
            store.remove_seat(&s.id).unwrap();
        }
        for (label, agent, role) in seats {
            store.add_seat(label, agent, *role).unwrap();
        }
        let desk = Arc::new(DeskManager::new(
            Arc::new(|_: &str| {}),
            store.clone(),
            &root.path().join("data"),
            Arc::new(CodexAdapter::new(clock.clone())),
            Arc::new(ClaudeCodeAdapter::new(clock.clone())),
        ));
        LiveDesk {
            _root: root,
            store,
            desk,
            grant: grant.id,
        }
    }

    impl LiveDesk {
        fn seat(&self, label: &str) -> Seat {
            self.store
                .seats()
                .unwrap()
                .into_iter()
                .find(|s| s.label == label)
                .unwrap()
        }

        /// Submits like the console does: a routing task on one screen.
        fn submit(&self, request: &str, seat: &Seat) -> String {
            let t = self
                .store
                .create_desk_task(request, &seat.agent, "routing", &[self.grant], None)
                .unwrap();
            self.store
                .set_desk_assignment(&t.id, Some(&seat.id), seat.role_id.as_deref())
                .unwrap();
            self.desk.route_new(t.id.clone());
            t.id
        }

        async fn wait_for(&self, id: &str, states: &[&str]) -> DeskTask {
            let started = std::time::Instant::now();
            loop {
                let t = self.store.desk_task(id).unwrap();
                if states.contains(&t.state.as_str()) {
                    return t;
                }
                assert!(
                    started.elapsed() < std::time::Duration::from_secs(600),
                    "stuck in {}: {:?}",
                    t.state,
                    t.detail
                );
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            }
        }

        fn events(&self, id: &str) -> Vec<(String, serde_json::Value)> {
            self.store
                .desk_events(id)
                .unwrap()
                .into_iter()
                .map(|e| (e.kind, e.payload))
                .collect()
        }
    }

    /// LIVE, no model call: what the orchestrator learns about each agent
    /// (install, version, sign-in, and each CLI's own usage report).
    /// `cargo test live_orchestrator_health -- --ignored --nocapture`
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "live: asks the installed CLIs for their status and usage"]
    async fn live_orchestrator_health_reads_both_agents() {
        let d = live_desk(&[("Codex", CODEX, None), ("Claude", CLAUDE, None)]);
        for agent in [CODEX, CLAUDE] {
            let usage = d.desk.usage_block(agent).await;
            let why = d.desk.unavailable(agent).await;
            println!(
                "{agent}: can take work: {} {:?} (usage: {:?})",
                why.is_none(),
                why,
                usage
            );
            let readings = if agent == CLAUDE {
                d.desk.claude.read_usage().await
            } else {
                d.desk.codex.read_usage().await
            };
            for r in readings.unwrap_or_default() {
                println!("  {} {:?}% used", r.window, r.used_percent);
            }
        }
        assert_eq!(d.desk.blocker(CODEX).await, None, "Codex can run");
    }

    /// LIVE (Codex only): a request sent to the wrong screen is offered to
    /// the right one on screen; accepted, it runs there.
    /// `cargo test live_handoff_from -- --ignored --nocapture`
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "live: runs Codex once"]
    async fn live_handoff_from_a_mismatched_screen_runs_where_it_fits() {
        let d = live_desk(&[
            ("Codex", CODEX, Some("builtin:file-organizer")),
            ("Codex 2", CODEX, Some("builtin:frontend-developer")),
        ]);
        let (organizer, front) = (d.seat("Codex"), d.seat("Codex 2"));
        let id = d.submit(
            "Build index.html: a small responsive web page with inline CSS that lists the three coffee facts from notes.txt.",
            &organizer,
        );
        let t = d
            .wait_for(
                &id,
                &["handoff", "queued", "running", "completed", "failed"],
            )
            .await;
        assert_eq!(
            t.state, "handoff",
            "the orchestrator asks first: {:?}",
            t.detail
        );
        let offer = d
            .events(&id)
            .into_iter()
            .rev()
            .find(|(k, _)| k == "handoff")
            .unwrap()
            .1;
        println!("offer: {offer}");
        assert_eq!(offer["to_seat"], front.id.as_str());
        assert_eq!(offer["origin"], "orchestrator");
        println!("{}", d.desk.decide_handoff(&id, "accept").unwrap());
        let done = d
            .wait_for(&id, &["completed", "failed", "waiting_agent", "cancelled"])
            .await;
        assert_eq!(done.state, "completed", "{:?}", done.detail);
        assert_eq!(
            done.seat_id.as_deref(),
            Some(front.id.as_str()),
            "ran on the frontend screen"
        );
        assert_eq!(done.role_id.as_deref(), Some("builtin:frontend-developer"));
        let page = std::fs::read_to_string(done.staging.unwrap().join("index.html"))
            .unwrap()
            .to_lowercase();
        assert!(
            page.contains("espresso") && page.contains("finland"),
            "{page}"
        );
    }

    /// LIVE (Codex only): an agent finishes its own part and asks the
    /// orchestrator to pass the rest to the screen whose role fits; the
    /// user accepts and the next screen builds on its results.
    /// `cargo test live_agent_asks -- --ignored --nocapture`
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "live: runs Codex twice"]
    async fn live_agent_asks_to_hand_on_work_that_isnt_its_role() {
        let d = live_desk(&[
            ("Codex", CODEX, Some("builtin:researcher")),
            ("Codex 2", CODEX, Some("builtin:frontend-developer")),
        ]);
        let (research, front) = (d.seat("Codex"), d.seat("Codex 2"));
        let id = d.submit(
            "Pull the three coffee facts out of notes.txt into facts.md. Then a one-page website, index.html with inline CSS, should present those facts.",
            &research,
        );
        let mut first = d
            .wait_for(&id, &["completed", "failed", "handoff", "waiting_agent"])
            .await;
        if first.state == "handoff" {
            // Mostly website work, so the orchestrator suggests the frontend
            // screen first; the user keeps it with the researcher.
            println!("orchestrator first suggested: {:?}", first.detail);
            d.desk.decide_handoff(&id, "keep").unwrap();
            first = d
                .wait_for(&id, &["completed", "failed", "waiting_agent"])
                .await;
        }
        assert_eq!(
            first.state,
            "completed",
            "{:?} {:?}",
            first.detail,
            d.events(&id)
        );
        println!("researcher said: {:?}", first.result);
        let staged = first.staging.clone().unwrap();
        assert!(
            staged.join("facts.md").exists(),
            "the researcher did its own part"
        );
        let asked = d
            .store
            .desk_tasks()
            .unwrap()
            .into_iter()
            .find(|t| t.depends_on == vec![id.clone()])
            .expect("the researcher asked to hand the website on");
        assert_eq!(asked.state, "handoff");
        assert_eq!(asked.seat_id.as_deref(), Some(front.id.as_str()));
        let offer = d
            .events(&asked.id)
            .into_iter()
            .find(|(k, _)| k == "handoff")
            .unwrap()
            .1;
        println!("offer: {offer}\ntask: {}", asked.request);
        assert_eq!(offer["origin"], "agent");
        d.desk.decide_handoff(&asked.id, "accept").unwrap();
        let done = d
            .wait_for(
                &asked.id,
                &["completed", "failed", "waiting_agent", "cancelled"],
            )
            .await;
        assert_eq!(done.state, "completed", "{:?}", done.detail);
        let page = std::fs::read_to_string(done.staging.unwrap().join("index.html"))
            .unwrap()
            .to_lowercase();
        assert!(
            page.contains("espresso") && page.contains("finland"),
            "built from the facts: {page}"
        );
    }

    /// LIVE (Codex only; Claude is marked unavailable so none of its plan
    /// usage is spent): the orchestrator picks the coordinator, checks the
    /// plan, keeps work off the agent that can't run, and the steps run in
    /// parallel on several screens before one combines them.
    /// `cargo test live_orchestrated_team -- --ignored --nocapture`
    #[tokio::test(flavor = "multi_thread", worker_threads = 6)]
    #[ignore = "live: runs a small Codex team"]
    async fn live_orchestrated_team_spreads_work_and_avoids_an_unavailable_agent() {
        let d = live_desk(&[
            ("Codex", CODEX, Some("builtin:ui-designer")),
            ("Claude", CLAUDE, Some("builtin:frontend-developer")),
            ("Codex 2", CODEX, Some("builtin:researcher")),
            ("Codex 3", CODEX, Some("builtin:project-coordinator")),
            ("Codex 4", CODEX, Some("builtin:ux-writer")),
            ("Codex 5", CODEX, Some("builtin:full-stack-developer")),
        ]);
        d.desk.set_health(
            CLAUDE,
            Some("kept out of this test so no Claude usage is spent.".into()),
            Duration::from_secs(3600),
        );
        let claude = d.seat("Claude");
        let picked = d.seat("Codex"); // the user had the designer selected
        let request = format!(
            "Make a tiny one-page coffee website as a team. One member pulls the three facts out of notes.txt; \
             another writes a short tagline and a two-line intro; another chooses a colour palette and fonts; \
             then one member builds index.html with inline CSS from all of that. Give the build step to seat {} \
             (the frontend developer) if it can work.",
            claude.id
        );
        let team = d.desk.start_team(&request, &picked.id, &[d.grant]).unwrap();
        let started = std::time::Instant::now();
        let team = loop {
            let t = d.store.team_run(&team.id).unwrap();
            if continuum_storage::TERMINAL_TEAM_STATES.contains(&t.state.as_str()) {
                break t;
            }
            assert!(
                started.elapsed() < std::time::Duration::from_secs(900),
                "team took too long"
            );
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        };
        let steps = d.store.team_steps(&team.id).unwrap();
        let label = |id: &Option<String>| {
            d.store
                .seats()
                .unwrap()
                .into_iter()
                .find(|s| Some(&s.id) == id.as_ref())
                .map(|s| s.label)
                .unwrap_or_default()
        };
        let planner = steps
            .iter()
            .find(|s| s.plan_key.as_deref() == Some(PLAN_KEY))
            .unwrap();
        for (k, p) in d.events(&planner.id) {
            if ["coordinator", "plan", "assigned"].contains(&k.as_str()) {
                println!("orchestrator {k}: {p}");
            }
        }
        let at = |task: &DeskTask, kind: &str| {
            d.events(&task.id)
                .iter()
                .position(|(k, _)| k == kind)
                .map(|i| d.store.desk_events(&task.id).unwrap()[i].at)
        };
        for st in &steps {
            println!(
                "{:<10} {:<8} {:<10} {:<10} started={:?} finished={:?} deps={:?}",
                st.plan_key.clone().unwrap_or_default(),
                label(&st.seat_id),
                st.agent,
                st.state,
                at(st, "started"),
                at(st, "finished"),
                st.depends_on.len()
            );
        }
        println!(
            "team: {} {:?} after {:?}",
            team.state,
            team.detail,
            started.elapsed()
        );
        assert_eq!(team.state, "completed", "{:?}", team.detail);
        assert_eq!(
            planner.seat_id.as_deref(),
            Some(d.seat("Codex 3").id.as_str()),
            "the coordinator role plans"
        );
        assert!(
            steps.iter().all(|s| s.agent == CODEX),
            "nothing ran on the unavailable agent"
        );
        let work: Vec<&DeskTask> = steps
            .iter()
            .filter(|s| s.plan_key.as_deref() != Some(PLAN_KEY))
            .collect();
        let screens: std::collections::HashSet<_> =
            work.iter().map(|s| s.seat_id.clone()).collect();
        assert!(
            screens.len() >= 3,
            "work spread over several screens: {screens:?}"
        );
        // Some steps really overlapped in time.
        let spans: Vec<(i64, i64)> = work
            .iter()
            .filter_map(|s| Some((at(s, "started")?, at(s, "finished")?)))
            .collect();
        let overlapped = spans
            .iter()
            .enumerate()
            .any(|(i, a)| spans.iter().skip(i + 1).any(|b| a.0 < b.1 && b.0 < a.1));
        assert!(
            overlapped,
            "independent steps ran at the same time: {spans:?}"
        );
        let final_key = d.store.team_run(&team.id).unwrap().plan.unwrap()["final_step"]
            .as_str()
            .unwrap()
            .to_owned();
        let last = work
            .iter()
            .find(|s| s.plan_key.as_deref() == Some(final_key.as_str()))
            .unwrap();
        let page = std::fs::read_to_string(last.staging.clone().unwrap().join("index.html"))
            .unwrap()
            .to_lowercase();
        println!("index.html: {} bytes", page.len());
        assert!(
            page.contains("espresso") && page.contains("finland"),
            "the page uses the researched facts"
        );
    }

    #[test]
    fn a_step_starts_only_when_everything_it_needs_has_completed() {
        let steps = vec![
            step("a", "organize", "completed", &[]),
            step("b", "summarize", "running", &[]),
            step("c", "index", "blocked", &["a", "b"]),
        ];
        assert_eq!(
            plan_advance(&steps),
            Advance::default(),
            "summarize still running"
        );
        let steps = vec![
            step("a", "organize", "completed", &[]),
            step("b", "summarize", "completed", &[]),
            step("c", "index", "blocked", &["a", "b"]),
        ];
        assert_eq!(plan_advance(&steps).queue, vec!["c".to_owned()]);
    }

    #[test]
    fn a_failed_prerequisite_skips_what_depends_on_it_and_nothing_else() {
        let steps = vec![
            step("a", "organize", "failed", &[]),
            step("b", "summarize", "completed", &[]),
            step("c", "index", "blocked", &["a", "b"]),
            step("d", "review", "blocked", &["b"]),
        ];
        let next = plan_advance(&steps);
        assert_eq!(next.skip, vec![("c".to_owned(), "organize".to_owned())]);
        assert_eq!(next.queue, vec!["d".to_owned()]);
    }

    #[test]
    fn relative_and_dotted_paths_are_refused() {
        let invalid = PathBuf::from("/nonexistent-invalid-path");
        assert_eq!(normalize(Path::new("reports/x.txt")), invalid);
        // An inner `.` is dropped by Rust's path parsing (`/u/./x` is `/u/x`),
        // so it can't change where a path points.
        assert_eq!(
            normalize(Path::new("/u/./x.txt")),
            PathBuf::from("/u/x.txt")
        );
        assert_eq!(normalize(Path::new("/u/a/../x.txt")), invalid);
    }

    fn move_action(from: &Path, to: &Path, overwrite: bool) -> DeskAction {
        DeskAction {
            id: 1,
            task_id: "t".into(),
            kind: "move".into(),
            payload: json!({ "from": from, "to": to, "overwrite": overwrite }),
            needs_approval: overwrite,
            state: "proposed".into(),
            outcome: None,
        }
    }

    #[test]
    fn moves_stay_inside_folders_that_allow_changes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let reports = root.join("reports");
        let outside = root.join("outside");
        std::fs::create_dir_all(&reports).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, reports.join("escape")).unwrap();
        let grants = vec![Grant {
            id: 1,
            path: reports.clone(),
            kind: GrantKind::Folder,
            access: Access {
                read: true,
                send: true,
                modify: true,
            },
            created_at: 0,
            revoked_at: None,
        }];
        let file = |name: &str| {
            let p = reports.join(name);
            std::fs::write(&p, name).unwrap();
            p
        };
        // A normal move into a new subfolder works.
        let jan = file("jan.txt");
        assert!(apply_move(
            &move_action(&jan, &reports.join("2026-01/jan.txt"), false),
            &grants
        )
        .is_ok());
        assert!(reports.join("2026-01/jan.txt").exists());
        // Through a symlinked folder that points outside: refused.
        let feb = file("feb.txt");
        assert!(apply_move(
            &move_action(&feb, &reports.join("escape/feb.txt"), false),
            &grants
        )
        .is_err());
        assert!(!outside.join("feb.txt").exists());
        // Climbing out with `..`: refused.
        assert!(apply_move(
            &move_action(&feb, &reports.join("../feb.txt"), false),
            &grants
        )
        .is_err());
        // Overwriting needs the overwrite the user approved.
        let mar = file("mar.txt");
        let taken = file("taken.txt");
        assert!(apply_move(&move_action(&mar, &taken, false), &grants).is_err());
        assert_eq!(std::fs::read_to_string(&taken).unwrap(), "taken.txt");
        // Revoked: refused.
        let mut revoked = grants.clone();
        revoked[0].revoked_at = Some(1);
        assert!(apply_move(&move_action(&mar, &reports.join("m.txt"), false), &revoked).is_err());
        assert!(mar.exists());
    }

    #[test]
    fn the_prompt_lists_only_shared_grants_and_says_codex_cant_change_files() {
        let g = |id, path: &str, send, modify| Grant {
            id,
            path: path.into(),
            kind: GrantKind::Folder,
            access: Access {
                read: true,
                send,
                modify,
            },
            created_at: 0,
            revoked_at: None,
        };
        let grants = vec![
            g(1, "/u/reports", true, true),
            g(2, "/u/private", false, false),
        ];
        let modifiable: Vec<&Grant> = grants.iter().filter(|g| g.access.modify).collect();
        let p = build_prompt(
            "Index these",
            Some("Your role for this task: Summarizer."),
            None,
            None,
            &grants,
            &[],
            &modifiable,
            Path::new("/s/out"),
        );
        assert!(p.contains("Your role for this task: Summarizer."));
        assert!(p.contains("/u/reports"));
        assert!(!p.contains("/u/private"));
        assert!(p.contains("You can't change the user's files"));
        assert!(p.contains(MOVES_FILE));
    }
}
