//! Integration tests with real OS processes (Unix only).
//!
//! These spawn shell and Python processes that create files, start
//! descendants, keep writing after their parent exits, escape into a new
//! session, and survive a simulated application crash.
#![cfg(unix)]

use continuum_supervisor::{
    list_processes, reap_orphaned_group, ExecutionSafety, SupervisedProcess, TerminationPolicy,
};
use continuum_workspace::wait_for_quiescence;
use std::path::Path;
use std::time::Duration;
use tokio::process::Command;

fn sh(dir: &Path, script: &str) -> Command {
    let mut c = Command::new("sh");
    c.arg("-c").arg(script).current_dir(dir);
    c
}

fn alive(pid: i32) -> bool {
    list_processes().expect("ps").iter().any(|p| p.pid == pid)
}

fn size(path: &Path) -> u64 {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

async fn wait_for_file(path: &Path) {
    for _ in 0..200 {
        if path.exists() && size(path) > 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("{} never appeared", path.display());
}

/// Python writer that leaves the process group via setsid(), records its PID,
/// then appends to a file until killed.
const ESCAPER: &str = "import os,time; os.setsid(); open('escaper.pid','w').write(str(os.getpid())); f=open('escaped.txt','a')\nwhile True:\n    f.write('x\\n'); f.flush(); time.sleep(0.02)";

#[tokio::test]
async fn terminates_the_whole_process_group() {
    let dir = tempfile::tempdir().expect("tmp");
    let mut p = SupervisedProcess::spawn(&mut sh(
        dir.path(),
        "sleep 60 & sleep 60 & echo ok > started.txt; wait",
    ))
    .expect("spawn");
    wait_for_file(&dir.path().join("started.txt")).await;
    p.refresh().expect("refresh");
    let before = p.alive().expect("alive");
    assert!(before.len() >= 3, "leader plus two sleeps, got {before:?}");

    assert_eq!(
        p.terminate(TerminationPolicy::quick()).await,
        ExecutionSafety::Safe
    );
    for pid in before {
        assert!(!alive(pid), "pid {pid} survived");
    }
}

#[tokio::test]
async fn orphan_that_keeps_writing_after_its_parent_exits_is_stopped() {
    let dir = tempfile::tempdir().expect("tmp");
    let out = dir.path().join("out.txt");
    let mut p = SupervisedProcess::spawn(&mut sh(
        dir.path(),
        "( while :; do echo x >> out.txt; sleep 0.02; done ) & exit 0",
    ))
    .expect("spawn");
    assert!(
        p.wait_leader(Duration::from_secs(5)).await,
        "leader should exit immediately"
    );
    wait_for_file(&out).await;
    let growing = size(&out);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(size(&out) > growing, "orphan should still be writing");

    assert_eq!(
        p.terminate(TerminationPolicy::quick()).await,
        ExecutionSafety::Safe
    );
    assert!(
        wait_for_quiescence(
            dir.path(),
            Duration::from_millis(100),
            2,
            Duration::from_secs(2)
        )
        .is_ok(),
        "workspace must be quiet once the group is gone"
    );
}

#[tokio::test]
async fn descendant_that_escaped_the_group_is_stopped_if_it_was_observed() {
    let dir = tempfile::tempdir().expect("tmp");
    let script = format!("python3 -c \"{ESCAPER}\" & wait");
    let mut p = SupervisedProcess::spawn(&mut sh(dir.path(), &script)).expect("spawn");
    wait_for_file(&dir.path().join("escaper.pid")).await;
    let escaper: i32 = std::fs::read_to_string(dir.path().join("escaper.pid"))
        .expect("pid")
        .trim()
        .parse()
        .expect("int");
    // The shell is still its parent, so the supervisor can see it.
    p.refresh().expect("refresh");

    assert_eq!(
        p.terminate(TerminationPolicy::quick()).await,
        ExecutionSafety::Safe
    );
    assert!(!alive(escaper), "escaped writer survived");
}

#[tokio::test]
async fn unobserved_escape_is_caught_by_the_quiescence_check() {
    // Process groups are not a security boundary. A descendant that escapes
    // and is orphaned before the supervisor ever sees it is invisible to the
    // process view; the filesystem check must then refuse the handoff.
    let dir = tempfile::tempdir().expect("tmp");
    let script = format!("python3 -c \"{ESCAPER}\" & exit 0");
    let mut p = SupervisedProcess::spawn(&mut sh(dir.path(), &script)).expect("spawn");
    assert!(p.wait_leader(Duration::from_secs(5)).await);
    wait_for_file(&dir.path().join("escaper.pid")).await;
    let escaper: i32 = std::fs::read_to_string(dir.path().join("escaper.pid"))
        .expect("pid")
        .trim()
        .parse()
        .expect("int");

    let process_view = p.terminate(TerminationPolicy::quick()).await;
    let files = wait_for_quiescence(
        dir.path(),
        Duration::from_millis(100),
        2,
        Duration::from_millis(800),
    );

    // Clean up before asserting so a failure doesn't leak a process.
    let _ = std::process::Command::new("kill")
        .args(["-9", &escaper.to_string()])
        .status();

    assert_eq!(
        process_view,
        ExecutionSafety::Safe,
        "the escaped process is invisible to the group view"
    );
    let still = files.expect_err("files are still changing, so the workspace is not safe");
    assert!(still.paths.iter().any(|p| p == "escaped.txt"));
}

#[tokio::test]
async fn orphaned_group_from_a_crashed_app_is_reaped_on_restart() {
    let dir = tempfile::tempdir().expect("tmp");
    let p = SupervisedProcess::spawn(&mut sh(
        dir.path(),
        "while :; do echo x >> w.txt; sleep 0.05; done",
    ))
    .expect("spawn");
    let identity = p.identity().clone();
    assert!(!identity.started.is_empty());
    // Simulate an application crash: the supervisor never runs its cleanup.
    std::mem::forget(p);
    wait_for_file(&dir.path().join("w.txt")).await;
    assert!(alive(identity.pid));

    assert_eq!(
        reap_orphaned_group(&identity, TerminationPolicy::quick()).await,
        ExecutionSafety::Safe
    );
    assert!(!alive(identity.pid));
}

#[tokio::test]
async fn reaping_never_touches_a_reused_pid() {
    // The test runner itself is alive, but with a different start time than
    // recorded, so it must be treated as an unrelated process.
    let me = i32::try_from(std::process::id()).expect("pid");
    let identity = continuum_supervisor::ProcessIdentity {
        pid: me,
        pgid: me,
        started: "Thu Jan  1 00:00:00 1970".into(),
    };
    assert_eq!(
        reap_orphaned_group(&identity, TerminationPolicy::quick()).await,
        ExecutionSafety::Safe
    );
    assert!(alive(me));
}

#[tokio::test]
async fn nothing_left_running_is_safe() {
    let dir = tempfile::tempdir().expect("tmp");
    let mut p = SupervisedProcess::spawn(&mut sh(dir.path(), "exit 0")).expect("spawn");
    assert!(p.wait_leader(Duration::from_secs(5)).await);
    let identity = p.identity().clone();
    assert_eq!(
        p.terminate(TerminationPolicy::quick()).await,
        ExecutionSafety::Safe
    );
    assert_eq!(
        reap_orphaned_group(&identity, TerminationPolicy::quick()).await,
        ExecutionSafety::Safe
    );
}
