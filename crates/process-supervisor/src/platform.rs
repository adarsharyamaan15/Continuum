//! Platform layer. Unix (macOS, Linux) is implemented; other platforms fail
//! closed: listing processes returns an error, so every termination is
//! reported as unsafe rather than silently assumed to work. Windows support
//! (Job Objects) is future work.

use std::io;
use tokio::process::Command;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessInfo {
    pub pid: i32,
    pub ppid: i32,
    pub pgid: i32,
    /// OS start time (`ps -o lstart`), used to detect PID reuse.
    pub started: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Interrupt,
    Terminate,
    Kill,
}

/// Parses `ps -A -o pid=,ppid=,pgid=,stat=,lstart=` output, skipping zombies
/// (they have exited and cannot write). Only used on Unix; kept compilable
/// everywhere so it stays tested.
#[cfg_attr(not(unix), allow(dead_code))]
pub fn parse_ps(output: &str) -> Vec<ProcessInfo> {
    output
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let pid = parts.next()?.parse().ok()?;
            let ppid = parts.next()?.parse().ok()?;
            let pgid = parts.next()?.parse().ok()?;
            let stat = parts.next()?;
            if stat.starts_with('Z') {
                return None;
            }
            let started = parts.collect::<Vec<_>>().join(" ");
            Some(ProcessInfo {
                pid,
                ppid,
                pgid,
                started,
            })
        })
        .collect()
}

#[cfg(unix)]
mod imp {
    use super::{parse_ps, ProcessInfo, Signal};
    use nix::sys::signal::{self, Signal as NixSignal};
    use nix::unistd::Pid;
    use std::io;
    use tokio::process::Command;

    fn to_nix(s: Signal) -> NixSignal {
        match s {
            Signal::Interrupt => NixSignal::SIGINT,
            Signal::Terminate => NixSignal::SIGTERM,
            Signal::Kill => NixSignal::SIGKILL,
        }
    }

    pub fn configure_group(command: &mut Command) {
        command.process_group(0);
    }

    pub fn list_processes() -> io::Result<Vec<ProcessInfo>> {
        let out = std::process::Command::new("ps")
            // `-A -o` is the POSIX form, accepted by both macOS and Linux
            // procps (BSD-style `-axo` is not portable).
            .args(["-A", "-o", "pid=,ppid=,pgid=,stat=,lstart="])
            .env("LC_ALL", "C")
            .output()?;
        if !out.status.success() {
            return Err(io::Error::other("ps failed"));
        }
        Ok(parse_ps(&String::from_utf8_lossy(&out.stdout)))
    }

    pub fn signal_group(pgid: i32, s: Signal) {
        if pgid > 1 {
            let _ = signal::killpg(Pid::from_raw(pgid), to_nix(s));
        }
    }

    pub fn signal_pid(pid: i32, s: Signal) {
        if pid > 1 {
            let _ = signal::kill(Pid::from_raw(pid), to_nix(s));
        }
    }
}

#[cfg(not(unix))]
mod imp {
    use super::{ProcessInfo, Signal};
    use std::io;
    use tokio::process::Command;

    pub fn configure_group(_command: &mut Command) {}

    pub fn list_processes() -> io::Result<Vec<ProcessInfo>> {
        Err(io::Error::other(
            "process supervision is not implemented on this platform yet",
        ))
    }

    pub fn signal_group(_pgid: i32, _s: Signal) {}

    pub fn signal_pid(_pid: i32, _s: Signal) {}
}

pub fn configure_group(command: &mut Command) {
    imp::configure_group(command);
}

pub fn list_processes() -> io::Result<Vec<ProcessInfo>> {
    imp::list_processes()
}

pub fn signal_group(pgid: i32, s: Signal) {
    imp::signal_group(pgid, s);
}

pub fn signal_pid(pid: i32, s: Signal) {
    imp::signal_pid(pid, s);
}

/// Start time of a live process, retried briefly because a just-spawned
/// process may not be listed yet.
pub fn start_time(pid: i32) -> Option<String> {
    for _ in 0..20 {
        if let Ok(procs) = list_processes() {
            if let Some(p) = procs.into_iter().find(|p| p.pid == pid) {
                return Some(p.started);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ps_lines_and_skips_zombies() {
        let out = "  101     1   101 Ss   Wed Dec  9 07:53:32 2026\n  102   101   101 Z    Wed Dec  9 07:53:33 2026\n  103   101   103 S+   Wed Dec  9 07:53:34 2026\nbogus\n";
        let procs = parse_ps(out);
        assert_eq!(procs.len(), 2);
        assert_eq!(procs[0].started, "Wed Dec 9 07:53:32 2026");
        assert_eq!(procs[1].pgid, 103);
    }
}
