//! End-to-end continuity scenarios with the two MOCK agents.
//!
//! Every scenario runs the real orchestrator against a real temporary
//! workspace and a real SQLite database. Only the agents and their usage
//! telemetry are simulated.

use continuum_agents::mock::demo::{
    self, S1_VALIDATION_MODULE as S1, S2_WIRE_REGISTRATION as S2, S3_UNIT_TESTS as S3,
    S4_CHANGELOG as S4, S5_FINAL_CHECK as S5,
};
use continuum_agents::mock::{
    MockAgent, MockFault, MockScript, MockTrigger, MOCK_CLAUDE_ID, MOCK_CODEX_ID,
};
use continuum_agents::{AgentRegistry, Availability};
use continuum_checkpoint::Checkpoint;
use continuum_core::{
    ActionClass, AgentId, Clock, Decision, GrantScope, ManualClock, SubtaskId, TaskId, TaskState,
    TelemetryCapability,
};
use continuum_orchestrator::{
    Orchestrator, OrchestratorConfig, OrchestratorError, ScriptedResolver, TaskOutcome,
};
use continuum_quota::QuotaAssessment;
use continuum_storage::{EventSource, Store};
use continuum_workspace::WorkspaceError;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const HOUR_MS: i64 = 60 * 60 * 1000;

struct Harness {
    _dir: tempfile::TempDir,
    root: PathBuf,
    db: PathBuf,
    clock: Arc<ManualClock>,
    store: Arc<Store>,
    claude: Arc<MockAgent>,
    codex: Arc<MockAgent>,
    resolver: Arc<ScriptedResolver>,
    orch: Arc<Orchestrator>,
    project: continuum_core::ProjectId,
    task: TaskId,
}

fn harness(claude: MockScript, codex: MockScript) -> Harness {
    harness_with(claude, codex, OrchestratorConfig::default())
}

fn harness_with(claude: MockScript, codex: MockScript, config: OrchestratorConfig) -> Harness {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("workspace");
    std::fs::create_dir_all(&root).expect("workspace dir");
    demo::seed_workspace(&root).expect("seed");
    let db = dir.path().join("state.db");
    let clock = Arc::new(ManualClock::new(1_800_000_000_000));
    let store = Arc::new(Store::open(&db, clock.clone()).expect("store"));
    let claude = Arc::new(MockAgent::claude(clock.clone(), claude));
    let codex = Arc::new(MockAgent::codex(clock.clone(), codex));
    let resolver = Arc::new(ScriptedResolver::approve_for_task());
    let orch = build_orchestrator(&store, &clock, &claude, &codex, &resolver, config);
    let project = orch.create_project(&root).expect("project");
    let task = orch
        .submit_task(&project, &demo::task_spec())
        .expect("task");
    Harness {
        _dir: dir,
        root,
        db,
        clock,
        store,
        claude,
        codex,
        resolver,
        orch,
        project,
        task,
    }
}

fn build_orchestrator(
    store: &Arc<Store>,
    clock: &Arc<ManualClock>,
    claude: &Arc<MockAgent>,
    codex: &Arc<MockAgent>,
    resolver: &Arc<ScriptedResolver>,
    config: OrchestratorConfig,
) -> Arc<Orchestrator> {
    let mut registry = AgentRegistry::new();
    registry.register(claude.clone()).register(codex.clone());
    let clock: Arc<dyn Clock> = clock.clone();
    Arc::new(
        Orchestrator::new(store.clone(), registry, clock, resolver.clone(), config)
            .expect("orchestrator"),
    )
}

fn ids(list: &[&str]) -> Vec<SubtaskId> {
    list.iter().map(|s| SubtaskId::new(*s)).collect()
}

fn completed_by(store: &Store, task: &TaskId) -> Vec<(String, String)> {
    store
        .completed_subtasks(task)
        .expect("completions")
        .into_iter()
        .map(|(s, a)| (s.to_string(), a.to_string()))
        .collect()
}

fn states(store: &Store, task: &TaskId) -> Vec<TaskState> {
    store
        .transitions(task)
        .expect("transitions")
        .into_iter()
        .map(|t| t.to)
        .collect()
}

/// `needle` appears in `haystack` in order (not necessarily adjacent).
fn contains_in_order(haystack: &[TaskState], needle: &[TaskState]) -> bool {
    let mut it = haystack.iter();
    needle.iter().all(|n| it.any(|h| h == n))
}

fn checkpoints(store: &Store, task: &TaskId) -> Vec<(String, bool, Checkpoint, Value)> {
    store
        .checkpoints(task)
        .expect("checkpoints")
        .into_iter()
        .map(|c| {
            let cp: Checkpoint = serde_json::from_value(c.payload).expect("checkpoint json");
            (c.reason, c.valid, cp, c.issues)
        })
        .collect()
}

fn checkpoint(store: &Store, task: &TaskId, reason: &str) -> (bool, Checkpoint, Value) {
    let (_, valid, cp, issues) = checkpoints(store, task)
        .into_iter()
        .rev()
        .find(|(r, ..)| r == reason)
        .unwrap_or_else(|| panic!("no `{reason}` checkpoint"));
    (valid, cp, issues)
}

fn system_events(store: &Store, task: &TaskId, kind: &str) -> Vec<Value> {
    store
        .events(task)
        .expect("events")
        .into_iter()
        .filter(|e| e.source == EventSource::System && e.kind == kind)
        .map(|e| e.payload)
        .collect()
}

/// (agent, path) of every observed file write, in order.
fn file_writes(store: &Store, task: &TaskId) -> Vec<(String, String)> {
    store
        .events(task)
        .expect("events")
        .into_iter()
        .filter(|e| e.kind == "file_written")
        .map(|e| {
            (
                e.agent.map(|a| a.to_string()).unwrap_or_default(),
                e.payload["path"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

async fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    for _ in 0..500 {
        if condition() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for {what}");
}

fn usage(percent: f64) -> MockFault {
    MockFault::UsageReading {
        window: "five_hour".into(),
        used_percent: percent,
        resets_in_ms: 5 * HOUR_MS,
    }
}

fn hard_limit(resets_in_ms: Option<i64>) -> MockFault {
    MockFault::UsageLimitReached {
        window: Some("five_hour".into()),
        resets_in_ms,
    }
}

fn init_git(root: &Path) -> bool {
    let run = |args: &[&str]| {
        std::process::Command::new("git")
            .arg("-C")
            .arg(root)
            .args([
                "-c",
                "user.name=Continuum Test",
                "-c",
                "user.email=test@example.invalid",
            ])
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    run(&["init", "-q"]) && run(&["add", "-A"]) && run(&["commit", "-q", "-m", "seed"])
}

// ---------------------------------------------------------------- scenarios

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn proactive_handoff_transfers_remaining_work() {
    let h = harness(
        MockScript::new().with(MockTrigger::after(S2), usage(87.0)),
        MockScript::new(),
    );
    let has_git = init_git(&h.root);

    let outcome = h.orch.run_task(&h.task).await.expect("run");
    assert_eq!(outcome, TaskOutcome::Completed);

    assert_eq!(h.claude.log().completed, ids(&[S1, S2]));
    assert_eq!(h.codex.log().received_pending, vec![ids(&[S3, S4, S5])]);
    assert_eq!(h.codex.log().completed, ids(&[S3, S4, S5]));

    use TaskState::*;
    assert!(contains_in_order(
        &states(&h.store, &h.task),
        &[
            Queued,
            Preparing,
            Running,
            HandoffPreparing,
            Checkpointing,
            Resuming,
            Running,
            Verifying,
            Completed
        ]
    ));

    let (valid, cp, _) = checkpoint(&h.store, &h.task, "proactive_handoff");
    assert!(valid);
    assert_eq!(cp.completed_subtasks.len(), 2);
    assert_eq!(cp.pending_subtasks.len(), 3);
    assert_eq!(cp.previous_agent, Some(AgentId::new(MOCK_CLAUDE_ID)));
    assert!(cp.contains_simulated_data, "mock data must be labelled");
    assert!(cp.decisions.iter().any(|d| d.contains("dependency-free")));
    assert!(cp.recommended_next_action.contains(S3));
    if has_git {
        assert!(
            serde_json::to_value(&cp.workspace).expect("json")["kind"] == "repository",
            "workspace git state should be captured"
        );
    }

    // Why the switch happened is recorded in plain language.
    let handoff = &system_events(&h.store, &h.task, "handoff")[0];
    assert_eq!(handoff["kind"], "proactive");
    assert!(handoff["why"].as_str().expect("why").contains("87%"));
    assert!(handoff["why"].as_str().expect("why").contains("MOCK"));

    // Every agent event is flagged as simulated.
    assert!(h
        .store
        .events(&h.task)
        .expect("events")
        .iter()
        .filter(|e| e.source == EventSource::Agent)
        .all(|e| e.simulated));
    assert!(matches!(
        h.orch.quota_assessment(&MOCK_CLAUDE_ID.into()),
        QuotaAssessment::ApproachingLimit { .. }
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reactive_failover_when_limit_hits_without_warning() {
    let h = harness(
        MockScript::new().with(MockTrigger::during(S3), hard_limit(Some(2 * HOUR_MS))),
        MockScript::new(),
    );
    let outcome = h.orch.run_task(&h.task).await.expect("run");
    assert_eq!(outcome, TaskOutcome::Completed);

    // Claude started S3 but did not finish it; Codex redoes S3 from scratch.
    assert_eq!(h.claude.log().completed, ids(&[S1, S2]));
    assert_eq!(h.codex.log().received_pending, vec![ids(&[S3, S4, S5])]);

    let (valid, cp, _) = checkpoint(&h.store, &h.task, "reactive_failover");
    assert!(valid);
    assert_eq!(cp.interrupted_subtask, Some(SubtaskId::new(S3)));
    assert!(cp.unresolved_problems.iter().any(|p| p.contains(S3)));
    assert!(checkpoints(&h.store, &h.task)
        .iter()
        .all(|(r, ..)| !r.starts_with("proactive")));

    use TaskState::*;
    assert!(contains_in_order(
        &states(&h.store, &h.task),
        &[
            Running,
            Interrupted,
            Recovering,
            Checkpointing,
            Resuming,
            Running,
            Completed
        ]
    ));
    assert!(matches!(
        h.orch.quota_assessment(&MOCK_CLAUDE_ID.into()),
        QuotaAssessment::Exhausted {
            reset_time_confirmed: true,
            ..
        }
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn completed_work_is_preserved_across_handoff() {
    let h = harness(
        MockScript::new().with(MockTrigger::during(S3), hard_limit(Some(HOUR_MS))),
        MockScript::new(),
    );
    h.orch.run_task(&h.task).await.expect("run");

    let (_, cp, _) = checkpoint(&h.store, &h.task, "reactive_failover");
    for path in ["src/validation.rs", "src/registration.rs"] {
        let recorded = cp
            .files
            .iter()
            .find(|f| f.path == path)
            .expect("recorded file");
        let on_disk =
            continuum_workspace::sha256_hex(&std::fs::read(h.root.join(path)).expect("read"));
        assert_eq!(recorded.sha256, on_disk, "{path} changed after handoff");
        assert_eq!(recorded.last_writer, Some(AgentId::new(MOCK_CLAUDE_ID)));
    }
    // Codex never touched Claude's finished files.
    assert!(file_writes(&h.store, &h.task)
        .iter()
        .filter(|(agent, _)| agent == MOCK_CODEX_ID)
        .all(|(_, path)| path != "src/validation.rs" && path != "src/registration.rs"));
    assert_eq!(
        completed_by(&h.store, &h.task)[..2],
        [
            (S1.to_owned(), MOCK_CLAUDE_ID.to_owned()),
            (S2.to_owned(), MOCK_CLAUDE_ID.to_owned())
        ]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restart_recovery_resumes_without_repeating_work() {
    let h = harness(
        MockScript::new().with(MockTrigger::after(S2), MockFault::StallUntilKilled),
        MockScript::new(),
    );

    // Instance A: runs until Claude has finished S2, then the "app crashes".
    let orch_a = h.orch.clone();
    let task = h.task.clone();
    let handle = tokio::spawn(async move { orch_a.run_task(&task).await });
    let store = h.store.clone();
    let task = h.task.clone();
    wait_until("two completed subtasks", || {
        store
            .completed_subtasks(&task)
            .map(|c| c.len() == 2)
            .unwrap_or(false)
    })
    .await;
    handle.abort();
    assert!(handle.await.is_err(), "run should have been aborted");
    assert_eq!(
        h.store.task(&h.task).expect("task").state,
        TaskState::Running
    );

    // Instance B: a fresh process with a new store connection and new agents.
    let clock = h.clock.clone();
    let store_b = Arc::new(Store::open(&h.db, clock.clone()).expect("reopen"));
    let claude_b = Arc::new(MockAgent::claude(clock.clone(), MockScript::new()));
    let codex_b = Arc::new(MockAgent::codex(clock.clone(), MockScript::new()));
    let resolver_b = Arc::new(ScriptedResolver::approve_for_task());
    let orch_b = build_orchestrator(
        &store_b,
        &clock,
        &claude_b,
        &codex_b,
        &resolver_b,
        OrchestratorConfig::default(),
    );

    let recovered = orch_b.recover_after_restart().await.expect("recover");
    assert_eq!(recovered, vec![h.task.clone()]);
    assert_eq!(
        store_b.task(&h.task).expect("task").state,
        TaskState::Interrupted
    );

    let outcome = orch_b.run_task(&h.task).await.expect("run after restart");
    assert_eq!(outcome, TaskOutcome::Completed);
    assert_eq!(claude_b.log().received_pending, vec![ids(&[S3, S4, S5])]);
    assert_eq!(completed_by(&store_b, &h.task).len(), 5);

    let (valid, cp, _) = checkpoint(&store_b, &h.task, "crash_recovery");
    assert!(valid);
    assert_eq!(cp.completed_subtasks.len(), 2);
    assert_eq!(
        system_events(&store_b, &h.task, "restart_detected").len(),
        1
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_simultaneous_workspace_writes() {
    // Claude ignores the graceful-stop request and keeps working slowly. The
    // orchestrator must terminate it, fence its lease, and only then let
    // Codex write.
    let config = OrchestratorConfig {
        stop_timeout: Duration::from_millis(100),
        ..OrchestratorConfig::default()
    };
    let h = harness_with(
        MockScript::new()
            .with(MockTrigger::after(S1), usage(90.0))
            .ignoring_graceful_stop()
            .step_delay(Duration::from_millis(400)),
        MockScript::new(),
        config,
    );
    let outcome = h.orch.run_task(&h.task).await.expect("run");
    assert_eq!(outcome, TaskOutcome::Completed);
    assert_eq!(h.claude.log().completed, ids(&[S1]));
    assert_eq!(
        system_events(&h.store, &h.task, "graceful_stop_timeout").len(),
        1
    );
    assert_eq!(
        system_events(&h.store, &h.task, "agent_terminated").len(),
        1
    );

    // Writes never interleave: all of Claude's precede all of Codex's.
    let writes = file_writes(&h.store, &h.task);
    let first_codex = writes
        .iter()
        .position(|(a, _)| a == MOCK_CODEX_ID)
        .expect("codex wrote");
    assert!(writes[..first_codex]
        .iter()
        .all(|(a, _)| a == MOCK_CLAUDE_ID));
    assert!(writes[first_codex..]
        .iter()
        .all(|(a, _)| a == MOCK_CODEX_ID));

    // A handle Claude kept from before the handoff is fenced off.
    let stale = h.claude.log().writers[0].clone();
    let before = std::fs::read(h.root.join("src/registration.rs")).expect("read");
    let err = stale
        .write("src/registration.rs", b"zombie write")
        .expect_err("must be rejected");
    assert!(matches!(err, WorkspaceError::StaleLease { .. }));
    assert_eq!(
        std::fs::read(h.root.join("src/registration.rs")).expect("read"),
        before
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn duplicate_task_execution_is_prevented() {
    let h = harness(MockScript::new(), MockScript::new());
    let (a, b) = tokio::join!(h.orch.run_task(&h.task), h.orch.run_task(&h.task));
    let results = [a, b];
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, Ok(TaskOutcome::Completed)))
            .count(),
        1
    );
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, Err(OrchestratorError::AlreadyRunning(_))))
            .count(),
        1
    );

    // Running a completed task again does nothing.
    assert_eq!(
        h.orch.run_task(&h.task).await.expect("rerun"),
        TaskOutcome::Completed
    );
    assert_eq!(h.claude.log().runs + h.codex.log().runs, 1);
    assert_eq!(completed_by(&h.store, &h.task).len(), 5);
    assert!(system_events(&h.store, &h.task, "duplicate_completion_ignored").is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn both_agents_unavailable_pauses_then_resumes_after_reset() {
    let h = harness(
        MockScript::new().with(MockTrigger::during(S2), hard_limit(Some(HOUR_MS))),
        MockScript::new(),
    );
    h.codex.set_availability(Availability::NotAuthenticated);

    let outcome = h.orch.run_task(&h.task).await.expect("run");
    let TaskOutcome::Paused { reason } = outcome else {
        panic!("expected pause, got {outcome:?}");
    };
    assert!(reason.contains("no eligible agent"), "{reason}");
    assert!(reason.contains("not signed in"), "{reason}");
    assert_eq!(
        h.store.task(&h.task).expect("task").state,
        TaskState::Paused
    );
    assert_eq!(completed_by(&h.store, &h.task).len(), 1);
    assert_eq!(h.codex.log().runs, 0);
    let (valid, cp, _) = checkpoint(&h.store, &h.task, "no_eligible_agent");
    assert!(valid, "progress must be preserved in a valid checkpoint");
    assert_eq!(cp.pending_subtasks.len(), 4);

    // Claude's five-hour window resets; the paused task picks up where it left off.
    h.clock.advance(HOUR_MS + 1);
    assert_eq!(
        h.orch.run_task(&h.task).await.expect("resume"),
        TaskOutcome::Completed
    );
    assert_eq!(h.claude.log().received_pending[1], ids(&[S2, S3, S4, S5]));
    assert_eq!(h.codex.log().runs, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unknown_quota_telemetry_never_triggers_proactive_handoff() {
    let h = harness(
        MockScript::new()
            .telemetry(TelemetryCapability::Unavailable)
            .with(MockTrigger::before(S1), MockFault::TelemetryUnavailable)
            .with(
                MockTrigger::during(S3),
                MockFault::UsageLimitReached {
                    window: None,
                    resets_in_ms: None,
                },
            ),
        MockScript::new(),
    );
    assert_eq!(
        h.orch.quota_assessment(&MOCK_CLAUDE_ID.into()),
        QuotaAssessment::Unknown
    );

    let outcome = h.orch.run_task(&h.task).await.expect("run");
    assert_eq!(outcome, TaskOutcome::Completed);
    assert!(checkpoints(&h.store, &h.task)
        .iter()
        .all(|(r, ..)| !r.starts_with("proactive")));
    let (valid, _, _) = checkpoint(&h.store, &h.task, "reactive_failover");
    assert!(valid);

    // No percentage was ever recorded or invented for Claude.
    let claude_signals: Vec<Value> = h
        .store
        .quota_signals()
        .expect("signals")
        .into_iter()
        .filter(|r| r.agent.as_str() == MOCK_CLAUDE_ID)
        .map(|r| r.signal)
        .collect();
    assert!(!claude_signals.is_empty());
    assert!(claude_signals.iter().all(|s| s["kind"] != "reading"));
    // Without a provider reset time, eligibility comes from the cooldown
    // policy and says so.
    assert!(matches!(
        h.orch.quota_assessment(&MOCK_CLAUDE_ID.into()),
        QuotaAssessment::Exhausted {
            reset_time_confirmed: false,
            ..
        }
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failed_checkpoint_validation_pauses_instead_of_handing_off() {
    let h = harness(
        MockScript::new()
            .with(
                MockTrigger::after(S2),
                MockFault::TamperFile {
                    path: "src/validation.rs".into(),
                    contents: "// modified outside any observed event\n".into(),
                },
            )
            .with(MockTrigger::after(S2), usage(90.0)),
        MockScript::new(),
    );
    let outcome = h.orch.run_task(&h.task).await.expect("run");
    let TaskOutcome::Paused { reason } = outcome else {
        panic!("expected pause, got {outcome:?}");
    };
    assert!(reason.contains("checkpoint validation failed"), "{reason}");
    assert!(reason.contains("src/validation.rs"), "{reason}");
    assert_eq!(
        h.codex.log().runs,
        0,
        "must not hand off on an invalid checkpoint"
    );

    let (valid, _, issues) = checkpoint(&h.store, &h.task, "proactive_handoff");
    assert!(!valid);
    assert!(issues["issues"]
        .as_array()
        .expect("issues")
        .iter()
        .any(|i| i["code"] == "unobserved_modification"));
    assert_eq!(
        h.store.task(&h.task).expect("task").state,
        TaskState::Paused
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn approvals_do_not_carry_over_to_a_different_provider() {
    // Claude asks to run `cargo test` in S3 and the user approves it for the
    // task. After the handoff, Codex (a different provider, different
    // execution context) asks for the same command: it must ask again.
    let h = harness(
        MockScript::new().with(MockTrigger::after(S3), usage(88.0)),
        MockScript::new(),
    );
    let outcome = h.orch.run_task(&h.task).await.expect("run");
    assert_eq!(outcome, TaskOutcome::Completed);
    assert_eq!(h.codex.log().completed, ids(&[S4, S5]));
    assert_eq!(
        h.resolver.calls(),
        2,
        "the new provider must ask the user itself"
    );
    assert!(system_events(&h.store, &h.task, "approval_auto_resolved").is_empty());

    let (_, cp, _) = checkpoint(&h.store, &h.task, "proactive_handoff");
    let cargo_test = ActionClass::RunCommand {
        program: "cargo".into(),
        args: vec!["test".into()],
    };
    assert!(cp.permission_grants.iter().any(|g| g.action == cargo_test
        && g.decision == Decision::Approve
        && g.scope == GrantScope::Task));
    assert!(cp.pending_approvals.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn remembered_approval_is_reused_by_the_same_provider_in_the_same_context() {
    // No handoff: Claude asks for `cargo test` in S3 and again in S5.
    let h = harness(MockScript::new(), MockScript::new());
    assert_eq!(
        h.orch.run_task(&h.task).await.expect("run"),
        TaskOutcome::Completed
    );
    assert_eq!(h.resolver.calls(), 1);
    let auto = system_events(&h.store, &h.task, "approval_auto_resolved");
    assert_eq!(auto.len(), 1);
    assert_eq!(auto[0]["agent"], MOCK_CLAUDE_ID);
    assert_eq!(auto[0]["decision"], "approve");
}

#[tokio::test]
async fn a_legacy_approval_without_context_is_never_reused() {
    // A task-wide approval recorded before approvals had a context (what a
    // migrated database contains: `context_key` NULL).
    let h = harness(MockScript::new(), MockScript::new());
    let action = ActionClass::RunCommand {
        program: "cargo".into(),
        args: vec!["test".into()],
    };
    h.store
        .record_approval(
            &h.task,
            &continuum_core::ApprovalId::new("appr_legacy"),
            &serde_json::to_value(&action).expect("json"),
            &action.key(),
            Decision::Approve,
            GrantScope::Task,
            "user",
            Some(&continuum_core::AgentId::new(MOCK_CLAUDE_ID)),
            None,
        )
        .expect("legacy approval");
    assert_eq!(
        h.orch.run_task(&h.task).await.expect("run"),
        TaskOutcome::Completed
    );
    // Asked on the first `cargo test` despite the legacy approval; the
    // second reuses only the new, context-bound answer.
    assert_eq!(h.resolver.calls(), 1);
    assert_eq!(
        system_events(&h.store, &h.task, "approval_auto_resolved").len(),
        1
    );
}

/// Claude approves `cargo test` in S3, then hits its limit in S4 while
/// Codex is unavailable, so the task pauses. Optionally the project's
/// security policy changes. After the reset Claude resumes and asks for
/// `cargo test` again in S5.
async fn resume_after_pause(change_policy: bool) -> usize {
    let h = harness(
        MockScript::new().with(MockTrigger::during(S4), hard_limit(Some(HOUR_MS))),
        MockScript::new(),
    );
    h.codex.set_availability(Availability::NotAuthenticated);
    assert!(matches!(
        h.orch.run_task(&h.task).await.expect("run"),
        TaskOutcome::Paused { .. }
    ));
    assert_eq!(h.resolver.calls(), 1);
    if change_policy {
        h.store
            .set_project_settings(
                &h.project,
                &serde_json::json!({ "security": { "refuse_possible_overage": true } }),
            )
            .expect("settings");
    }
    h.clock.advance(HOUR_MS + 1);
    assert_eq!(
        h.orch.run_task(&h.task).await.expect("resume"),
        TaskOutcome::Completed
    );
    h.resolver.calls()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn changing_the_project_policy_invalidates_remembered_approvals() {
    assert_eq!(
        resume_after_pause(false).await,
        1,
        "unchanged policy: the approval is reused"
    );
    assert_eq!(
        resume_after_pause(true).await,
        2,
        "changed policy: the user is asked again"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancellation_stops_work_and_keeps_progress() {
    let h = harness(
        MockScript::new().step_delay(Duration::from_millis(300)),
        MockScript::new(),
    );
    let orch = h.orch.clone();
    let task = h.task.clone();
    let handle = tokio::spawn(async move { orch.run_task(&task).await });
    let store = h.store.clone();
    let task = h.task.clone();
    wait_until("first subtask", || {
        store
            .completed_subtasks(&task)
            .map(|c| !c.is_empty())
            .unwrap_or(false)
    })
    .await;
    assert!(h.orch.cancel(&h.task).expect("cancel"));

    let outcome = handle.await.expect("join").expect("run");
    assert_eq!(outcome, TaskOutcome::Cancelled);
    assert_eq!(
        h.store.task(&h.task).expect("task").state,
        TaskState::Cancelled
    );
    let done = completed_by(&h.store, &h.task).len();
    assert!((1..5).contains(&done), "completed {done}");
    let (valid, cp, _) = checkpoint(&h.store, &h.task, "cancellation");
    assert!(valid);
    assert_eq!(cp.completed_subtasks.len(), done);
    assert_eq!(h.codex.log().runs, 0);
    // The cancelled agent can no longer write.
    assert!(h.claude.log().writers[0].write("x.txt", b"late").is_err());
    // A cancelled task stays cancelled.
    assert_eq!(
        h.orch.run_task(&h.task).await.expect("rerun"),
        TaskOutcome::Cancelled
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_ping_pong_when_both_agents_are_near_their_limits() {
    let h = harness(
        MockScript::new().with(MockTrigger::after(S1), usage(90.0)),
        MockScript::new().with(MockTrigger::after(S2), usage(92.0)),
    );
    let outcome = h.orch.run_task(&h.task).await.expect("run");
    assert_eq!(outcome, TaskOutcome::Completed);
    assert_eq!(h.store.task(&h.task).expect("task").handoff_count, 1);
    assert_eq!(h.claude.log().runs, 1);
    assert_eq!(h.codex.log().completed, ids(&[S2, S3, S4, S5]));
    let deferred = system_events(&h.store, &h.task, "handoff_deferred");
    assert_eq!(deferred.len(), 1);
    assert_eq!(deferred[0]["agent"], MOCK_CODEX_ID);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn agent_crash_without_stop_event_fails_over() {
    let h = harness(
        MockScript::new().with(MockTrigger::during(S2), MockFault::Crash),
        MockScript::new(),
    );
    let outcome = h.orch.run_task(&h.task).await.expect("run");
    assert_eq!(outcome, TaskOutcome::Completed);
    assert_eq!(h.codex.log().received_pending, vec![ids(&[S2, S3, S4, S5])]);
    let (valid, cp, _) = checkpoint(&h.store, &h.task, "reactive_failover");
    assert!(valid);
    assert_eq!(cp.interrupted_subtask, Some(SubtaskId::new(S2)));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn preferred_agent_is_tried_first() {
    let h = harness(MockScript::new(), MockScript::new());
    let mut spec = demo::task_spec();
    spec.preferred_agents = vec![AgentId::new(MOCK_CODEX_ID)];
    let task = h.orch.submit_task(&h.project, &spec).expect("task");
    assert_eq!(
        h.orch.run_task(&task).await.expect("run"),
        TaskOutcome::Completed
    );
    assert_eq!(h.codex.log().runs, 1);
    assert_eq!(h.claude.log().runs, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn project_memory_reaches_the_agent_and_results_are_remembered() {
    let h = harness(MockScript::new(), MockScript::new());
    h.store
        .add_memory(
            &h.project,
            "imported_chat",
            "Registration rules from ChatGPT",
            "User said: email validation must reject addresses without a dot in the domain.",
            "chatgpt",
        )
        .expect("memory");
    assert_eq!(
        h.orch.run_task(&h.task).await.expect("run"),
        TaskOutcome::Completed
    );

    let context = &h.claude.log().contexts[0];
    assert!(context
        .project_memory
        .iter()
        .any(|n| n.title == "Registration rules from ChatGPT"));
    assert!(context
        .render_prompt()
        .contains("without a dot in the domain"));

    let memory = h.store.memory(&h.project).expect("memory");
    let summary = memory
        .iter()
        .find(|m| m.kind == "task_summary")
        .expect("summary saved");
    assert!(summary.body.contains("src/validation.rs"));
    assert!(summary.body.contains(MOCK_CLAUDE_ID));
}

// ------------------------------------------------- capability & billing rules

fn unconfirmed() -> continuum_core::capability::ProviderCapabilities {
    continuum_core::capability::ProviderCapabilities {
        integration: continuum_core::capability::IntegrationStatus::Unconfirmed {
            reason: "awaiting provider confirmation".into(),
        },
        ..continuum_core::capability::ProviderCapabilities::simulated()
    }
}

fn paid() -> continuum_core::capability::Assurance {
    continuum_core::capability::Assurance {
        auth: continuum_core::capability::AuthMethod::ApiKey,
        billing: continuum_core::capability::BillingAssurance::PaidUsage {
            reason: "signed in with an API key".into(),
        },
        notes: vec![],
    }
}

fn selection_verdicts(store: &Store, task: &TaskId) -> Vec<String> {
    system_events(store, task, "agent_selection")
        .iter()
        .flat_map(|e| {
            e["considered"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .map(|c| {
                    format!(
                        "{}: {}",
                        c["agent"].as_str().unwrap_or(""),
                        c["verdict"].as_str().unwrap_or("")
                    )
                })
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn agent_with_unconfirmed_integration_is_never_selected() {
    // Signed in is not the same as permitted: Claude is the preferred agent
    // but its integration is unconfirmed, so Codex does all the work.
    let h = harness(
        MockScript::new().capabilities(unconfirmed()),
        MockScript::new(),
    );
    assert_eq!(
        h.orch.run_task(&h.task).await.expect("run"),
        TaskOutcome::Completed
    );
    assert_eq!(h.claude.log().runs, 0);
    assert_eq!(h.codex.log().runs, 1);
    assert!(selection_verdicts(&h.store, &h.task)
        .iter()
        .any(|v| v.starts_with(MOCK_CLAUDE_ID) && v.contains("not confirmed as permitted")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn paid_billing_is_refused_and_the_task_pauses_with_the_reason() {
    let h = harness(
        MockScript::new().assurance(paid()),
        MockScript::new().assurance(paid()),
    );
    let outcome = h.orch.run_task(&h.task).await.expect("run");
    let TaskOutcome::Paused { reason } = outcome else {
        panic!("expected pause, got {outcome:?}");
    };
    assert!(reason.contains("billed per use"), "{reason}");
    assert_eq!(
        h.claude.log().runs + h.codex.log().runs,
        0,
        "no agent may run with paid billing"
    );
}

fn strong() -> continuum_core::capability::ProviderCapabilities {
    continuum_core::capability::ProviderCapabilities {
        write_confinement: continuum_core::capability::WriteConfinement::OsSandbox,
        ..continuum_core::capability::ProviderCapabilities::simulated()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn handoff_never_silently_weakens_guarantees() {
    // Claude (OS-sandboxed) nears its limit; the only replacement (Codex) has
    // weaker write confinement. The handoff is refused and Claude continues.
    let h = harness(
        MockScript::new()
            .capabilities(strong())
            .with(MockTrigger::after(S1), usage(90.0)),
        MockScript::new(),
    );
    assert_eq!(
        h.orch.run_task(&h.task).await.expect("run"),
        TaskOutcome::Completed
    );
    assert_eq!(h.codex.log().runs, 0);
    let deferred = system_events(&h.store, &h.task, "handoff_deferred");
    assert_eq!(deferred.len(), 1);
    assert!(deferred[0]["detail"]
        .as_str()
        .expect("detail")
        .contains("would weaken guarantees"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn weaker_handoff_happens_only_when_the_project_allows_it() {
    let h = harness(
        MockScript::new()
            .capabilities(strong())
            .with(MockTrigger::after(S1), usage(90.0)),
        MockScript::new(),
    );
    h.store
        .set_project_settings(
            &h.project,
            &serde_json::json!({ "security": { "allow_weaker_handoff": true } }),
        )
        .expect("settings");
    assert_eq!(
        h.orch.run_task(&h.task).await.expect("run"),
        TaskOutcome::Completed
    );
    assert_eq!(h.claude.log().completed, ids(&[S1]));
    assert_eq!(h.codex.log().completed, ids(&[S2, S3, S4, S5]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn execution_never_starts_under_a_stale_billing_check() {
    // Claude looks fine when candidates are compared, but its sign-in has
    // switched to paid billing by the time work would start. The fresh check
    // just before starting catches it and Codex does the work instead.
    let h = harness(
        MockScript::new().assurance_changes_to(paid()),
        MockScript::new(),
    );
    assert_eq!(
        h.orch.run_task(&h.task).await.expect("run"),
        TaskOutcome::Completed
    );
    assert_eq!(h.claude.log().runs, 0, "never started under paid billing");
    assert_eq!(h.codex.log().runs, 1);
    let changed = system_events(&h.store, &h.task, "eligibility_changed");
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0]["agent"], MOCK_CLAUDE_ID);
    assert!(changed[0]["blockers"][0]
        .as_str()
        .expect("blocker")
        .contains("billed per use"));
}
