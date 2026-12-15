//! LIVE tests: real Codex through the whole Continuum engine (eligibility,
//! orchestration, change tracking, checkpoints, supervised shutdown).
//!
//! Ignored by default because they use the developer's own ChatGPT plan.
//! Each runs in a fresh temporary Git folder, is bounded by a timeout, and
//! denies every permission request (nothing may leave the sandbox).
//!
//! ```text
//! cargo test -p continuum-orchestrator --test live_codex_orchestrated -- --ignored --nocapture --test-threads 1
//! ```
#![cfg(unix)]

use continuum_agents::codex::CodexAdapter;
use continuum_agents::AgentRegistry;
use continuum_core::operation::{Certainty, Lifecycle};
use continuum_core::{
    AcceptanceCriterion, Clock, Decision, GrantScope, Subtask, SystemClock, TaskId, TaskSpec,
};
use continuum_orchestrator::{Orchestrator, OrchestratorConfig, ScriptedResolver, TaskOutcome};
use continuum_storage::{EventSource, Store};
use continuum_supervisor::list_processes;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Live {
    dir: tempfile::TempDir,
    store: Arc<Store>,
    orch: Arc<Orchestrator>,
}

fn setup() -> Live {
    let dir = tempfile::tempdir().expect("tmp");
    let root = dir.path().join("project");
    std::fs::create_dir_all(&root).expect("mkdir");
    let _ = std::process::Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["init", "-q"])
        .status();
    let (store, orch, _) = engine(dir.path());
    Live { dir, store, orch }
}

/// A Continuum instance over `dir/state.db` with only the real Codex
/// adapter. Every escalation and every review is refused: nothing may leave
/// the sandbox, and nothing uncertain is continued.
fn engine(dir: &Path) -> (Arc<Store>, Arc<Orchestrator>, Arc<ScriptedResolver>) {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let store = Arc::new(Store::open(&dir.join("state.db"), clock.clone()).expect("store"));
    let mut registry = AgentRegistry::new();
    registry.register(Arc::new(CodexAdapter::new(clock.clone())));
    let resolver = Arc::new(ScriptedResolver::new(Decision::Deny, GrantScope::Once));
    let orch = Arc::new(
        Orchestrator::new(
            store.clone(),
            registry,
            clock,
            resolver.clone(),
            OrchestratorConfig::default(),
        )
        .expect("orchestrator"),
    );
    (store, orch, resolver)
}

/// Prints the ledger and returns it.
fn ledger(store: &Store, task: &TaskId) -> Vec<continuum_storage::OperationRecord> {
    let ops = store.operations(task).expect("ledger");
    for op in &ops {
        let state = op.state();
        println!(
            "ledger: run={} agent={} session={:?} item={:?} subtask={:?} subject={:?}\n        lifecycle={:?} certainty={:?} scope={:?} evidence={:?} notes={:?}\n        events={:?}",
            op.run,
            op.agent,
            op.observation.session,
            op.observation.item,
            op.subtask,
            op.observation.subject,
            state.lifecycle,
            state.certainty,
            state.scope,
            state.scope_evidence,
            state.notes,
            op.events
        );
    }
    ops
}

fn run_ids(store: &Store, task: &TaskId) -> Vec<String> {
    events(store, task, "run_started")
        .iter()
        .filter_map(|e| e["run"].as_str().map(str::to_owned))
        .collect()
}

fn spec(request: &str, criteria: Vec<AcceptanceCriterion>) -> TaskSpec {
    TaskSpec {
        objective: request.into(),
        acceptance_criteria: criteria,
        constraints: vec!["Work only inside the project folder.".into()],
        subtasks: vec![Subtask {
            id: "request".into(),
            title: request.into(),
            idempotent: true,
        }],
        preferred_agents: vec![],
        models: Default::default(),
    }
}

fn events(store: &Store, task: &TaskId, kind: &str) -> Vec<serde_json::Value> {
    store
        .events(task)
        .expect("events")
        .into_iter()
        .filter(|e| e.kind == kind)
        .map(|e| e.payload)
        .collect()
}

fn recorded_groups(store: &Store, task: &TaskId) -> Vec<i32> {
    events(store, task, "process_started")
        .iter()
        .filter_map(|p| p["pgid"].as_i64().and_then(|v| i32::try_from(v).ok()))
        .collect()
}

fn group_alive(pgid: i32) -> bool {
    list_processes().expect("ps").iter().any(|p| p.pgid == pgid)
}

/// PIDs whose full command line contains `needle`.
fn processes_matching(needle: &str) -> Vec<i32> {
    let out = std::process::Command::new("ps")
        .args(["-A", "-o", "pid=,command="])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| l.contains(needle) && !l.contains("ps -A -o"))
        .filter_map(|l| l.split_whitespace().next()?.parse().ok())
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "uses the real Codex CLI and the developer's ChatGPT plan"]
async fn codex_full_workflow_through_the_engine() {
    let live = setup();
    let root = live.dir.path().join("project");
    let project = live.orch.create_project(&root).expect("project");
    let request = "Create a file named hello.txt whose entire content is the single line: hello from continuum. Do not create or change anything else.";
    let task = live
        .orch
        .submit_task(
            &project,
            &spec(
                request,
                vec![
                    AcceptanceCriterion::FileContains {
                        path: "hello.txt".into(),
                        needle: "hello from continuum".into(),
                    },
                    AcceptanceCriterion::AllSubtasksCompleted,
                ],
            ),
        )
        .expect("task");

    let started = Instant::now();
    let outcome = tokio::time::timeout(Duration::from_secs(300), live.orch.run_task(&task))
        .await
        .expect("finished within 5 minutes")
        .expect("run");
    println!("outcome: {outcome:?} after {:?}", started.elapsed());

    // Eligibility and authentication.
    for selection in events(&live.store, &task, "agent_selection") {
        println!("selection: {}", selection["considered"]);
    }
    for blocked in events(&live.store, &task, "eligibility_changed") {
        println!("eligibility changed: {blocked}");
    }
    assert_eq!(outcome, TaskOutcome::Completed);

    // A real turn, its final status, and change reconciliation.
    let writes = events(&live.store, &task, "file_written");
    println!("file_written events: {writes:?}");
    assert!(writes.iter().any(|w| w["path"] == "hello.txt"));
    assert!(std::fs::read_to_string(root.join("hello.txt"))
        .expect("hello.txt")
        .contains("hello from continuum"));
    let readings: Vec<serde_json::Value> = live
        .store
        .quota_signals()
        .expect("quota")
        .into_iter()
        .map(|q| q.signal)
        .collect();
    println!("quota signals: {}", readings.len());
    assert!(
        readings
            .iter()
            .any(|s| s["reading"]["provenance"] == "confirmed"
                && s["reading"]["source"] == "provider")
    );

    // Checkpoint validation.
    let checkpoints = live.store.checkpoints(&task).expect("checkpoints");
    for cp in &checkpoints {
        println!("checkpoint {} valid={}", cp.reason, cp.valid);
    }
    assert!(checkpoints
        .iter()
        .any(|c| c.reason == "completion" && c.valid));

    // Supervised shutdown, verified.
    assert!(!events(&live.store, &task, "execution_released").is_empty());
    assert!(events(&live.store, &task, "execution_unsafe").is_empty());
    let groups = recorded_groups(&live.store, &task);
    assert!(!groups.is_empty());
    for pgid in groups {
        assert!(!group_alive(pgid), "process group {pgid} survived");
    }
    let system_kinds: Vec<String> = live
        .store
        .events(&task)
        .expect("events")
        .into_iter()
        .filter(|e| e.source == EventSource::System)
        .map(|e| e.kind)
        .collect();
    println!("system events: {system_kinds:?}");

    // The ledger: real Codex items, correlated with this run and thread.
    let ops = ledger(&live.store, &task);
    let runs = run_ids(&live.store, &task);
    assert_eq!(runs.len(), 1);
    assert!(!ops.is_empty(), "Codex reported at least one operation");
    for op in &ops {
        assert_eq!(op.run, runs[0]);
        assert!(op
            .observation
            .session
            .as_deref()
            .is_some_and(|s| !s.is_empty()));
        assert!(op
            .observation
            .item
            .as_deref()
            .is_some_and(|i| !i.is_empty()));
        assert_eq!(op.subtask.as_deref(), Some("request"));
        let state = op.state();
        assert!(
            !state.lifecycle.is_open(),
            "nothing left open after a clean run"
        );
        assert_ne!(state.certainty, Certainty::Unknown);
    }
    assert!(live
        .orch
        .operation_summaries(&task)
        .expect("summaries")
        .iter()
        .all(|o| !o.needs_decision));
    let completion = checkpoints
        .iter()
        .find(|c| c.reason == "completion")
        .expect("completion checkpoint");
    println!(
        "completion checkpoint operations: {}",
        completion.payload["operations"]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "uses the real Codex CLI and the developer's ChatGPT plan"]
async fn codex_cancellation_stops_the_running_command() {
    let live = setup();
    let root = live.dir.path().join("project");
    let project = live.orch.create_project(&root).expect("project");
    let marker = format!("sleep {}", 25);
    let request = format!(
        "Run the shell command `{marker}` and wait for it to finish. After it finishes, create a file named done.txt containing: done. Do nothing else."
    );
    let task = live
        .orch
        .submit_task(&project, &spec(&request, vec![]))
        .expect("task");
    let orch = live.orch.clone();
    let task_for_run = task.clone();
    let run = tokio::spawn(async move { orch.run_task(&task_for_run).await });

    // Wait until Codex is actually running the command.
    let deadline = Instant::now() + Duration::from_secs(120);
    let sleepers = loop {
        let found = processes_matching(&marker);
        if !found.is_empty() {
            break found;
        }
        assert!(Instant::now() < deadline, "Codex never started `{marker}`");
        tokio::time::sleep(Duration::from_millis(250)).await;
    };
    println!("command running as pids {sleepers:?}; cancelling");
    let cancel_at = Instant::now();
    assert!(live.orch.cancel(&task).expect("cancel"));
    let outcome = tokio::time::timeout(Duration::from_secs(120), run)
        .await
        .expect("stopped within 2 minutes")
        .expect("join")
        .expect("run");
    println!(
        "outcome: {outcome:?}, {:?} after cancel",
        cancel_at.elapsed()
    );

    let survivors: Vec<i32> = sleepers
        .into_iter()
        .filter(|p| processes_matching(&marker).contains(p))
        .collect();
    let released = events(&live.store, &task, "execution_released");
    let unsafe_events = events(&live.store, &task, "execution_unsafe");
    println!(
        "released: {}, unsafe: {unsafe_events:?}, survivors: {survivors:?}",
        released.len()
    );
    for pgid in recorded_groups(&live.store, &task) {
        println!("group {pgid} alive: {}", group_alive(pgid));
    }
    // Clean up before asserting, in case anything escaped.
    for pid in &survivors {
        let _ = std::process::Command::new("kill")
            .args(["-9", &pid.to_string()])
            .status();
    }
    assert!(
        survivors.is_empty(),
        "the command Codex was running must be stopped"
    );
    assert!(
        !root.join("done.txt").exists(),
        "work after the cancel point must not happen"
    );
    assert!(
        matches!(outcome, TaskOutcome::Cancelled) || !unsafe_events.is_empty(),
        "either a clean cancel or an explicit safety pause, got {outcome:?}"
    );

    // The ledger keeps the cancelled command as uncertain, needing review.
    let ops = ledger(&live.store, &task);
    let sleep = ops
        .iter()
        .find(|o| o.observation.subject.contains(&marker))
        .expect("the running command is in the ledger");
    let state = sleep.state();
    assert!(matches!(
        state.lifecycle,
        Lifecycle::Interrupted | Lifecycle::Cancelled | Lifecycle::Failed
    ));
    assert_ne!(state.certainty, Certainty::Confirmed);
    let summary = live
        .orch
        .operation_summaries(&task)
        .expect("summaries")
        .into_iter()
        .find(|o| o.id == sleep.id)
        .expect("summary");
    println!(
        "summary: needs_decision={} redo_pending={}",
        summary.needs_decision, summary.redo_pending
    );
    assert!(
        summary.needs_decision,
        "an interrupted command must be reviewed before any resumption"
    );
    let cancellation = live
        .store
        .checkpoints(&task)
        .expect("checkpoints")
        .into_iter()
        .find(|c| c.reason == "cancellation")
        .expect("cancellation checkpoint");
    assert!(cancellation.payload["operations"]
        .as_array()
        .is_some_and(|a| a.iter().any(|o| o["needs_decision"] == true)));
}

const CRASH_ENV: &str = "CONTINUUM_LIVE_CRASH_CHILD";

/// Phase 1 of the restart test, run in a child process that the parent
/// kills with SIGKILL (no destructors run). Does nothing unless the parent
/// set the environment variable.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "child process of codex_restart_after_a_real_app_crash"]
async fn codex_restart_child_phase() {
    let Ok(spec) = std::env::var(CRASH_ENV) else {
        return;
    };
    let (dir, task) = spec.split_once('|').expect("dir|task");
    let (_store, orch, _) = engine(Path::new(dir));
    let _ = orch.run_task(&TaskId::new(task)).await;
    // Should never get here: the parent kills this process mid-run.
    tokio::time::sleep(Duration::from_secs(600)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "uses the real Codex CLI and the developer's ChatGPT plan"]
async fn codex_restart_after_a_real_app_crash() {
    let live = setup();
    let root = live.dir.path().join("project");
    let project = live.orch.create_project(&root).expect("project");
    let marker = "sleep 33";
    let request = format!(
        "Run the shell command `{marker}` and wait for it to finish. After it finishes, create a file named done.txt containing: done. Do nothing else."
    );
    let task = live
        .orch
        .submit_task(&project, &spec(&request, vec![]))
        .expect("task");
    drop(live.orch);

    // Phase 1 in a separate process: a real app instance that will die.
    let mut child = std::process::Command::new(std::env::current_exe().expect("exe"))
        .args([
            "--ignored",
            "--exact",
            "codex_restart_child_phase",
            "--nocapture",
        ])
        .env(CRASH_ENV, format!("{}|{task}", live.dir.path().display()))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("child");
    let deadline = Instant::now() + Duration::from_secs(150);
    let sleepers = loop {
        let found = processes_matching(marker);
        let started = ledger(&live.store, &task)
            .iter()
            .any(|o| o.observation.subject.contains(marker));
        if !found.is_empty() && started {
            break found;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("Codex never started `{marker}`");
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    };
    // The crash: SIGKILL, so nothing in the child gets to clean up.
    child.kill().expect("kill child");
    let _ = child.wait();
    println!("app killed while Codex ran `{marker}` as pids {sleepers:?}");
    let orphaned: Vec<i32> = sleepers
        .iter()
        .copied()
        .filter(|p| processes_matching(marker).contains(p))
        .collect();
    println!("still running after the crash: {orphaned:?}");

    // Phase 2: a new app instance on the same database.
    let (store, orch, resolver) = engine(live.dir.path());
    orch.recover_after_restart().await.expect("recover");
    let survivors: Vec<i32> = sleepers
        .iter()
        .copied()
        .filter(|p| processes_matching(marker).contains(p))
        .collect();
    for pid in &survivors {
        let _ = std::process::Command::new("kill")
            .args(["-9", &pid.to_string()])
            .status();
    }
    let groups = recorded_groups(&store, &task);
    for pgid in &groups {
        println!("group {pgid} alive after recovery: {}", group_alive(*pgid));
    }
    assert!(
        survivors.is_empty(),
        "restart recovery must stop the orphaned command"
    );
    assert!(groups.iter().all(|g| !group_alive(*g)));

    let ops = ledger(&store, &task);
    let sleep = ops
        .iter()
        .find(|o| o.observation.subject.contains(marker))
        .expect("in the ledger");
    let state = sleep.state();
    assert_eq!(
        (state.lifecycle, state.certainty),
        (Lifecycle::Interrupted, Certainty::Unknown)
    );

    // Resuming is gated: the (refusing) resolver is asked, the task pauses,
    // and Codex is not started again.
    let outcome = tokio::time::timeout(Duration::from_secs(120), orch.run_task(&task))
        .await
        .expect("bounded")
        .expect("resume");
    println!(
        "resume outcome: {outcome:?}; resolver asked {} time(s)",
        resolver.calls()
    );
    assert!(matches!(outcome, TaskOutcome::Paused { .. }), "{outcome:?}");
    assert_eq!(resolver.calls(), 1);
    assert_eq!(
        run_ids(&store, &task).len(),
        1,
        "no new Codex run after the crash"
    );
    assert!(!root.join("done.txt").exists());
    let leftovers = processes_matching(marker);
    assert!(leftovers.is_empty(), "leftovers: {leftovers:?}");
}
