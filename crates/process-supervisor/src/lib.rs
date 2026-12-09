//! Process supervision for agent executions.
//!
//! Every external agent (Codex, Claude Code, …) runs as the leader of its own
//! **process group**. The supervisor:
//!
//! 1. records the leader's identity (PID, group, OS start time) so it can be
//!    found again after an application crash;
//! 2. tracks descendants it has seen, including ones that left the group;
//! 3. terminates with an escalation ladder: SIGINT → SIGTERM → SIGKILL, each
//!    with a bounded grace period, signalling the whole group and every
//!    tracked descendant;
//! 4. **verifies** termination by listing processes, and reports
//!    [`ExecutionSafety::Unsafe`] if anything it is responsible for might
//!    still be running (fail closed).
//!
//! Limits, stated plainly: process groups are not a security boundary. A
//! descendant can call `setsid()`/`setpgid()` to leave the group, and if it
//! does so between two observations the supervisor cannot know about it. The
//! workspace quiescence check in `continuum-workspace` is the second line of
//! defence: if files keep changing after termination, the execution is
//! treated as unsafe. Strong isolation needs an OS or provider sandbox.

mod platform;

pub use continuum_core::ExecutionSafety;
pub use platform::{list_processes, ProcessInfo};

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::time::Duration;
use tokio::process::{Child, Command};
use tokio::time::Instant;

/// Enough information to find a process group again and to recognise PID
/// reuse.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessIdentity {
    pub pid: i32,
    pub pgid: i32,
    pub started: String,
}

#[derive(Clone, Copy, Debug)]
pub struct TerminationPolicy {
    pub interrupt_grace: Duration,
    pub terminate_grace: Duration,
    pub kill_grace: Duration,
    pub poll_interval: Duration,
}

impl Default for TerminationPolicy {
    fn default() -> Self {
        Self {
            interrupt_grace: Duration::from_secs(3),
            terminate_grace: Duration::from_secs(3),
            kill_grace: Duration::from_secs(2),
            poll_interval: Duration::from_millis(50),
        }
    }
}

impl TerminationPolicy {
    /// Short timings for tests.
    pub fn quick() -> Self {
        Self {
            interrupt_grace: Duration::from_millis(300),
            terminate_grace: Duration::from_millis(300),
            kill_grace: Duration::from_millis(500),
            poll_interval: Duration::from_millis(20),
        }
    }
}

/// An external process group under supervision.
pub struct SupervisedProcess {
    child: Child,
    identity: ProcessIdentity,
    /// Descendants seen so far (PID → start time), including ones that may
    /// have moved to another process group.
    tracked: BTreeMap<i32, String>,
    released: bool,
}

impl std::fmt::Debug for SupervisedProcess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SupervisedProcess")
            .field("identity", &self.identity)
            .field("tracked", &self.tracked.len())
            .finish()
    }
}

impl SupervisedProcess {
    /// Spawns `command` as the leader of a new process group.
    pub fn spawn(command: &mut Command) -> io::Result<Self> {
        platform::configure_group(command);
        command.kill_on_drop(true);
        let child = command.spawn()?;
        let pid = child
            .id()
            .and_then(|p| i32::try_from(p).ok())
            .ok_or_else(|| io::Error::other("spawned process has no pid"))?;
        let started = platform::start_time(pid).unwrap_or_default();
        Ok(Self {
            child,
            identity: ProcessIdentity {
                pid,
                pgid: pid,
                started,
            },
            tracked: BTreeMap::new(),
            released: false,
        })
    }

    pub fn identity(&self) -> &ProcessIdentity {
        &self.identity
    }

    /// Access to stdin/stdout/stderr handles.
    pub fn child_mut(&mut self) -> &mut Child {
        &mut self.child
    }

    /// Records every current descendant of the leader and every member of its
    /// group. Call this regularly while the process runs.
    pub fn refresh(&mut self) -> io::Result<()> {
        let procs = list_processes()?;
        let mut frontier: Vec<i32> = vec![self.identity.pid];
        frontier.extend(self.tracked.keys().copied());
        let mut changed = true;
        while changed {
            changed = false;
            for p in &procs {
                let related = p.pgid == self.identity.pgid || frontier.contains(&p.ppid);
                if related && p.pid != self.identity.pid && !self.tracked.contains_key(&p.pid) {
                    self.tracked.insert(p.pid, p.started.clone());
                    frontier.push(p.pid);
                    changed = true;
                }
            }
        }
        Ok(())
    }

    /// PIDs this supervisor is responsible for that are still alive.
    pub fn alive(&mut self) -> io::Result<Vec<i32>> {
        // Reap the leader if it has exited so it does not linger as a zombie.
        let _ = self.child.try_wait();
        let procs = list_processes()?;
        Ok(procs
            .iter()
            .filter(|p| {
                p.pgid == self.identity.pgid
                    || self
                        .tracked
                        .get(&p.pid)
                        .is_some_and(|started| *started == p.started)
            })
            .map(|p| p.pid)
            .collect())
    }

    /// Waits for the leader to exit by itself.
    pub async fn wait_leader(&mut self, timeout: Duration) -> bool {
        tokio::time::timeout(timeout, self.child.wait())
            .await
            .is_ok()
    }

    /// Stops everything this execution started and verifies it.
    pub async fn terminate(&mut self, policy: TerminationPolicy) -> ExecutionSafety {
        let _ = self.refresh();
        let pgid = self.identity.pgid;
        let tracked: Vec<i32> = self.tracked.keys().copied().collect();
        let verdict = terminate_members(
            policy,
            |signal| {
                platform::signal_group(pgid, signal);
                for pid in &tracked {
                    platform::signal_pid(*pid, signal);
                }
            },
            || self.alive(),
        )
        .await;
        self.released = verdict.is_safe();
        verdict
    }
}

impl Drop for SupervisedProcess {
    fn drop(&mut self) {
        if !self.released {
            // Best effort only: a dropped supervisor never reports "safe".
            platform::signal_group(self.identity.pgid, platform::Signal::Kill);
            for pid in self.tracked.keys() {
                platform::signal_pid(*pid, platform::Signal::Kill);
            }
        }
    }
}

async fn terminate_members(
    policy: TerminationPolicy,
    mut send: impl FnMut(platform::Signal),
    mut alive: impl FnMut() -> io::Result<Vec<i32>>,
) -> ExecutionSafety {
    let ladder = [
        (platform::Signal::Interrupt, policy.interrupt_grace),
        (platform::Signal::Terminate, policy.terminate_grace),
        (platform::Signal::Kill, policy.kill_grace),
    ];
    for (signal, grace) in ladder {
        match alive() {
            Ok(pids) if pids.is_empty() => return ExecutionSafety::Safe,
            Ok(_) => {}
            Err(e) => {
                return ExecutionSafety::Unsafe {
                    reason: format!("could not list processes: {e}"),
                }
            }
        }
        send(signal);
        let deadline = Instant::now() + grace;
        while Instant::now() < deadline {
            tokio::time::sleep(policy.poll_interval).await;
            if matches!(alive(), Ok(ref p) if p.is_empty()) {
                return ExecutionSafety::Safe;
            }
        }
    }
    match alive() {
        Ok(pids) if pids.is_empty() => ExecutionSafety::Safe,
        Ok(pids) => ExecutionSafety::Unsafe {
            reason: format!("processes {pids:?} were still running after SIGKILL"),
        },
        Err(e) => ExecutionSafety::Unsafe {
            reason: format!("could not list processes: {e}"),
        },
    }
}

/// After an application crash: finds the process group recorded for an
/// execution and stops it, if it still exists.
///
/// POSIX does not reuse a PID while a process group with that ID exists. So
/// if the recorded leader PID now belongs to a process with a different start
/// time, the original group had already disappeared.
pub async fn reap_orphaned_group(
    identity: &ProcessIdentity,
    policy: TerminationPolicy,
) -> ExecutionSafety {
    let procs = match list_processes() {
        Ok(p) => p,
        Err(e) => {
            return ExecutionSafety::Unsafe {
                reason: format!("could not list processes: {e}"),
            }
        }
    };
    let leader_reused = procs.iter().any(|p| {
        p.pid == identity.pid && !identity.started.is_empty() && p.started != identity.started
    });
    let members = |procs: &[ProcessInfo]| -> Vec<i32> {
        procs
            .iter()
            .filter(|p| p.pgid == identity.pgid)
            .filter(|p| !(leader_reused && p.pid == identity.pid))
            .map(|p| p.pid)
            .collect()
    };
    if leader_reused || members(&procs).is_empty() {
        return ExecutionSafety::Safe;
    }
    terminate_members(
        policy,
        |signal| platform::signal_group(identity.pgid, signal),
        || list_processes().map(|p| members(&p)),
    )
    .await
}
