//! The core safety invariant, tested with REAL external processes:
//!
//! > No incoming agent may start writing until the outgoing execution
//! > environment is confirmed safe.
//!
//! The outgoing "agent" here is a real shell process tree that keeps writing
//! into the workspace. The incoming agent is Mock Codex (in-process). Only the
//! quota reading that triggers the handoff is simulated.
#![cfg(unix)]

use async_trait::async_trait;
use continuum_agents::mock::demo::{self, S1_VALIDATION_MODULE as S1};
use continuum_agents::mock::{MockAgent, MockScript, MOCK_CODEX_ID};
use continuum_agents::process::{finalize_execution, process_started_event, ChangeTracker};
use continuum_agents::{
    AdapterError, AgentAdapter, AgentDescriptor, AgentKind, AgentRegistry, AgentRun, Availability,
    Capabilities, ExecutionRequest,
};
use continuum_core::{
    AcceptanceCriterion, AgentEvent, AgentId, Clock, ControlSignal, ManualClock, Provenance,
    QuotaSignal, StopReason, TaskId, TelemetrySource, UsageWindowReading,
};
use continuum_orchestrator::{Orchestrator, OrchestratorConfig, ScriptedResolver, TaskOutcome};
use continuum_storage::{EventSource, Store};
use continuum_supervisor::{list_processes, SupervisedProcess};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::process::Command;
use tokio::sync::mpsc;

const EXTERNAL_ID: &str = "external-writer";
const ESCAPER: &str = "import os,time; os.setsid(); open('escaper.pid','w').write(str(os.getpid())); f=open('escaped.txt','a')\nwhile True:\n    f.write('x\\n'); f.flush(); time.sleep(0.02)";

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// A process tree that keeps writing until it is stopped.
    Cooperative,
    /// A descendant escapes the process group and is orphaned before the
    /// supervisor can see it.
    Escape,
    /// The app "crashes": the supervisor is leaked without any cleanup.
    CrashLeak,
}

struct ExternalAgent {
    descriptor: AgentDescriptor,
    clock: Arc<dyn Clock>,
    mode: Mode,
    pgid: Arc<Mutex<Option<i32>>>,
}

impl ExternalAgent {
    fn new(clock: Arc<dyn Clock>, mode: Mode) -> Self {
        Self {
            descriptor: AgentDescriptor {
                id: AgentId::new(EXTERNAL_ID),
                display_name: "External writer (test process)".into(),
                kind: AgentKind::Mock,
                simulated: true,
                // A real external process, but test-only and in-process
                // fenced for writes it makes through Continuum: declared as
                // a simulated agent for eligibility purposes.
                capabilities: Capabilities::simulated(),
            },
            clock,
            mode,
            pgid: Arc::new(Mutex::new(None)),
        }
    }
}

async fn wait_for(path: &Path) {
    for _ in 0..250 {
        if path.exists() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("{} never appeared", path.display());
}

#[async_trait]
impl AgentAdapter for ExternalAgent {
    fn descriptor(&self) -> &AgentDescriptor {
        &self.descriptor
    }
    async fn availability(&self) -> Availability {
        Availability::Available
    }
    async fn quota_snapshot(&self) -> Vec<QuotaSignal> {
        Vec::new()
    }
    async fn assurance(&self, _workspace: &Path) -> continuum_core::capability::Assurance {
        // Test agent: no provider, no billing.
        continuum_core::capability::Assurance::simulated()
    }
    async fn start(&self, request: ExecutionRequest) -> Result<AgentRun, AdapterError> {
        let (tx, events) = mpsc::channel(64);
        let (control, mut rx) = mpsc::channel(16);
        let root = request.writer.workspace_root().to_path_buf();
        let clock = Arc::clone(&self.clock);
        let mode = self.mode;
        let pgid_slot = Arc::clone(&self.pgid);
        let completion = tokio::spawn(async move {
            let mut tracker = ChangeTracker::new(&root);
            let script = match mode {
                Mode::Escape => format!("echo ok > started.txt; python3 -c \"{ESCAPER}\" & exit 0"),
                _ => "echo ok > started.txt; ( while :; do echo tick >> ext.log; sleep 0.02; done ) & wait".into(),
            };
            let mut command = Command::new("sh");
            command.arg("-c").arg(script).current_dir(&root);
            let mut process = SupervisedProcess::spawn(&mut command).expect("spawn");
            *pgid_slot.lock().expect("lock") = Some(process.identity().pgid);
            let _ = tx
                .send(process_started_event(&process, "test writer"))
                .await;
            wait_for(&root.join("started.txt")).await;
            if mode == Mode::Escape {
                wait_for(&root.join("escaper.pid")).await;
            }
            let _ = tx
                .send(AgentEvent::SubtaskStarted { subtask: S1.into() })
                .await;
            let _ = tx
                .send(AgentEvent::SubtaskCompleted { subtask: S1.into() })
                .await;
            if mode == Mode::CrashLeak {
                // Hard crash: no cleanup will ever run for these processes.
                std::mem::forget(process);
                std::future::pending::<()>().await;
                unreachable!();
            }
            let now = clock.now_ms();
            let signal = QuotaSignal::Reading {
                reading: UsageWindowReading {
                    window: "five_hour".into(),
                    used_percent: Some(90.0),
                    window_minutes: Some(300),
                    resets_at: Some(now + 5 * 3_600_000),
                    provenance: Provenance::Confirmed,
                    source: TelemetrySource::Mock,
                    observed_at: now,
                },
            };
            let _ = tx.send(AgentEvent::Quota { signal }).await;
            // The external process keeps writing whatever the orchestrator says.
            while let Some(signal) = rx.recv().await {
                if matches!(
                    signal,
                    ControlSignal::RequestGracefulStop | ControlSignal::Cancel
                ) {
                    break;
                }
            }
            let safety = finalize_execution(&mut process, &root).await;
            tracker.flush(&tx).await;
            let _ = tx
                .send(AgentEvent::Stopped {
                    reason: StopReason::GracefulStop,
                })
                .await;
            safety
        });
        Ok(AgentRun {
            events,
            control,
            completion,
        })
    }
}

struct Setup {
    _dir: tempfile::TempDir,
    root: std::path::PathBuf,
    db: std::path::PathBuf,
    clock: Arc<ManualClock>,
    store: Arc<Store>,
    external: Arc<ExternalAgent>,
    codex: Arc<MockAgent>,
    orch: Arc<Orchestrator>,
    task: TaskId,
}

/// Kills anything a test started even if an assertion fails, so a broken
/// test can never leave a writer running.
impl Drop for Setup {
    fn drop(&mut self) {
        if let Ok(Some(pgid)) = self.external.pgid.lock().map(|g| *g) {
            let _ = std::process::Command::new("kill")
                .args(["-9", "--", &format!("-{pgid}")])
                .status();
        }
        if let Ok(pid) = std::fs::read_to_string(self.root.join("escaper.pid")) {
            let _ = std::process::Command::new("kill")
                .args(["-9", pid.trim()])
                .status();
        }
    }
}

fn setup(mode: Mode) -> Setup {
    let dir = tempfile::tempdir().expect("tmp");
    let root = dir.path().join("workspace");
    std::fs::create_dir_all(&root).expect("mkdir");
    demo::seed_workspace(&root).expect("seed");
    let db = dir.path().join("state.db");
    let clock = Arc::new(ManualClock::new(1_800_000_000_000));
    let store = Arc::new(Store::open(&db, clock.clone()).expect("store"));
    let external = Arc::new(ExternalAgent::new(clock.clone(), mode));
    let codex = Arc::new(MockAgent::codex(clock.clone(), MockScript::new()));
    let orch = orchestrator(&store, &clock, &external, &codex);
    let project = orch.create_project(&root).expect("project");
    let mut spec = demo::task_spec();
    spec.acceptance_criteria = vec![AcceptanceCriterion::AllSubtasksCompleted];
    let task = orch.submit_task(&project, &spec).expect("task");
    Setup {
        _dir: dir,
        root,
        db,
        clock,
        store,
        external,
        codex,
        orch,
        task,
    }
}

fn orchestrator(
    store: &Arc<Store>,
    clock: &Arc<ManualClock>,
    external: &Arc<ExternalAgent>,
    codex: &Arc<MockAgent>,
) -> Arc<Orchestrator> {
    let mut registry = AgentRegistry::new();
    registry.register(external.clone()).register(codex.clone());
    let clock: Arc<dyn Clock> = clock.clone();
    Arc::new(
        Orchestrator::new(
            store.clone(),
            registry,
            clock,
            Arc::new(ScriptedResolver::approve_for_task()),
            OrchestratorConfig::default(),
        )
        .expect("orchestrator"),
    )
}

fn group_alive(pgid: i32) -> bool {
    list_processes().expect("ps").iter().any(|p| p.pgid == pgid)
}

fn system_seq(store: &Store, task: &TaskId, kind: &str) -> Vec<i64> {
    store
        .events(task)
        .expect("events")
        .iter()
        .filter(|e| e.source == EventSource::System && e.kind == kind)
        .map(|e| e.seq)
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn replacement_starts_only_after_the_outgoing_process_tree_is_confirmed_gone() {
    let s = setup(Mode::Cooperative);
    assert_eq!(
        s.orch.run_task(&s.task).await.expect("run"),
        TaskOutcome::Completed
    );

    let pgid = s.external.pgid.lock().expect("lock").expect("spawned");
    assert!(!group_alive(pgid), "outgoing process group must be gone");

    // Ordering: the release is recorded before Codex produces any event.
    let released = system_seq(&s.store, &s.task, "execution_released");
    let first_codex = s
        .store
        .events(&s.task)
        .expect("events")
        .iter()
        .find(|e| e.agent.as_ref().map(AgentId::as_str) == Some(MOCK_CODEX_ID))
        .map(|e| e.seq)
        .expect("codex ran");
    assert!(
        released.iter().any(|&seq| seq < first_codex),
        "codex started before the release"
    );

    // The external writer has really stopped writing.
    let size = std::fs::metadata(s.root.join("ext.log"))
        .expect("log")
        .len();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        std::fs::metadata(s.root.join("ext.log"))
            .expect("log")
            .len(),
        size
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unverifiable_shutdown_quarantines_the_workspace_until_it_is_safe() {
    let s = setup(Mode::Escape);
    let outcome = s.orch.run_task(&s.task).await.expect("run");
    let TaskOutcome::Paused { reason } = outcome else {
        panic!("expected a safety pause, got {outcome:?}");
    };
    assert!(reason.contains("Stopped for safety"), "{reason}");
    assert!(reason.contains("escaped.txt"), "{reason}");
    assert_eq!(
        s.codex.log().runs,
        0,
        "no agent may start while a writer may still be active"
    );

    // While the escaped writer is still active, resuming is refused again.
    let again = s.orch.run_task(&s.task).await.expect("run");
    assert!(matches!(again, TaskOutcome::Paused { .. }));
    assert_eq!(s.codex.log().runs, 0);

    // The user stops the stray process; Continuum re-verifies and resumes.
    let pid = std::fs::read_to_string(s.root.join("escaper.pid")).expect("pid");
    let _ = std::process::Command::new("kill")
        .args(["-9", pid.trim()])
        .status();
    assert_eq!(
        s.orch.run_task(&s.task).await.expect("resume"),
        TaskOutcome::Completed
    );
    assert_eq!(s.codex.log().runs, 1);
    assert!(!system_seq(&s.store, &s.task, "execution_unsafe").is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn processes_left_by_an_app_crash_are_stopped_on_restart() {
    let s = setup(Mode::CrashLeak);
    let orch = s.orch.clone();
    let task = s.task.clone();
    let handle = tokio::spawn(async move { orch.run_task(&task).await });
    let store = s.store.clone();
    let task = s.task.clone();
    for _ in 0..250 {
        if store
            .completed_subtasks(&task)
            .map(|c| !c.is_empty())
            .unwrap_or(false)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let pgid = s.external.pgid.lock().expect("lock").expect("spawned");
    handle.abort();
    let _ = handle.await;
    assert!(group_alive(pgid), "the crash left the writer running");

    // A new app instance: the process record in the event log is enough to
    // find and stop the orphaned writer before anything else happens.
    let store_b = Arc::new(Store::open(&s.db, s.clock.clone()).expect("reopen"));
    let external_b = Arc::new(ExternalAgent::new(s.clock.clone(), Mode::Cooperative));
    let codex_b = Arc::new(MockAgent::codex(s.clock.clone(), MockScript::new()));
    let orch_b = orchestrator(&store_b, &s.clock, &external_b, &codex_b);
    orch_b.recover_after_restart().await.expect("recover");
    assert!(
        !group_alive(pgid),
        "restart recovery must stop the orphaned writer"
    );
    assert!(!system_seq(&store_b, &s.task, "execution_released").is_empty());
}
