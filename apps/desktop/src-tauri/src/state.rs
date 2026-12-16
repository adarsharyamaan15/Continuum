//! Application state: one store, one orchestrator, the real agents, and a
//! forwarder that streams engine events to the window.

use crate::resolver::UiResolver;
use continuum_agents::claude::ClaudeCodeAdapter;
use continuum_agents::codex::CodexAdapter;
use continuum_agents::AgentRegistry;
use continuum_core::{AgentEvent, AgentId, Clock, ProjectId, SystemClock, TaskId, TaskState};
use continuum_orchestrator::{Orchestrator, OrchestratorConfig, OrchestratorEvent};
use continuum_storage::Store;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};
use tokio::sync::broadcast::error::RecvError;

pub const ENGINE_EVENT: &str = "continuum-event";

#[derive(Serialize, Clone)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ViewEvent {
    State {
        from: TaskState,
        to: TaskState,
        reason: String,
    },
    Agent {
        agent: AgentId,
        event: AgentEvent,
    },
    System {
        kind: String,
        detail: serde_json::Value,
    },
    Checkpoint {
        reason: String,
        valid: bool,
    },
    TaskFinished {
        outcome: String,
        detail: Option<String>,
    },
}

#[derive(Serialize, Clone)]
pub struct UiEvent {
    pub project_id: String,
    pub task_id: String,
    #[serde(flatten)]
    pub body: ViewEvent,
}

pub struct AppState {
    pub app: AppHandle,
    pub data_dir: std::path::PathBuf,
    pub store: Arc<Store>,
    pub orchestrator: Arc<Orchestrator>,
    pub codex: Arc<CodexAdapter>,
    pub claude: Arc<ClaudeCodeAdapter>,
    pub acp: Vec<Arc<continuum_agents::acp::AcpAdapter>>,
    pub acp_error: Option<String>,
    pub resolver: Arc<UiResolver>,
    pub desk: Arc<crate::desk::DeskManager>,
    /// Telegram remote control.
    pub remote: Arc<crate::remote::Remote>,
    /// Projects with a task currently running.
    pub running: Mutex<HashSet<ProjectId>>,
}

impl AppState {
    pub fn open(app: AppHandle, data_dir: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        std::fs::create_dir_all(data_dir)?;
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let store = Arc::new(Store::open(&data_dir.join("continuum.db"), clock.clone())?);
        let codex = Arc::new(CodexAdapter::new(clock.clone()));
        let claude = Arc::new(ClaudeCodeAdapter::new(clock.clone()));
        let mut registry = AgentRegistry::new();
        registry.register(codex.clone()).register(claude.clone());
        let (configs, acp_error) = match crate::agents::load(data_dir) {
            Ok(configs) => (configs, None),
            Err(error) => (Vec::new(), Some(error)),
        };
        let mut acp = Vec::new();
        for config in configs {
            let adapter = Arc::new(continuum_agents::acp::AcpAdapter::new(
                config,
                clock.clone(),
            )?);
            registry.register(adapter.clone());
            acp.push(adapter);
        }
        let resolver = Arc::new(UiResolver::new(app.clone(), store.clone()));
        let orchestrator = Arc::new(Orchestrator::new(
            store.clone(),
            registry,
            clock,
            resolver.clone(),
            OrchestratorConfig::default(),
        )?);
        // Tasks that were running when the app last quit become "interrupted";
        // the user can resume them from the window.
        // Also finds and stops agent processes left running by a crash.
        tauri::async_runtime::block_on(orchestrator.recover_after_restart())?;

        let mut events = orchestrator.subscribe();
        let forward_app = app.clone();
        let forward_store = store.clone();
        tauri::async_runtime::spawn(async move {
            let mut projects: HashMap<TaskId, String> = HashMap::new();
            loop {
                let event = match events.recv().await {
                    Ok(e) => e,
                    Err(RecvError::Lagged(_)) => continue,
                    Err(RecvError::Closed) => break,
                };
                let (task, body) = match event {
                    OrchestratorEvent::StateChanged {
                        task,
                        from,
                        to,
                        reason,
                    } => (task, ViewEvent::State { from, to, reason }),
                    OrchestratorEvent::Agent {
                        task, agent, event, ..
                    } => (task, ViewEvent::Agent { agent, event }),
                    OrchestratorEvent::System { task, kind, detail } => {
                        (task, ViewEvent::System { kind, detail })
                    }
                    OrchestratorEvent::CheckpointSaved {
                        task,
                        reason,
                        valid,
                        ..
                    } => (task, ViewEvent::Checkpoint { reason, valid }),
                };
                let project_id = projects
                    .entry(task.clone())
                    .or_insert_with(|| {
                        forward_store
                            .task(&task)
                            .map(|t| t.project_id.to_string())
                            .unwrap_or_default()
                    })
                    .clone();
                let _ = forward_app.emit(
                    ENGINE_EVENT,
                    UiEvent {
                        project_id,
                        task_id: task.to_string(),
                        body,
                    },
                );
            }
        });

        let desk = Arc::new(crate::desk::DeskManager::new(
            crate::desk::window_notifier(app.clone()),
            store.clone(),
            data_dir,
            codex.clone(),
            claude.clone(),
        ));
        // The orchestrator's first decision shouldn't wait on agent checks.
        desk.warm();
        let remote = Arc::new(crate::remote::Remote::new(app.clone(), store.clone()));
        Ok(Self {
            desk,
            remote,
            app,
            data_dir: data_dir.to_path_buf(),
            store,
            orchestrator,
            codex,
            claude,
            acp,
            acp_error,
            resolver,
            running: Mutex::new(HashSet::new()),
        })
    }
}
