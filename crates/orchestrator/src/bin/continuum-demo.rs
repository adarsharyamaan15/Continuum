//! Continuum proof-of-concept runner.
//!
//! Runs the demo task with the two MOCK agents and prints the live timeline:
//!
//! ```text
//! cargo run -p continuum-orchestrator --bin continuum-demo -- proactive
//! cargo run -p continuum-orchestrator --bin continuum-demo -- reactive
//! cargo run -p continuum-orchestrator --bin continuum-demo -- unknown-telemetry
//! ```
//!
//! Each run uses a fresh demo workspace and SQLite database under
//! `target/continuum-demo/<scenario>/`. Nothing outside that folder is touched.

use continuum_agents::mock::{demo, MockAgent, MockFault, MockScript, MockTrigger};
use continuum_agents::{discovery, AgentRegistry};
use continuum_core::{SystemClock, TelemetryCapability};
use continuum_orchestrator::{
    Orchestrator, OrchestratorConfig, OrchestratorEvent, ScriptedResolver, TaskOutcome,
};
use continuum_storage::Store;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

const HOUR_MS: i64 = 60 * 60 * 1000;

#[tokio::main]
async fn main() -> ExitCode {
    let scenario = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "proactive".into());
    let claude_script = match scenario.as_str() {
        "proactive" => MockScript::new().with(
            MockTrigger::after(demo::S2_WIRE_REGISTRATION),
            MockFault::UsageReading {
                window: "five_hour".into(),
                used_percent: 87.0,
                resets_in_ms: 2 * HOUR_MS,
            },
        ),
        "reactive" => MockScript::new().with(
            MockTrigger::during(demo::S3_UNIT_TESTS),
            MockFault::UsageLimitReached {
                window: Some("five_hour".into()),
                resets_in_ms: Some(2 * HOUR_MS),
            },
        ),
        "unknown-telemetry" => MockScript::new()
            .telemetry(TelemetryCapability::Unavailable)
            .with(
                MockTrigger::before(demo::S1_VALIDATION_MODULE),
                MockFault::TelemetryUnavailable,
            )
            .with(
                MockTrigger::during(demo::S3_UNIT_TESTS),
                MockFault::UsageLimitReached {
                    window: None,
                    resets_in_ms: None,
                },
            ),
        other => {
            eprintln!("unknown scenario `{other}`; use proactive | reactive | unknown-telemetry");
            return ExitCode::from(2);
        }
    };

    match run(&scenario, claude_script).await {
        Ok(TaskOutcome::Completed) => ExitCode::SUCCESS,
        Ok(_) => ExitCode::from(1),
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

async fn run(
    scenario: &str,
    claude_script: MockScript,
) -> Result<TaskOutcome, Box<dyn std::error::Error>> {
    println!("Continuum proof of concept: scenario `{scenario}`");
    println!("NOTE: both agents and all usage telemetry below are MOCK / SIMULATED.\n");

    println!("Installed coding-agent CLIs (real discovery, not used in this demo):");
    for client in discovery::discover().await {
        match (&client.executable, &client.version) {
            (Some(path), version) => println!(
                "  {:<13} {} ({})",
                client.name,
                path.display(),
                version.as_deref().unwrap_or("version unknown")
            ),
            (None, _) => println!("  {:<13} not found on PATH", client.name),
        }
    }
    println!();

    let base = demo_dir(scenario)?;
    let workspace = base.join("workspace");
    std::fs::create_dir_all(&workspace)?;
    demo::seed_workspace(&workspace)?;

    let clock = Arc::new(SystemClock);
    let store = Arc::new(Store::open(&base.join("state.db"), clock.clone())?);
    let claude = Arc::new(MockAgent::claude(clock.clone(), claude_script));
    let codex = Arc::new(MockAgent::codex(clock.clone(), MockScript::new()));
    let mut registry = AgentRegistry::new();
    registry.register(claude).register(codex);

    let orchestrator = Orchestrator::new(
        store.clone(),
        registry,
        clock,
        Arc::new(ScriptedResolver::approve_for_task()),
        OrchestratorConfig::default(),
    )?;
    let mut events = orchestrator.subscribe();
    let printer = tokio::spawn(async move {
        while let Ok(event) = events.recv().await {
            print_event(&event);
        }
    });

    let project = orchestrator.create_project(&workspace)?;
    let task = orchestrator.submit_task(&project, &demo::task_spec())?;
    println!("Task {task}: {}\n", demo::task_spec().objective);
    let outcome = orchestrator.run_task(&task).await?;
    drop(orchestrator);
    let _ = printer.await;

    println!("\nOutcome: {outcome:?}");
    println!("\nCompleted subtasks (who did what):");
    for (subtask, agent) in store.completed_subtasks(&task)? {
        println!("  {subtask:<22} {agent}");
    }
    println!("\nCheckpoints:");
    for cp in store.checkpoints(&task)? {
        println!(
            "  {:<32} valid={:<5} digest={}",
            cp.reason,
            cp.valid,
            cp.digest.get(..16).unwrap_or(&cp.digest)
        );
    }
    if let Some(cp) = store
        .checkpoints(&task)?
        .into_iter()
        .rev()
        .find(|c| c.reason != "completion" && c.valid)
    {
        let path = base.join("handoff-checkpoint.json");
        std::fs::write(&path, serde_json::to_string_pretty(&cp.payload)?)?;
        println!("\nHandoff checkpoint written to {}", path.display());
    }
    println!("State database: {}", base.join("state.db").display());
    println!("Workspace:      {}", workspace.display());
    Ok(outcome)
}

/// A fresh directory under `target/continuum-demo/<scenario>`.
fn demo_dir(scenario: &str) -> std::io::Result<PathBuf> {
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target"));
    let dir = target.join("continuum-demo").join(scenario);
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    std::fs::create_dir_all(&dir)?;
    dir.canonicalize()
}

fn print_event(event: &OrchestratorEvent) {
    match event {
        OrchestratorEvent::StateChanged {
            from, to, reason, ..
        } => {
            println!("  [state]   {from} -> {to}: {reason}");
        }
        OrchestratorEvent::Agent {
            agent,
            simulated,
            event,
            ..
        } => {
            let tag = if *simulated { " [MOCK]" } else { "" };
            let detail = serde_json::to_string(event).unwrap_or_default();
            println!("  [{agent}]{tag} {detail}");
        }
        OrchestratorEvent::System { kind, detail, .. } => {
            println!("  [continuum] {kind}: {detail}");
        }
        OrchestratorEvent::CheckpointSaved { reason, valid, .. } => {
            println!("  [checkpoint] {reason} (valid: {valid})");
        }
    }
}
