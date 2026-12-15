//! Operation ledger scenarios (ADR 0007) with deterministic MOCK agents.
//!
//! Everything external is simulated: "git push", "terraform apply" and so on
//! are only strings in scripted ledger reports. Nothing is pushed, deployed
//! or paid for. Workspaces and databases are temporary.

use async_trait::async_trait;
use continuum_agents::mock::{
    demo, MockAction, MockAgent, MockFault, MockPlaybook, MockScript, MockTrigger, MOCK_CLAUDE_ID,
    MOCK_CODEX_ID,
};
use continuum_agents::AgentRegistry;
use continuum_checkpoint::Checkpoint;
use continuum_core::operation::{
    Certainty, FinishStatus, Lifecycle, OperationEvent, OperationKind, OperationObservation,
    SandboxEvidence, Scope,
};
use continuum_core::{
    AcceptanceCriterion, ActionClass, ApprovalRequest, Clock, Decision, GrantScope, ManualClock,
    Subtask, TaskId, TaskSpec, TaskState, UserDecision,
};
use continuum_orchestrator::{ApprovalResolver, Orchestrator, OrchestratorConfig, TaskOutcome};
use continuum_storage::{OperationRecord, OperationReport, Store};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Answers from a queue (then a default) and records every request.
struct Resolver {
    answers: Mutex<VecDeque<Decision>>,
    default: Decision,
    seen: Mutex<Vec<ApprovalRequest>>,
}

impl Resolver {
    fn new(default: Decision, answers: &[Decision]) -> Arc<Self> {
        Arc::new(Self {
            answers: Mutex::new(answers.iter().copied().collect()),
            default,
            seen: Mutex::new(Vec::new()),
        })
    }

    fn seen(&self) -> Vec<ApprovalRequest> {
        self.seen.lock().expect("test setup").clone()
    }

    /// Operation ids the user was asked to review, in order.
    fn reviews(&self) -> Vec<String> {
        self.seen()
            .into_iter()
            .filter_map(|r| match r.action {
                ActionClass::ResumeAfterUncertainOperation { operation, .. } => Some(operation),
                _ => None,
            })
            .collect()
    }
}

#[async_trait]
impl ApprovalResolver for Resolver {
    async fn resolve(&self, _task: &TaskId, request: &ApprovalRequest) -> UserDecision {
        self.seen.lock().expect("test setup").push(request.clone());
        let decision = self
            .answers
            .lock()
            .expect("test setup")
            .pop_front()
            .unwrap_or(self.default);
        UserDecision {
            decision,
            scope: GrantScope::Once,
        }
    }
}

struct Setup {
    _dir: tempfile::TempDir,
    root: PathBuf,
    db: PathBuf,
    clock: Arc<ManualClock>,
    store: Arc<Store>,
    task: TaskId,
}

fn spec(subtasks: &[(&str, bool)]) -> TaskSpec {
    TaskSpec {
        objective: "ledger scenario".into(),
        acceptance_criteria: vec![AcceptanceCriterion::AllSubtasksCompleted],
        constraints: vec![],
        subtasks: subtasks
            .iter()
            .map(|(id, idempotent)| Subtask {
                id: (*id).into(),
                title: format!("do {id}"),
                idempotent: *idempotent,
            })
            .collect(),
        preferred_agents: vec![continuum_core::AgentId::new(MOCK_CLAUDE_ID)],
        models: Default::default(),
    }
}

fn setup(subtasks: &[(&str, bool)]) -> Setup {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("workspace");
    std::fs::create_dir_all(&root).expect("workspace");
    demo::seed_workspace(&root).expect("seed");
    let db = dir.path().join("state.db");
    let clock = Arc::new(ManualClock::new(1_800_000_000_000));
    let store = Arc::new(Store::open(&db, clock.clone()).expect("store"));
    let project = store.create_project(&root).expect("project");
    let task = store.create_task(&project, &spec(subtasks)).expect("task");
    Setup {
        _dir: dir,
        root,
        db,
        clock,
        store,
        task,
    }
}

fn orchestrator(
    s: &Setup,
    store: &Arc<Store>,
    claude: (MockPlaybook, MockScript),
    codex: (MockPlaybook, MockScript),
    resolver: &Arc<Resolver>,
) -> Arc<Orchestrator> {
    let clock: Arc<dyn Clock> = s.clock.clone();
    let mut registry = AgentRegistry::new();
    registry
        .register(Arc::new(MockAgent::new(
            MOCK_CLAUDE_ID,
            "Mock Claude (simulated)",
            clock.clone(),
            Arc::new(claude.0),
            claude.1,
        )))
        .register(Arc::new(MockAgent::new(
            MOCK_CODEX_ID,
            "Mock Codex (simulated)",
            clock.clone(),
            Arc::new(codex.0),
            codex.1,
        )));
    Arc::new(
        Orchestrator::new(
            store.clone(),
            registry,
            clock,
            resolver.clone(),
            OrchestratorConfig::default(),
        )
        .expect("orchestrator"),
    )
}

fn sandboxed(root: &Path, item: &str, command: &str) -> OperationObservation {
    let root = root.display().to_string();
    OperationObservation {
        session: Some("thread-1".into()),
        item: Some(item.into()),
        kind: OperationKind::Command,
        subject: command.into(),
        cwd: Some(root.clone()),
        sandbox: Some(SandboxEvidence {
            policy: "workspaceWrite".into(),
            network_access: Some(false),
            writable_roots: vec![root],
        }),
        hints: vec![],
        paths: vec![],
    }
}

fn op(observation: OperationObservation, events: Vec<OperationEvent>) -> MockAction {
    MockAction::Operation {
        observation,
        events,
    }
}

fn write(path: &str) -> MockAction {
    MockAction::Write {
        path: path.into(),
        contents: format!("written by {path}\n"),
    }
}

fn done(code: i32) -> OperationEvent {
    OperationEvent::Finished {
        status: FinishStatus::Completed,
        exit_code: Some(code),
    }
}

fn ops(store: &Store, task: &TaskId) -> Vec<OperationRecord> {
    store.operations(task).expect("operations")
}

fn find<'a>(ops: &'a [OperationRecord], subject: &str) -> &'a OperationRecord {
    ops.iter()
        .find(|o| o.observation.subject == subject)
        .unwrap_or_else(|| panic!("no operation `{subject}`"))
}

fn latest_checkpoint(store: &Store, task: &TaskId) -> Checkpoint {
    let stored = store.checkpoints(task).expect("checkpoints");
    serde_json::from_value(stored.last().expect("a checkpoint").payload.clone()).expect("json")
}

fn simple(steps: &[(&str, Vec<MockAction>)]) -> MockPlaybook {
    steps.iter().fold(MockPlaybook::new(), |p, (id, actions)| {
        p.step(id, actions.clone())
    })
}

fn paused(outcome: &TaskOutcome) -> bool {
    matches!(outcome, TaskOutcome::Paused { .. })
}

const PUSH: &str = "npm test && git push origin main";

#[tokio::test]
async fn crash_after_an_external_effect_blocks_resumption_until_reviewed() {
    let s = setup(&[("a", true)]);
    // Claude starts a compound command that pushes, then its process
    // vanishes: the start was reported, the completion never was.
    let claude = simple(&[(
        "a",
        vec![op(
            sandboxed(&s.root, "i1", PUSH),
            vec![OperationEvent::Started],
        )],
    )]);
    let codex = simple(&[("a", vec![write("a.txt")])]);
    let resolver = Resolver::new(Decision::Deny, &[]);
    let orch = orchestrator(
        &s,
        &s.store,
        (
            claude,
            MockScript::new().with(MockTrigger::during("a"), MockFault::Crash),
        ),
        (codex.clone(), MockScript::new()),
        &resolver,
    );
    let outcome = orch.run_task(&s.task).await.expect("run");
    assert!(paused(&outcome), "{outcome:?}");

    let all = ops(&s.store, &s.task);
    assert_eq!(all.len(), 1);
    let state = all[0].state();
    assert_eq!(state.lifecycle, Lifecycle::Interrupted);
    assert_eq!(state.certainty, Certainty::Unknown);
    assert_eq!(
        state.scope,
        Scope::External,
        "the push in the compound command raises the scope"
    );
    assert_eq!(resolver.reviews(), vec![all[0].id.clone()]);
    // Nobody worked after the crash: codex was never started.
    assert!(s.store.completed_subtasks(&s.task).expect("c").is_empty());
    let cp = latest_checkpoint(&s.store, &s.task);
    assert!(cp
        .operations
        .iter()
        .any(|o| o.needs_decision && o.subject == PUSH));
    assert!(cp
        .unresolved_problems
        .iter()
        .any(|p| p.contains("git push")));
    assert!(cp.recommended_next_action.contains("uncertain"));

    // After the user checks, resuming continues; the push is not re-run by
    // Continuum, and it is listed for the next agent.
    let resolver = Resolver::new(Decision::Approve, &[]);
    let orch = orchestrator(
        &s,
        &s.store,
        (codex.clone(), MockScript::new()),
        (codex, MockScript::new()),
        &resolver,
    );
    let outcome = orch.run_task(&s.task).await.expect("resume");
    assert_eq!(outcome, TaskOutcome::Completed);
    assert_eq!(resolver.reviews().len(), 1);
    let state = ops(&s.store, &s.task)[0].state();
    assert_eq!(state.resolution, Some(Decision::Approve));
}

#[tokio::test]
async fn duplicate_missing_and_out_of_order_reports_land_on_one_record_each() {
    let s = setup(&[("a", true)]);
    let claude = simple(&[(
        "a",
        vec![
            op(
                sandboxed(&s.root, "i1", "cargo test"),
                vec![OperationEvent::Started, done(0), done(0)],
            ),
            // Completion reported before the start; the start arrives late.
            op(
                sandboxed(&s.root, "i2", "cargo fmt"),
                vec![done(0), OperationEvent::Started],
            ),
            // Completion without any start.
            op(sandboxed(&s.root, "i3", "ls"), vec![done(0)]),
        ],
    )]);
    let resolver = Resolver::new(Decision::Deny, &[]);
    let orch = orchestrator(
        &s,
        &s.store,
        (claude.clone(), MockScript::new()),
        (claude, MockScript::new()),
        &resolver,
    );
    assert_eq!(
        orch.run_task(&s.task).await.expect("run"),
        TaskOutcome::Completed
    );
    let all = ops(&s.store, &s.task);
    assert_eq!(all.len(), 3);
    let test = find(&all, "cargo test").state();
    assert_eq!(
        (test.lifecycle, test.certainty),
        (Lifecycle::Completed, Certainty::Confirmed)
    );
    assert!(test.notes.iter().any(|n| n.contains("duplicate")));
    let fmt = find(&all, "cargo fmt").state();
    assert_eq!(fmt.lifecycle, Lifecycle::Completed);
    assert!(fmt
        .notes
        .iter()
        .any(|n| n.contains("after the operation had ended")));
    let ls = find(&all, "ls").state();
    assert!(ls.notes.iter().any(|n| n.contains("never reported")));
    assert!(
        resolver.seen().is_empty(),
        "confirmed outcomes need no review"
    );
}

#[tokio::test]
async fn a_missing_completion_is_unknown_and_blocks_reporting_the_task_done() {
    let s = setup(&[("a", true)]);
    // The agent finishes its work but never reports the command finished.
    let claude = simple(&[(
        "a",
        vec![op(
            sandboxed(&s.root, "i1", "sqlite3 app.db < migrations/002.sql"),
            vec![OperationEvent::Started],
        )],
    )]);
    let resolver = Resolver::new(Decision::Deny, &[]);
    let orch = orchestrator(
        &s,
        &s.store,
        (claude.clone(), MockScript::new()),
        (claude, MockScript::new()),
        &resolver,
    );
    let outcome = orch.run_task(&s.task).await.expect("run");
    assert!(paused(&outcome), "{outcome:?}");
    let state = ops(&s.store, &s.task)[0].state();
    // A local migration: inside the project, but not safe to repeat, and its
    // outcome is unknown, so it is reviewed.
    assert_eq!(
        (state.scope, state.certainty),
        (Scope::Workspace, Certainty::Unknown)
    );
    assert_eq!(resolver.reviews().len(), 1);
    assert_ne!(
        s.store.task(&s.task).expect("t").state,
        TaskState::Completed
    );
}

#[tokio::test]
async fn cancelled_and_failed_operations_with_effects_are_reviewed_before_the_next_agent() {
    let s = setup(&[("a", true), ("b", true)]);
    let mut no_evidence = sandboxed(&s.root, "i2", "./scripts/sync.sh");
    no_evidence.sandbox = None;
    let claude = simple(&[(
        "a",
        vec![
            // Changed the workspace, then failed: partial outcome.
            write("db/schema.sql"),
            op(
                sandboxed(&s.root, "i1", "./migrate.sh"),
                vec![OperationEvent::Started, done(1)],
            ),
            // Cancelled part-way, with no sandbox evidence at all.
            op(
                no_evidence,
                vec![
                    OperationEvent::Started,
                    OperationEvent::Finished {
                        status: FinishStatus::Cancelled,
                        exit_code: None,
                    },
                ],
            ),
        ],
    )]);
    let codex = simple(&[("b", vec![write("b.txt")])]);
    let resolver = Resolver::new(Decision::Approve, &[]);
    let limit = MockFault::UsageLimitReached {
        window: Some("five_hour".into()),
        resets_in_ms: None,
    };
    let orch = orchestrator(
        &s,
        &s.store,
        (
            claude,
            MockScript::new().with(MockTrigger::after("a"), limit),
        ),
        (codex, MockScript::new()),
        &resolver,
    );
    assert_eq!(
        orch.run_task(&s.task).await.expect("run"),
        TaskOutcome::Completed
    );
    let all = ops(&s.store, &s.task);
    let migrate = find(&all, "./migrate.sh").state();
    assert_eq!(
        (migrate.lifecycle, migrate.certainty),
        (Lifecycle::Failed, Certainty::Partial)
    );
    let sync = find(&all, "./scripts/sync.sh").state();
    assert_eq!(
        (sync.lifecycle, sync.certainty, sync.scope),
        (Lifecycle::Cancelled, Certainty::Partial, Scope::Unknown)
    );
    // Only the one without evidence that it stayed in the project was
    // gated; the failed workspace command is listed, and its file effect is
    // in the checkpoint.
    assert_eq!(
        resolver.reviews(),
        vec![find(&all, "./scripts/sync.sh").id.clone()]
    );
    let cp = latest_checkpoint(&s.store, &s.task);
    assert!(cp.files.iter().any(|f| f.path == "db/schema.sql"));
    let prompt = continuum_checkpoint::context_package(&cp).render_prompt();
    assert!(
        prompt.contains("./migrate.sh"),
        "failed command is listed for the next agent"
    );
    assert!(prompt.contains("uncertain outcome"));
}

#[tokio::test]
async fn an_interrupted_non_idempotent_subtask_and_its_operation_need_separate_decisions() {
    let s = setup(&[("a", false)]);
    let claude = simple(&[(
        "a",
        vec![op(
            sandboxed(&s.root, "i1", "terraform apply -auto-approve"),
            vec![OperationEvent::Started],
        )],
    )]);
    let codex = simple(&[("a", vec![write("a.txt")])]);
    let resolver = Resolver::new(Decision::Approve, &[]);
    let orch = orchestrator(
        &s,
        &s.store,
        (
            claude,
            MockScript::new().with(MockTrigger::during("a"), MockFault::Crash),
        ),
        (codex, MockScript::new()),
        &resolver,
    );
    assert_eq!(
        orch.run_task(&s.task).await.expect("run"),
        TaskOutcome::Completed
    );
    let kinds: Vec<&'static str> = resolver
        .seen()
        .iter()
        .map(|r| match r.action {
            ActionClass::RetryNonIdempotentSubtask { .. } => "retry",
            ActionClass::ResumeAfterUncertainOperation { .. } => "review",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, vec!["retry", "review"]);
}

#[tokio::test]
async fn a_review_decision_is_bound_to_one_operation() {
    let s = setup(&[("a", true), ("b", true)]);
    let claude = simple(&[(
        "a",
        vec![
            op(
                sandboxed(&s.root, "i1", "git push origin main"),
                vec![OperationEvent::Started],
            ),
            op(
                sandboxed(&s.root, "i2", "git push origin release"),
                vec![OperationEvent::Started],
            ),
        ],
    )]);
    // The second agent runs the *identical* command again (new item id): it
    // is a new operation, and the earlier decision does not cover it.
    let codex = simple(&[
        ("a", vec![write("a.txt")]),
        (
            "b",
            vec![op(
                sandboxed(&s.root, "i9", "git push origin main"),
                vec![OperationEvent::Started],
            )],
        ),
    ]);
    // Approve the first, keep paused on the second.
    let resolver = Resolver::new(Decision::Deny, &[Decision::Approve, Decision::Deny]);
    let orch = orchestrator(
        &s,
        &s.store,
        (
            claude,
            MockScript::new().with(MockTrigger::after("a"), MockFault::Crash),
        ),
        (codex.clone(), MockScript::new()),
        &resolver,
    );
    assert!(paused(&orch.run_task(&s.task).await.expect("run")));
    let first = ops(&s.store, &s.task);
    assert_eq!(
        resolver.reviews(),
        vec![first[0].id.clone(), first[1].id.clone()]
    );

    // Resume: only the still-unresolved operation is asked about again.
    let resolver = Resolver::new(Decision::Deny, &[Decision::Approve]);
    let orch = orchestrator(
        &s,
        &s.store,
        (codex.clone(), MockScript::new()),
        (codex, MockScript::new()),
        &resolver,
    );
    let outcome = orch.run_task(&s.task).await.expect("resume");
    let all = ops(&s.store, &s.task);
    assert_eq!(all.len(), 3);
    let repeat = all
        .iter()
        .find(|o| o.observation.item.as_deref() == Some("i9"))
        .expect("repeat");
    assert_eq!(
        resolver.reviews(),
        vec![first[1].id.clone(), repeat.id.clone()]
    );
    assert!(
        paused(&outcome),
        "the repeated push is a new, unreviewed operation"
    );
    // Each review request carries that operation's own recorded context.
    let contexts: Vec<String> = resolver
        .seen()
        .iter()
        .map(|r| r.context.as_ref().expect("context").environment.clone())
        .collect();
    assert_eq!(
        contexts,
        vec![
            first[1].context_digest.clone(),
            repeat.context_digest.clone()
        ]
    );
}

#[tokio::test]
async fn restart_closes_unfinished_operations_and_gates_resumption() {
    let s = setup(&[("a", true)]);
    let claude = simple(&[(
        "a",
        vec![op(
            sandboxed(&s.root, "i1", "docker push registry.example.invalid/app:1"),
            vec![OperationEvent::Started],
        )],
    )]);
    let resolver = Resolver::new(Decision::Deny, &[]);
    let orch = orchestrator(
        &s,
        &s.store,
        (
            claude.clone(),
            MockScript::new().with(MockTrigger::during("a"), MockFault::StallUntilKilled),
        ),
        (claude.clone(), MockScript::new()),
        &resolver,
    );
    let task = s.task.clone();
    let runner = orch.clone();
    let handle = tokio::spawn(async move { runner.run_task(&task).await });
    for _ in 0..500 {
        if !ops(&s.store, &s.task).is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // The app "dies" mid-operation.
    handle.abort();
    assert!(handle.await.is_err());
    drop(orch);

    let clock: Arc<dyn Clock> = s.clock.clone();
    let store = Arc::new(Store::open(&s.db, clock).expect("reopen"));
    let resolver = Resolver::new(Decision::Deny, &[]);
    let orch = orchestrator(
        &s,
        &store,
        (claude.clone(), MockScript::new()),
        (claude, MockScript::new()),
        &resolver,
    );
    orch.recover_after_restart().await.expect("recover");
    let state = ops(&store, &s.task)[0].state();
    assert_eq!(
        (state.lifecycle, state.certainty, state.scope),
        (Lifecycle::Interrupted, Certainty::Unknown, Scope::External)
    );
    assert!(state.notes.iter().any(|n| n.contains("restarted")));
    let outcome = orch.run_task(&s.task).await.expect("resume");
    assert!(paused(&outcome), "{outcome:?}");
    assert_eq!(resolver.reviews().len(), 1);
}

const APPEND: &str = "./scripts/append_rows.sh >> data/rows.csv";

fn rows(root: &Path) -> String {
    std::fs::read_to_string(root.join("data/rows.csv")).unwrap_or_default()
}

#[tokio::test]
async fn a_failed_partial_append_in_an_interrupted_subtask_is_never_replayed_silently() {
    // The subtask is even declared idempotent: the worst case for replay.
    let s = setup(&[("a", true)]);
    // The append wrote one row and then failed; then the agent crashed
    // before finishing the subtask. Replaying the subtask would append again.
    std::fs::create_dir_all(s.root.join("data")).expect("dir");
    std::fs::write(s.root.join("data/rows.csv"), "row-1\n").expect("partial effect");
    let claude = simple(&[(
        "a",
        vec![op(
            sandboxed(&s.root, "i1", APPEND),
            vec![OperationEvent::Started, done(1)],
        )],
    )]);
    let codex = simple(&[(
        "a",
        vec![MockAction::Write {
            path: "data/rows.csv".into(),
            contents: "row-1\nrow-1\n".into(),
        }],
    )]);
    let resolver = Resolver::new(Decision::Deny, &[]);
    let orch = orchestrator(
        &s,
        &s.store,
        (
            claude,
            MockScript::new().with(MockTrigger::during("a"), MockFault::Crash),
        ),
        (codex.clone(), MockScript::new()),
        &resolver,
    );
    let outcome = orch.run_task(&s.task).await.expect("run");
    assert!(paused(&outcome), "{outcome:?}");
    let state = ops(&s.store, &s.task)[0].state();
    // Workspace-confined and failed: neither makes a replay safe.
    assert_eq!(
        (state.scope, state.certainty),
        (Scope::Workspace, Certainty::Partial)
    );
    let asked = resolver.seen();
    assert_eq!(asked.len(), 1);
    match &asked[0].action {
        ActionClass::ResumeAfterUncertainOperation { redo_subtask, .. } => {
            assert_eq!(redo_subtask.as_ref().map(|s| s.as_str()), Some("a"));
        }
        other => panic!("unexpected request {other:?}"),
    }
    assert!(asked[0].rationale.contains("may run this again"));
    assert!(asked[0].rationale.contains("doesn't prevent duplicates"));
    assert_eq!(
        rows(&s.root),
        "row-1\n",
        "nothing was replayed while paused"
    );
    let cp = latest_checkpoint(&s.store, &s.task);
    assert!(cp
        .operations
        .iter()
        .any(|o| o.needs_decision && o.redo_pending));

    // Only an explicit decision lets the redo happen.
    let resolver = Resolver::new(Decision::Approve, &[]);
    let orch = orchestrator(
        &s,
        &s.store,
        (codex.clone(), MockScript::new()),
        (codex, MockScript::new()),
        &resolver,
    );
    assert_eq!(
        orch.run_task(&s.task).await.expect("resume"),
        TaskOutcome::Completed
    );
    assert_eq!(resolver.reviews().len(), 1);
    assert_eq!(
        ops(&s.store, &s.task)[0].state().resolution,
        Some(Decision::Approve)
    );
}

#[tokio::test]
async fn a_failure_the_agent_handled_within_its_subtask_is_listed_not_gated() {
    let s = setup(&[("a", true)]);
    let claude = simple(&[(
        "a",
        vec![
            op(
                sandboxed(&s.root, "i1", APPEND),
                vec![OperationEvent::Started, done(1)],
            ),
            write("data/fixed.txt"),
        ],
    )]);
    let resolver = Resolver::new(Decision::Deny, &[]);
    let orch = orchestrator(
        &s,
        &s.store,
        (claude.clone(), MockScript::new()),
        (claude, MockScript::new()),
        &resolver,
    );
    assert_eq!(
        orch.run_task(&s.task).await.expect("run"),
        TaskOutcome::Completed
    );
    assert!(resolver.seen().is_empty());
    let cp = latest_checkpoint(&s.store, &s.task);
    let listed = cp
        .operations
        .iter()
        .find(|o| o.subject == APPEND)
        .expect("listed");
    assert!(!listed.redo_pending && !listed.needs_decision);
    assert_eq!(listed.certainty, Certainty::Partial);
}

#[tokio::test]
async fn identifiers_reused_by_a_later_run_never_merge_or_inherit_a_review() {
    let s = setup(&[("a", true)]);
    let push = sandboxed(&s.root, "call_1", "git push origin main");
    let crashing = simple(&[("a", vec![op(push.clone(), vec![OperationEvent::Started])])]);
    let resolver = Resolver::new(Decision::Deny, &[]);
    let orch = orchestrator(
        &s,
        &s.store,
        (
            crashing.clone(),
            MockScript::new().with(MockTrigger::during("a"), MockFault::Crash),
        ),
        (
            crashing,
            MockScript::new().with(MockTrigger::during("a"), MockFault::Crash),
        ),
        &resolver,
    );
    assert!(paused(&orch.run_task(&s.task).await.expect("run")));

    // The same agent resumes "the same" provider session in a new run and
    // reports the same item id, this time as completed.
    let resumed = simple(&[("a", vec![op(push, vec![OperationEvent::Started, done(0)])])]);
    let resolver = Resolver::new(Decision::Approve, &[]);
    let orch = orchestrator(
        &s,
        &s.store,
        (resumed.clone(), MockScript::new()),
        (resumed, MockScript::new()),
        &resolver,
    );
    assert_eq!(
        orch.run_task(&s.task).await.expect("resume"),
        TaskOutcome::Completed
    );
    let all = ops(&s.store, &s.task);
    assert_eq!(all.len(), 2, "one operation per run");
    assert_eq!(all[0].agent, all[1].agent);
    assert_ne!(all[0].run, all[1].run);
    assert_eq!(all[1].prior_operation.as_deref(), Some(all[0].id.as_str()));
    let first = all[0].state();
    assert_eq!(
        first.certainty,
        Certainty::Unknown,
        "the later run's report did not erase it"
    );
    assert_eq!(first.resolution, Some(Decision::Approve));
    assert_eq!(
        all[1].state().resolution,
        None,
        "the review did not transfer"
    );
    assert_eq!(all[1].state().certainty, Certainty::Confirmed);
    assert_eq!(resolver.reviews(), vec![all[0].id.clone()]);
}

#[tokio::test]
async fn a_late_report_from_the_outgoing_run_reopens_the_review() {
    let s = setup(&[("a", true)]);
    let push = sandboxed(&s.root, "i1", "git push origin main");
    let claude = simple(&[("a", vec![op(push.clone(), vec![OperationEvent::Started])])]);
    let codex = simple(&[("a", vec![write("a.txt")])]);
    let resolver = Resolver::new(Decision::Deny, &[]);
    let orch = orchestrator(
        &s,
        &s.store,
        (
            claude,
            MockScript::new().with(MockTrigger::during("a"), MockFault::Crash),
        ),
        (codex.clone(), MockScript::new()),
        &resolver,
    );
    assert!(paused(&orch.run_task(&s.task).await.expect("run")));
    let first = ops(&s.store, &s.task)[0].clone();
    assert_eq!(first.state().resolution, Some(Decision::Deny));

    // A completion for the closed operation arrives late, from its own run.
    let root = s.root.display().to_string();
    let id = s
        .store
        .record_operation(OperationReport {
            task: &s.task,
            run: &first.run,
            agent: &first.agent,
            subtask: Some("a"),
            observation: &push,
            workspace_root: &root,
            context_digest: &first.context_digest,
            event: &done(0),
        })
        .expect("late");
    assert_eq!(id, first.id);
    let state = ops(&s.store, &s.task)[0].state();
    assert_eq!(
        state.certainty,
        Certainty::Unknown,
        "a late report never makes it certain"
    );
    assert_eq!(
        state.resolution, None,
        "new information invalidates the earlier answer"
    );

    let resolver = Resolver::new(Decision::Approve, &[]);
    let orch = orchestrator(
        &s,
        &s.store,
        (codex.clone(), MockScript::new()),
        (codex, MockScript::new()),
        &resolver,
    );
    assert_eq!(
        orch.run_task(&s.task).await.expect("resume"),
        TaskOutcome::Completed
    );
    assert_eq!(
        resolver.reviews(),
        vec![first.id.clone()],
        "asked again about the same operation only"
    );
}

#[tokio::test]
async fn conflicting_terminal_reports_are_reviewed_even_in_a_completed_subtask() {
    let s = setup(&[("a", true)]);
    let claude = simple(&[(
        "a",
        vec![op(
            sandboxed(&s.root, "i1", "./scripts/seed_db.sh"),
            vec![
                OperationEvent::Started,
                done(0),
                OperationEvent::Finished {
                    status: FinishStatus::Failed,
                    exit_code: Some(2),
                },
            ],
        )],
    )]);
    let resolver = Resolver::new(Decision::Deny, &[]);
    let orch = orchestrator(
        &s,
        &s.store,
        (claude.clone(), MockScript::new()),
        (claude, MockScript::new()),
        &resolver,
    );
    assert!(paused(&orch.run_task(&s.task).await.expect("run")));
    let state = ops(&s.store, &s.task)[0].state();
    assert_eq!(state.certainty, Certainty::Unknown);
    assert_ne!(
        s.store.task(&s.task).expect("t").state,
        TaskState::Completed
    );
}
