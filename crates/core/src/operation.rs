//! Operation ledger model (ADR 0007). Pure functions, no I/O.
//!
//! An operation's state is **derived** by folding its append-only events.
//! Five dimensions are kept apart and never inferred from one another:
//! lifecycle, authorization, side-effect scope (with its evidence), outcome
//! certainty, and replay hints (display only; they never establish safety).
//!
//! What this does **not** do: guarantee exactly-once execution, stop an
//! agent from repeating an equivalent command, or prove that an operation had
//! no external effect.

use crate::permission::Decision;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationKind {
    Command,
    FileChange,
    ToolCall,
}

/// The sandbox the provider reported for the session (never assumed from
/// what Continuum requested).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxEvidence {
    /// e.g. `workspaceWrite`, `readOnly`, `dangerFullAccess`, `externalSandbox`.
    pub policy: String,
    pub network_access: Option<bool>,
    pub writable_roots: Vec<String>,
}

/// What an adapter reports about one operation. Identifiers correlate
/// repeated and out-of-order reports into one record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationObservation {
    /// Provider session (e.g. Codex thread id).
    pub session: Option<String>,
    /// Provider item id.
    pub item: Option<String>,
    pub kind: OperationKind,
    /// Exact command text, file list or tool name (redacted on storage).
    pub subject: String,
    pub cwd: Option<String>,
    pub sandbox: Option<SandboxEvidence>,
    /// Provider hints such as `commandActions` or an MCP `readOnlyHint`.
    /// Shown to the user; never used to establish safety.
    #[serde(default)]
    pub hints: Vec<String>,
    /// Paths reported for file changes.
    #[serde(default)]
    pub paths: Vec<String>,
}

impl OperationObservation {
    /// Correlation key, if the provider supplied identifiers.
    pub fn correlation(&self) -> Option<String> {
        match (&self.session, &self.item) {
            (Some(s), Some(i)) => Some(format!("{s}/{i}")),
            (None, Some(i)) => Some(format!("-/{i}")),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FinishStatus {
    Completed,
    Failed,
    /// The provider declined to run it (e.g. the user denied it).
    Declined,
    Cancelled,
}

/// Append-only lifecycle events.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum OperationEvent {
    /// Seen before it ran (Continuum controlled dispatch, e.g. an approval).
    Requested,
    /// Seen running. For provider-dispatched operations this is observed
    /// after the operation had already begun.
    Started,
    Finished {
        status: FinishStatus,
        exit_code: Option<i32>,
    },
    AuthorizationDecided {
        decision: Decision,
    },
    /// Closed by Continuum: the run ended or the app restarted without a
    /// provider report.
    Interrupted {
        reason: String,
    },
    /// The user reviewed an uncertain outcome. Invalidated by any later
    /// material event (new evidence needs a new review).
    Resolved {
        decision: Decision,
    },
    /// A later report about the same provider item, in the same run, whose
    /// details (kind, command, working directory or sandbox) differ
    /// materially from the first one.
    ObservationChanged {
        observation: Box<OperationObservation>,
    },
}

impl OperationObservation {
    /// Whether `other` describes this operation differently in a way that
    /// matters for its risk. Fields a report leaves out are not changes.
    pub fn materially_differs(&self, other: &OperationObservation) -> bool {
        let commands = self.kind == OperationKind::Command && other.kind == OperationKind::Command;
        self.kind != other.kind
            || (commands && self.subject != other.subject)
            || matches!((&self.cwd, &other.cwd), (Some(a), Some(b)) if a != b)
            || matches!((&self.sandbox, &other.sandbox), (Some(a), Some(b)) if a != b)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lifecycle {
    Observed,
    Requested,
    Started,
    Completed,
    Failed,
    Declined,
    Cancelled,
    Interrupted,
}

impl Lifecycle {
    pub fn is_open(self) -> bool {
        matches!(
            self,
            Lifecycle::Observed | Lifecycle::Requested | Lifecycle::Started
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Authorization {
    /// The provider ran it under its own policy without asking.
    NotRequested,
    Pending,
    Approved,
    Denied,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Read-only sandbox without network (provider-reported).
    None,
    /// Writes limited to the project (and temp folders), no network
    /// (provider-reported sandbox).
    Workspace,
    LocalSystem,
    External,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Certainty {
    /// Reported finished successfully, or reported as not having run.
    Confirmed,
    /// Failed or cancelled: effects may already have happened.
    Partial,
    /// Never reported finished, or conflicting reports.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationState {
    pub lifecycle: Lifecycle,
    pub authorization: Authorization,
    pub scope: Scope,
    pub scope_evidence: Vec<String>,
    pub certainty: Certainty,
    pub exit_code: Option<i32>,
    pub resolution: Option<Decision>,
    /// Anomalies: duplicates, missing starts, conflicts.
    pub notes: Vec<String>,
}

/// Folds events into a state. Robust to duplicate, missing and
/// out-of-order events:
/// - the first terminal report wins; conflicting terminal reports make the
///   outcome unknown;
/// - once Continuum has closed an operation as interrupted, a late
///   completion is noted but never makes the outcome certain;
/// - any material event after a review invalidates that review.
pub fn derive(
    observation: &OperationObservation,
    workspace_root: &str,
    events: &[OperationEvent],
) -> OperationState {
    let mut terminal: Option<(FinishStatus, Option<i32>)> = None;
    let mut conflicting = false;
    let mut requested = false;
    let mut started = false;
    let mut decision: Option<Decision> = None;
    let mut resolution: Option<Decision> = None;
    let mut closed: Option<String> = None;
    let mut later: Vec<&OperationObservation> = Vec::new();
    let mut notes: Vec<String> = Vec::new();

    for event in events {
        let material = match event {
            OperationEvent::Requested => {
                let first = !requested;
                requested = true;
                first
            }
            OperationEvent::Started => {
                if terminal.is_some() || closed.is_some() {
                    notes.push("a start was reported after the operation had ended".into());
                }
                let first = !started;
                started = true;
                first
            }
            OperationEvent::Finished { status, exit_code } => {
                if closed.is_some() {
                    conflicting = true;
                    notes.push(format!(
                        "a completion ({status:?}, exit code {}) was reported after Continuum had closed it as interrupted; the outcome stays unknown",
                        exit_code.map_or("none".into(), |c| c.to_string())
                    ));
                    true
                } else {
                    match &terminal {
                        None => {
                            if !started && !requested {
                                notes.push("its start was never reported".into());
                            }
                            terminal = Some((*status, *exit_code));
                            true
                        }
                        Some((first, first_code)) if first == status && first_code == exit_code => {
                            notes.push("a duplicate completion report was ignored".into());
                            false
                        }
                        Some(_) => {
                            conflicting = true;
                            notes.push("conflicting completion reports were received".into());
                            true
                        }
                    }
                }
            }
            OperationEvent::AuthorizationDecided { decision: d } => {
                let changed = decision != Some(*d);
                decision = Some(*d);
                changed
            }
            OperationEvent::Interrupted { reason } => {
                if terminal.is_none() && closed.is_none() {
                    closed = Some(reason.clone());
                    true
                } else {
                    false
                }
            }
            OperationEvent::ObservationChanged { observation: o } => {
                notes.push(format!(
                    "the provider later reported different details for it: `{}`",
                    o.subject
                ));
                later.push(o);
                true
            }
            OperationEvent::Resolved { decision: d } => {
                resolution = Some(*d);
                false
            }
        };
        if material && resolution.is_some() && !matches!(event, OperationEvent::Resolved { .. }) {
            resolution = None;
            notes.push(
                "new information arrived after your review, so it needs reviewing again".into(),
            );
        }
    }

    let authorization = match decision {
        Some(Decision::Approve) => Authorization::Approved,
        Some(Decision::Deny) => Authorization::Denied,
        None if requested => Authorization::Pending,
        None => Authorization::NotRequested,
    };

    let (lifecycle, certainty, exit_code) = if let Some(reason) = &closed {
        notes.push(reason.clone());
        (Lifecycle::Interrupted, Certainty::Unknown, None)
    } else if let Some((status, code)) = terminal {
        let failed_exit = matches!(code, Some(c) if c != 0);
        let (lc, cert) = match status {
            FinishStatus::Completed if failed_exit => (Lifecycle::Failed, Certainty::Partial),
            FinishStatus::Completed => (Lifecycle::Completed, Certainty::Confirmed),
            FinishStatus::Failed => (Lifecycle::Failed, Certainty::Partial),
            FinishStatus::Declined => (Lifecycle::Declined, Certainty::Confirmed),
            FinishStatus::Cancelled => (Lifecycle::Cancelled, Certainty::Partial),
        };
        (
            lc,
            if conflicting {
                Certainty::Unknown
            } else {
                cert
            },
            code,
        )
    } else if decision == Some(Decision::Deny) {
        // Denied before it ran.
        (Lifecycle::Declined, Certainty::Confirmed, None)
    } else if started {
        (Lifecycle::Started, Certainty::Unknown, None)
    } else if requested {
        (Lifecycle::Requested, Certainty::Unknown, None)
    } else {
        (Lifecycle::Observed, Certainty::Unknown, None)
    };

    let escalated = authorization == Authorization::Approved;
    let (mut scope, mut scope_evidence) = classify_scope(observation, workspace_root, escalated);
    for o in later {
        let (other, evidence) = classify_scope(o, workspace_root, escalated);
        if other != scope {
            scope = if scope == Scope::External || other == Scope::External {
                Scope::External
            } else {
                Scope::Unknown
            };
        }
        scope_evidence.extend(evidence.into_iter().map(|e| format!("later report: {e}")));
    }
    OperationState {
        lifecycle,
        authorization,
        scope,
        scope_evidence,
        certainty,
        exit_code,
        resolution,
        notes,
    }
}

fn inside(path: &str, root: &str) -> bool {
    let root = root.trim_end_matches('/');
    path == root || path.starts_with(&format!("{root}/"))
}

/// Side-effect scope from **inspected** evidence, then raised (never
/// lowered) by command patterns.
pub fn classify_scope(
    observation: &OperationObservation,
    workspace_root: &str,
    escalated: bool,
) -> (Scope, Vec<String>) {
    let mut evidence = Vec::new();
    let mut scope = if escalated {
        evidence.push("you approved running it outside the provider's sandbox".into());
        Scope::External
    } else {
        match observation.kind {
            OperationKind::ToolCall => {
                evidence.push(
                    "tool calls run outside the provider's sandbox; any read-only hint is advisory"
                        .into(),
                );
                Scope::Unknown
            }
            OperationKind::FileChange if !observation.paths.is_empty() => {
                if observation.paths.iter().all(|p| inside(p, workspace_root)) {
                    evidence.push(
                        "the provider reported file changes only inside the project folder".into(),
                    );
                    Scope::Workspace
                } else {
                    evidence.push(
                        "the provider reported file changes outside the project folder".into(),
                    );
                    Scope::LocalSystem
                }
            }
            _ => sandbox_scope(observation.sandbox.as_ref(), workspace_root, &mut evidence),
        }
    };
    if observation.kind == OperationKind::Command {
        if let Some((raised, why)) = pattern_risk(&observation.subject) {
            // Patterns only ever raise the scope.
            let higher = matches!(
                (scope, raised),
                (_, Scope::External) | (Scope::None | Scope::Workspace, Scope::LocalSystem)
            );
            evidence.push(why);
            if higher {
                scope = raised;
            }
        }
    }
    (scope, evidence)
}

fn sandbox_scope(
    sandbox: Option<&SandboxEvidence>,
    workspace_root: &str,
    evidence: &mut Vec<String>,
) -> Scope {
    let Some(sb) = sandbox else {
        evidence.push("no sandbox policy was reported for this session".into());
        return Scope::Unknown;
    };
    let network = sb.network_access;
    match sb.policy.as_str() {
        "readOnly" if network == Some(false) => {
            evidence
                .push("the provider reported a read-only sandbox without network access".into());
            Scope::None
        }
        "workspaceWrite" if network == Some(false) => {
            let extra: Vec<&String> = sb
                .writable_roots
                .iter()
                .filter(|r| !inside(r, workspace_root))
                .collect();
            if extra.is_empty() {
                evidence.push(
                    "the provider reported a workspace-write sandbox without network access (writes limited to the project and temporary folders, as enforced by the provider)".into(),
                );
                Scope::Workspace
            } else {
                evidence.push(format!(
                    "the sandbox also allows writing to {}",
                    extra
                        .iter()
                        .map(|s| s.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
                Scope::Unknown
            }
        }
        "dangerFullAccess" => {
            evidence.push("the provider reported full access (no sandbox)".into());
            Scope::Unknown
        }
        other => {
            evidence.push(format!(
                "sandbox `{other}` with network access {}",
                match network {
                    Some(true) => "enabled",
                    Some(false) => "disabled",
                    None => "unknown",
                }
            ));
            Scope::Unknown
        }
    }
}

/// Splits a command line into simple commands. Over-splitting is harmless
/// (patterns can only raise risk). Shell wrappers like `/bin/zsh -lc "…"`
/// are unwrapped.
pub fn segments(command: &str) -> Vec<Vec<String>> {
    let cleaned: String = command
        .chars()
        .map(|c| match c {
            '"' | '\'' | '`' | '(' | ')' | '{' | '}' => ' ',
            '\n' | ';' | '|' | '&' => '\u{1}',
            c => c,
        })
        .collect();
    let mut out = Vec::new();
    for part in cleaned.split('\u{1}') {
        let mut words: Vec<String> = part.split_whitespace().map(str::to_owned).collect();
        // Drop wrappers, their flags (`zsh -lc`) and variable assignments
        // (`FOO=1 cmd`); they don't change what runs.
        let mut after_wrapper = false;
        while let Some(first) = words.first() {
            let base = first.rsplit('/').next().unwrap_or("");
            let wrapper = matches!(
                base,
                "sh" | "bash" | "zsh" | "env" | "nohup" | "time" | "exec" | "command"
            );
            let assignment = first.contains('=') && !first.starts_with('-');
            let wrapper_flag = after_wrapper && first.starts_with('-');
            if !(wrapper || assignment || wrapper_flag) {
                break;
            }
            after_wrapper |= wrapper;
            words.remove(0);
        }
        if !words.is_empty() {
            out.push(words);
        }
    }
    out
}

/// Risk raised by recognisable commands. Returns `None` when nothing is
/// recognised (which says nothing about safety).
pub fn pattern_risk(command: &str) -> Option<(Scope, String)> {
    let mut found: Option<(Scope, String)> = None;
    for words in segments(command) {
        let program = words[0].rsplit('/').next().unwrap_or("").to_lowercase();
        let rest: Vec<String> = words[1..].iter().map(|w| w.to_lowercase()).collect();
        let has = |w: &str| rest.iter().any(|r| r == w);
        let sub = rest
            .iter()
            .find(|r| !r.starts_with('-'))
            .cloned()
            .unwrap_or_default();
        let external = match program.as_str() {
            "git" => matches!(sub.as_str(), "push" | "send-email"),
            "gh" => !matches!(sub.as_str(), "auth" | "help" | "status" | ""),
            "npm" | "pnpm" | "yarn" => {
                sub == "publish"
                    || (sub == "run"
                        && rest.iter().any(|r| {
                            r.contains("deploy") || r.contains("release") || r.contains("publish")
                        }))
            }
            "cargo" => sub == "publish",
            "twine" | "gem" => matches!(sub.as_str(), "upload" | "push"),
            "docker" | "podman" => matches!(sub.as_str(), "push" | "login"),
            "kubectl" | "helm" => !matches!(
                sub.as_str(),
                "get" | "describe" | "version" | "template" | "lint" | ""
            ),
            "terraform" | "tofu" | "pulumi" => {
                matches!(sub.as_str(), "apply" | "destroy" | "import" | "up")
            }
            "aws" | "gcloud" | "az" | "heroku" | "vercel" | "netlify" | "fly" | "flyctl"
            | "firebase" | "serverless" | "stripe" => true,
            "ssh" | "scp" | "rsync" | "sftp" | "sendmail" | "mail" => true,
            "curl" | "wget" | "http" | "https" | "xh" => rest.iter().any(|r| {
                matches!(
                    r.as_str(),
                    "post"
                        | "put"
                        | "patch"
                        | "delete"
                        | "-d"
                        | "--data"
                        | "--data-raw"
                        | "-f"
                        | "--form"
                        | "-t"
                        | "--upload-file"
                        | "--post-data"
                        | "--method"
                ) || r.starts_with("-xp")
                    || r.starts_with("-xd")
                    || r == "-x"
            }),
            "psql" | "mysql" | "mongosh" | "mongo" | "redis-cli" => {
                rest.iter()
                    .any(|r| r == "-h" || r.starts_with("--host") || r.contains("://"))
                    && !rest
                        .iter()
                        .any(|r| r.contains("localhost") || r.contains("127.0.0.1"))
            }
            "make" => rest
                .iter()
                .any(|r| r.contains("deploy") || r.contains("release") || r.contains("publish")),
            _ => false,
        };
        if external {
            return Some((
                Scope::External,
                format!("`{}` can act outside this machine", words.join(" ")),
            ));
        }
        let local = match program.as_str() {
            "sudo" | "doas" | "launchctl" | "systemctl" | "crontab" | "defaults" => true,
            "brew" | "port" => matches!(
                sub.as_str(),
                "install" | "uninstall" | "upgrade" | "remove" | "services"
            ),
            "apt" | "apt-get" | "yum" | "dnf" | "pacman" => true,
            "npm" | "pnpm" | "yarn" => has("-g") || has("--global") || sub == "link",
            "pip" | "pip3" => sub == "install" && (has("--user") || !has("--target")),
            "cargo" | "go" => sub == "install",
            "docker" | "podman" => matches!(
                sub.as_str(),
                "run" | "rm" | "rmi" | "build" | "compose" | "volume" | "network"
            ),
            _ => false,
        };
        if local && found.is_none() {
            found = Some((
                Scope::LocalSystem,
                format!(
                    "`{}` changes this machine outside the project",
                    words.join(" ")
                ),
            ));
        }
    }
    found
}

/// Whether resuming must wait for the user to review this operation.
///
/// `redo_pending` is true when the subtask the operation ran in is not
/// complete (or unknown), so the next agent will redo that subtask and may
/// run the operation again.
///
/// - Unknown outcome: always, unless the sandbox was read-only.
/// - Partial outcome (failed or cancelled after starting): when it may have
///   reached beyond the project, **or** when it may be replayed. Workspace
///   confinement never establishes that a replay is safe, and a nonzero
///   exit code never establishes that nothing happened.
/// - A failure inside a subtask the same agent went on to complete is an
///   ordinary failure the agent saw and handled: listed, not gated.
/// - Confirmed outcomes are not gated individually; repeating an
///   interrupted subtask that is not declared idempotent needs its own
///   retry approval.
pub fn needs_resolution(state: &OperationState, redo_pending: bool) -> bool {
    if state.resolution == Some(Decision::Approve) || state.scope == Scope::None {
        return false;
    }
    match state.certainty {
        Certainty::Confirmed => false,
        Certainty::Unknown => true,
        Certainty::Partial => {
            redo_pending
                || matches!(
                    state.scope,
                    Scope::LocalSystem | Scope::External | Scope::Unknown
                )
        }
    }
}

/// A compact description for checkpoints, prompts and the UI.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationSummary {
    pub id: String,
    pub agent: String,
    pub kind: OperationKind,
    pub subject: String,
    pub lifecycle: Lifecycle,
    pub authorization: Authorization,
    pub certainty: Certainty,
    pub scope: Scope,
    pub evidence: Vec<String>,
    pub notes: Vec<String>,
    /// The subtask it ran in, if known.
    #[serde(default)]
    pub subtask: Option<String>,
    /// That subtask is not complete, so the next agent will redo it.
    #[serde(default)]
    pub redo_pending: bool,
    pub needs_decision: bool,
}

impl OperationSummary {
    pub fn new(
        id: &str,
        agent: &str,
        observation: &OperationObservation,
        state: &OperationState,
        subtask: Option<&str>,
        redo_pending: bool,
    ) -> Self {
        Self {
            id: id.into(),
            agent: agent.into(),
            kind: observation.kind,
            subject: observation.subject.clone(),
            lifecycle: state.lifecycle,
            authorization: state.authorization,
            certainty: state.certainty,
            scope: state.scope,
            evidence: state.scope_evidence.clone(),
            notes: state.notes.clone(),
            subtask: subtask.map(str::to_owned),
            redo_pending,
            needs_decision: needs_resolution(state, redo_pending),
        }
    }

    pub fn certainty_label(&self) -> &'static str {
        match self.certainty {
            Certainty::Confirmed => "confirmed",
            Certainty::Partial => "partial (it failed or was cancelled after starting)",
            Certainty::Unknown => "unknown (no completion was reported)",
        }
    }

    /// Multi-line explanation for the user.
    pub fn explain(&self) -> String {
        let mut out = format!(
            "{} by {}: {:?}, outcome {:?}, scope {:?}",
            self.subject, self.agent, self.lifecycle, self.certainty, self.scope
        );
        for line in self.evidence.iter().chain(self.notes.iter()) {
            out.push_str("\n- ");
            out.push_str(line);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: &str = "/work/app";

    fn sandboxed(command: &str) -> OperationObservation {
        OperationObservation {
            session: Some("thread".into()),
            item: Some("item".into()),
            kind: OperationKind::Command,
            subject: command.into(),
            cwd: Some(ROOT.into()),
            sandbox: Some(SandboxEvidence {
                policy: "workspaceWrite".into(),
                network_access: Some(false),
                writable_roots: vec![ROOT.into()],
            }),
            hints: vec![],
            paths: vec![],
        }
    }

    fn finished(status: FinishStatus, code: Option<i32>) -> OperationEvent {
        OperationEvent::Finished {
            status,
            exit_code: code,
        }
    }

    #[test]
    fn completed_operation_is_confirmed_and_not_gated() {
        let s = derive(
            &sandboxed("npm test"),
            ROOT,
            &[
                OperationEvent::Started,
                finished(FinishStatus::Completed, Some(0)),
            ],
        );
        assert_eq!(
            (s.lifecycle, s.certainty, s.scope),
            (Lifecycle::Completed, Certainty::Confirmed, Scope::Workspace)
        );
        assert!(!needs_resolution(&s, false));
    }

    #[test]
    fn duplicate_completions_are_ignored_and_conflicts_make_it_unknown() {
        let s = derive(
            &sandboxed("npm test"),
            ROOT,
            &[
                OperationEvent::Started,
                finished(FinishStatus::Completed, Some(0)),
                finished(FinishStatus::Completed, Some(0)),
            ],
        );
        assert_eq!(s.certainty, Certainty::Confirmed);
        assert!(s.notes.iter().any(|n| n.contains("duplicate")));
        let c = derive(
            &sandboxed("npm test"),
            ROOT,
            &[
                OperationEvent::Started,
                finished(FinishStatus::Completed, Some(0)),
                finished(FinishStatus::Failed, Some(1)),
            ],
        );
        assert_eq!(c.certainty, Certainty::Unknown);
        assert!(needs_resolution(&c, false));
    }

    #[test]
    fn missing_start_and_missing_completion_are_handled() {
        let no_start = derive(
            &sandboxed("ls"),
            ROOT,
            &[finished(FinishStatus::Completed, Some(0))],
        );
        assert_eq!(no_start.lifecycle, Lifecycle::Completed);
        assert!(no_start.notes.iter().any(|n| n.contains("never reported")));
        let no_end = derive(&sandboxed("ls"), ROOT, &[OperationEvent::Started]);
        assert_eq!(
            (no_end.lifecycle, no_end.certainty),
            (Lifecycle::Started, Certainty::Unknown)
        );
        let late = derive(
            &sandboxed("ls"),
            ROOT,
            &[
                finished(FinishStatus::Completed, Some(0)),
                OperationEvent::Started,
            ],
        );
        assert_eq!(late.lifecycle, Lifecycle::Completed);
        assert!(late
            .notes
            .iter()
            .any(|n| n.contains("after the operation had ended")));
    }

    #[test]
    fn interrupted_local_action_is_gated_even_inside_the_workspace() {
        // A local migration is workspace-scoped but not idempotent: an
        // unknown outcome must be reviewed.
        let s = derive(
            &sandboxed("sqlite3 app.db < migrations/001_add_orders.sql"),
            ROOT,
            &[
                OperationEvent::Started,
                OperationEvent::Interrupted {
                    reason: "run ended".into(),
                },
            ],
        );
        assert_eq!(
            (s.scope, s.certainty),
            (Scope::Workspace, Certainty::Unknown)
        );
        assert!(needs_resolution(&s, false));
    }

    #[test]
    fn failed_or_cancelled_external_action_may_have_had_effects() {
        let failed = derive(
            &sandboxed("curl -X POST https://api.example.invalid/orders"),
            ROOT,
            &[
                OperationEvent::Started,
                finished(FinishStatus::Completed, Some(22)),
            ],
        );
        assert_eq!(
            (failed.lifecycle, failed.certainty, failed.scope),
            (Lifecycle::Failed, Certainty::Partial, Scope::External)
        );
        assert!(needs_resolution(&failed, false));
        let cancelled = derive(
            &sandboxed("./scripts/sync.sh"),
            ROOT,
            &[
                OperationEvent::Started,
                finished(FinishStatus::Cancelled, None),
            ],
        );
        assert_eq!(cancelled.certainty, Certainty::Partial);
        // A failed workspace-only command is listed, not gated: its file
        // effects are captured by the checkpoint diff.
        let tests = derive(
            &sandboxed("npm test"),
            ROOT,
            &[
                OperationEvent::Started,
                finished(FinishStatus::Completed, Some(1)),
            ],
        );
        assert_eq!(tests.certainty, Certainty::Partial);
        assert!(!needs_resolution(&tests, false));
    }

    #[test]
    fn compound_and_wrapped_commands_raise_risk_from_any_part() {
        for cmd in [
            "npm test && git push origin main",
            "/bin/zsh -lc \"cd web && npm publish\"",
            "make build; make deploy",
            "echo ok | ssh deploy@host 'restart'",
            "FOO=1 terraform apply -auto-approve",
        ] {
            let (scope, _) = classify_scope(&sandboxed(cmd), ROOT, false);
            assert_eq!(scope, Scope::External, "{cmd}");
        }
        let (scope, _) = classify_scope(&sandboxed("brew install jq"), ROOT, false);
        assert_eq!(scope, Scope::LocalSystem);
    }

    #[test]
    fn patterns_never_establish_safety_and_missing_evidence_stays_unknown() {
        // An unrecognised script inside a sandbox keeps the sandbox's scope;
        // it is never marked safe.
        let (scope, _) = classify_scope(&sandboxed("./deploy.sh"), ROOT, false);
        assert_eq!(scope, Scope::Workspace);
        let mut no_sandbox = sandboxed("ls");
        no_sandbox.sandbox = None;
        assert_eq!(classify_scope(&no_sandbox, ROOT, false).0, Scope::Unknown);
        let mut network = sandboxed("ls");
        network.sandbox = Some(SandboxEvidence {
            policy: "workspaceWrite".into(),
            network_access: Some(true),
            writable_roots: vec![],
        });
        assert_eq!(classify_scope(&network, ROOT, false).0, Scope::Unknown);
        let mut extra_root = sandboxed("ls");
        extra_root.sandbox = Some(SandboxEvidence {
            policy: "workspaceWrite".into(),
            network_access: Some(false),
            writable_roots: vec![ROOT.into(), "/Users/me/.ssh".into()],
        });
        assert_eq!(classify_scope(&extra_root, ROOT, false).0, Scope::Unknown);
        // Escalated (approved) operations are treated as external.
        assert_eq!(
            classify_scope(&sandboxed("ls"), ROOT, true).0,
            Scope::External
        );
        // A provider hint does not change anything.
        let mut hinted = sandboxed("cat a.txt");
        hinted.hints = vec!["provider parsed this as: read".into()];
        assert_eq!(classify_scope(&hinted, ROOT, false).0, Scope::Workspace);
    }

    #[test]
    fn denied_before_running_is_confirmed_not_run() {
        let s = derive(
            &sandboxed("git push"),
            ROOT,
            &[
                OperationEvent::Requested,
                OperationEvent::AuthorizationDecided {
                    decision: Decision::Deny,
                },
            ],
        );
        assert_eq!(
            (s.lifecycle, s.certainty, s.authorization),
            (
                Lifecycle::Declined,
                Certainty::Confirmed,
                Authorization::Denied
            )
        );
        assert!(!needs_resolution(&s, false));
    }

    #[test]
    fn a_resolution_only_clears_this_operation() {
        let mut s = derive(
            &sandboxed("git push"),
            ROOT,
            &[
                OperationEvent::Started,
                OperationEvent::Interrupted { reason: "x".into() },
            ],
        );
        assert!(needs_resolution(&s, false));
        s.resolution = Some(Decision::Approve);
        assert!(!needs_resolution(&s, false));
        s.resolution = Some(Decision::Deny);
        assert!(
            needs_resolution(&s, false),
            "a refusal keeps the task waiting"
        );
    }

    #[test]
    fn a_failed_workspace_command_is_reviewed_only_if_it_may_be_replayed() {
        // A local append that failed part-way: confined to the project, but
        // repeating it would duplicate data.
        let s = derive(
            &sandboxed("./scripts/append_rows.sh >> data/rows.csv"),
            ROOT,
            &[
                OperationEvent::Started,
                finished(FinishStatus::Completed, Some(1)),
            ],
        );
        assert_eq!(
            (s.scope, s.certainty),
            (Scope::Workspace, Certainty::Partial)
        );
        assert!(
            needs_resolution(&s, true),
            "its subtask will be redone: replay must not be silent"
        );
        assert!(
            !needs_resolution(&s, false),
            "an ordinary failure the agent saw and handled"
        );
    }

    #[test]
    fn a_late_completion_never_erases_uncertainty() {
        let s = derive(
            &sandboxed("git push"),
            ROOT,
            &[
                OperationEvent::Started,
                OperationEvent::Interrupted {
                    reason: "run ended".into(),
                },
                finished(FinishStatus::Completed, Some(0)),
            ],
        );
        assert_eq!(
            (s.lifecycle, s.certainty),
            (Lifecycle::Interrupted, Certainty::Unknown)
        );
        assert!(s
            .notes
            .iter()
            .any(|n| n.contains("after Continuum had closed it")));
        // An interruption after a real completion changes nothing.
        let done = derive(
            &sandboxed("ls"),
            ROOT,
            &[
                finished(FinishStatus::Completed, Some(0)),
                OperationEvent::Interrupted { reason: "x".into() },
            ],
        );
        assert_eq!(done.certainty, Certainty::Confirmed);
    }

    #[test]
    fn new_evidence_invalidates_a_review() {
        let base = vec![
            OperationEvent::Started,
            OperationEvent::Interrupted {
                reason: "run ended".into(),
            },
            OperationEvent::Resolved {
                decision: Decision::Approve,
            },
        ];
        let s = derive(&sandboxed("git push"), ROOT, &base);
        assert_eq!(s.resolution, Some(Decision::Approve));
        // A duplicate start carries no new information.
        let mut dup = base.clone();
        dup.push(OperationEvent::Started);
        assert_eq!(
            derive(&sandboxed("git push"), ROOT, &dup).resolution,
            Some(Decision::Approve)
        );
        // A late completion is new information.
        let mut late = base.clone();
        late.push(finished(FinishStatus::Completed, Some(0)));
        let l = derive(&sandboxed("git push"), ROOT, &late);
        assert_eq!(l.resolution, None);
        assert!(needs_resolution(&l, false));
        // So is a materially different report about the same item.
        let mut other = sandboxed("git push --force");
        other.sandbox = None;
        let mut changed = base;
        changed.push(OperationEvent::ObservationChanged {
            observation: Box::new(other),
        });
        let c = derive(&sandboxed("git push"), ROOT, &changed);
        assert_eq!(c.resolution, None);
        assert!(c.notes.iter().any(|n| n.contains("different details")));
    }

    #[test]
    fn material_differences_ignore_missing_fields() {
        let a = sandboxed("npm test");
        let mut b = a.clone();
        b.cwd = None;
        b.sandbox = None;
        assert!(!a.materially_differs(&b));
        b.subject = "npm publish".into();
        assert!(a.materially_differs(&b));
        let mut c = a.clone();
        c.cwd = Some("/elsewhere".into());
        assert!(a.materially_differs(&c));
    }

    #[test]
    fn a_changed_sandbox_report_makes_scope_unknown() {
        let mut wider = sandboxed("ls");
        wider.sandbox = Some(SandboxEvidence {
            policy: "dangerFullAccess".into(),
            network_access: None,
            writable_roots: vec![],
        });
        let s = derive(
            &sandboxed("ls"),
            ROOT,
            &[
                OperationEvent::Started,
                OperationEvent::ObservationChanged {
                    observation: Box::new(wider),
                },
            ],
        );
        assert_eq!(s.scope, Scope::Unknown);
    }
}
