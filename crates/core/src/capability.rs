//! Provider capability matrix, billing assurance and project security
//! requirements.
//!
//! Three separate questions, kept separate on purpose:
//!
//! 1. **What can this provider do, and how do we know?**
//!    ([`ProviderCapabilities`], static and declared by the adapter, with the
//!    evidence level in [`Verification`].)
//! 2. **Is the user signed in, and how would work be billed?**
//!    ([`Assurance`], probed at runtime through supported provider
//!    interfaces, never by reading credentials.)
//! 3. **What does this project require?** ([`SecurityRequirements`])
//!
//! [`evaluate`] combines them into an [`Eligibility`]. An agent that does not
//! meet the project's requirements is not selected, and a handoff may never
//! move work to an agent with weaker guarantees unless the project allows it
//! ([`weakenings`]).
//!
//! Being signed in is **not** the same as being permitted to integrate:
//! [`IntegrationStatus`] records whether driving this provider from a
//! third-party app is confirmed to be allowed.

use serde::{Deserialize, Serialize};

/// How the capability claims were established.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verification {
    /// Exercised against the real provider.
    Live,
    /// Taken from official documentation only.
    Documented,
    /// A test or demo agent.
    Simulated,
}

/// Whether driving this provider from Continuum is confirmed to be allowed
/// by the provider's terms.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum IntegrationStatus {
    Permitted { basis: String },
    Unconfirmed { reason: String },
    Prohibited { reason: String },
}

/// How the user is signed in, as reported by the provider's own tooling.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AuthMethod {
    Subscription { plan: Option<String> },
    ApiKey,
    CloudProvider { name: String },
    Other { name: String },
    NotSignedIn,
    Unknown,
}

/// Whether work could incur charges beyond the subscription (overage,
/// prepaid credits, extra usage).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OverageRisk {
    /// The provider reports nothing that would allow extra charges.
    NotDetected,
    Possible {
        reason: String,
    },
    Unknown {
        reason: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BillingAssurance {
    /// Signed in with a subscription, confirmed through a supported interface.
    SubscriptionVerified { how: String, overage: OverageRisk },
    /// Work would be billed per use (API key, cloud provider, …).
    PaidUsage { reason: String },
    /// Could not be established. Treated as unsafe.
    Unverified { reason: String },
    /// A simulated agent: no provider, no billing.
    NotApplicable,
}

/// Runtime facts about one agent, from supported provider interfaces.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assurance {
    pub auth: AuthMethod,
    pub billing: BillingAssurance,
    /// Facts worth showing the user (never credentials).
    pub notes: Vec<String>,
}

impl Assurance {
    pub fn simulated() -> Self {
        Self {
            auth: AuthMethod::Other {
                name: "simulated".into(),
            },
            billing: BillingAssurance::NotApplicable,
            notes: vec!["simulated agent".into()],
        }
    }

    pub fn unverified(reason: impl Into<String>) -> Self {
        let reason = reason.into();
        Self {
            auth: AuthMethod::Unknown,
            billing: BillingAssurance::Unverified {
                reason: reason.clone(),
            },
            notes: vec![reason],
        }
    }
}

/// What stops the agent writing outside the project folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WriteConfinement {
    /// Enforced by the operating system (e.g. Codex `workspace-write`).
    OsSandbox,
    /// Enforced by the agent's own permission system (not by the OS).
    PermissionSystem,
    /// In-process agent writing only through Continuum's fenced writer.
    InProcessFenced,
    None,
}

impl WriteConfinement {
    pub fn rank(self) -> u8 {
        match self {
            WriteConfinement::OsSandbox => 3,
            WriteConfinement::PermissionSystem | WriteConfinement::InProcessFenced => 2,
            WriteConfinement::None => 0,
        }
    }
}

/// What happens to actions outside the confinement (network, writes
/// elsewhere, unlisted commands).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EscalationHandling {
    /// Sent to Continuum, which asks the user.
    RoutedToUser,
    /// Refused by the agent without asking.
    Denied,
    /// Allowed by the agent without asking.
    AutoApproved,
}

impl EscalationHandling {
    pub fn rank(self) -> u8 {
        match self {
            EscalationHandling::RoutedToUser | EscalationHandling::Denied => 2,
            EscalationHandling::AutoApproved => 0,
        }
    }
}

/// Edits and deletions inside the project folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceChanges {
    AutoApproved,
    RoutedToUser,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Interruption {
    /// A protocol call stops the current unit (e.g. `turn/interrupt`).
    Protocol,
    /// Only OS signals.
    Signal,
    /// The agent checks for stop requests at its own boundaries.
    Cooperative,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionMode {
    /// One long-lived session with many turns (Codex app-server thread).
    PersistentSession,
    /// One process per unit of work, resumed by session id (`claude -p --resume`).
    ResumableInvocations,
    InProcess,
}

/// What a provider can do, declared by its adapter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderCapabilities {
    pub integration: IntegrationStatus,
    /// How sign-in and billing can be checked without reading credentials.
    pub auth_check: String,
    pub quota_telemetry: crate::quota::TelemetryCapability,
    pub streaming: bool,
    pub interruption: Interruption,
    /// Can stop at a safe boundary on request.
    pub graceful_stop: bool,
    pub write_confinement: WriteConfinement,
    pub escalations: EscalationHandling,
    pub workspace_changes: WorkspaceChanges,
    pub execution_modes: Vec<ExecutionMode>,
    pub verification: Verification,
}

impl ProviderCapabilities {
    /// Capabilities of an in-process simulated agent.
    pub fn simulated() -> Self {
        Self {
            integration: IntegrationStatus::Permitted {
                basis: "simulated in-process agent".into(),
            },
            auth_check: "none (simulated)".into(),
            quota_telemetry: crate::quota::TelemetryCapability::Percentages,
            streaming: true,
            interruption: Interruption::Cooperative,
            graceful_stop: true,
            write_confinement: WriteConfinement::InProcessFenced,
            escalations: EscalationHandling::RoutedToUser,
            workspace_changes: WorkspaceChanges::AutoApproved,
            execution_modes: vec![ExecutionMode::InProcess],
            verification: Verification::Simulated,
        }
    }
}

/// What a project demands of any agent that works on it. Stored in the
/// project's settings under `security`; defaults are the safe choice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SecurityRequirements {
    /// Only agents whose sign-in is a verified subscription.
    pub subscription_billing_only: bool,
    /// Refuse agents whose provider reports possible extra charges.
    pub refuse_possible_overage: bool,
    /// Only providers confirmed to permit this kind of integration.
    pub permitted_integrations_only: bool,
    /// Minimum write confinement (by rank).
    pub min_write_confinement: WriteConfinement,
    /// Agents that auto-approve escalations are refused.
    pub escalations_must_be_controlled: bool,
    /// Edits inside the project may happen without asking.
    pub allow_auto_workspace_changes: bool,
    /// A handoff may move work to an agent with weaker guarantees.
    pub allow_weaker_handoff: bool,
}

impl Default for SecurityRequirements {
    fn default() -> Self {
        Self {
            subscription_billing_only: true,
            refuse_possible_overage: false,
            permitted_integrations_only: true,
            min_write_confinement: WriteConfinement::PermissionSystem,
            escalations_must_be_controlled: true,
            allow_auto_workspace_changes: true,
            allow_weaker_handoff: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Eligibility {
    /// Why the agent may not be used. Empty means eligible.
    pub blockers: Vec<String>,
    /// Allowed, but the user should know.
    pub warnings: Vec<String>,
}

impl Eligibility {
    pub fn is_eligible(&self) -> bool {
        self.blockers.is_empty()
    }
}

/// Checks one agent against the project's requirements.
pub fn evaluate(
    caps: &ProviderCapabilities,
    assurance: &Assurance,
    req: &SecurityRequirements,
) -> Eligibility {
    let mut e = Eligibility::default();

    match &caps.integration {
        IntegrationStatus::Permitted { .. } => {}
        IntegrationStatus::Unconfirmed { reason } => {
            if req.permitted_integrations_only {
                e.blockers
                    .push(format!("integration not confirmed as permitted: {reason}"));
            } else {
                e.warnings
                    .push(format!("integration not confirmed as permitted: {reason}"));
            }
        }
        IntegrationStatus::Prohibited { reason } => {
            e.blockers
                .push(format!("integration not permitted: {reason}"));
        }
    }

    if assurance.auth == AuthMethod::NotSignedIn {
        e.blockers.push("not signed in".into());
    }

    match &assurance.billing {
        BillingAssurance::SubscriptionVerified { overage, .. } => match overage {
            OverageRisk::NotDetected => {}
            OverageRisk::Possible { reason } => {
                if req.refuse_possible_overage {
                    e.blockers.push(format!("possible extra charges: {reason}"));
                } else {
                    e.warnings.push(format!("possible extra charges: {reason}"));
                }
            }
            OverageRisk::Unknown { reason } => {
                if req.refuse_possible_overage {
                    e.blockers
                        .push(format!("extra charges can't be ruled out: {reason}"));
                } else {
                    e.warnings
                        .push(format!("extra charges can't be ruled out: {reason}"));
                }
            }
        },
        BillingAssurance::PaidUsage { reason } => {
            if req.subscription_billing_only {
                e.blockers
                    .push(format!("would be billed per use: {reason}"));
            } else {
                e.warnings.push(format!("billed per use: {reason}"));
            }
        }
        BillingAssurance::Unverified { reason } => {
            if req.subscription_billing_only {
                e.blockers
                    .push(format!("billing could not be verified: {reason}"));
            } else {
                e.warnings
                    .push(format!("billing could not be verified: {reason}"));
            }
        }
        BillingAssurance::NotApplicable => {
            if caps.verification != Verification::Simulated {
                e.blockers
                    .push("billing not established for a real provider".into());
            }
        }
    }

    if caps.write_confinement.rank() < req.min_write_confinement.rank() {
        e.blockers.push(format!(
            "writes are not confined enough ({:?}; project requires {:?})",
            caps.write_confinement, req.min_write_confinement
        ));
    }
    if req.escalations_must_be_controlled && caps.escalations == EscalationHandling::AutoApproved {
        e.blockers
            .push("approves risky actions without asking".into());
    }
    if !req.allow_auto_workspace_changes && caps.workspace_changes == WorkspaceChanges::AutoApproved
    {
        e.blockers
            .push("changes project files without asking, which this project doesn't allow".into());
    }
    e
}

fn billing_rank(b: &BillingAssurance) -> u8 {
    match b {
        BillingAssurance::NotApplicable => 3,
        BillingAssurance::SubscriptionVerified {
            overage: OverageRisk::NotDetected,
            ..
        } => 3,
        BillingAssurance::SubscriptionVerified { .. } => 2,
        BillingAssurance::Unverified { .. } | BillingAssurance::PaidUsage { .. } => 0,
    }
}

/// Ways in which handing work from `outgoing` to `incoming` would weaken
/// the guarantees the user had. Empty means no weakening.
pub fn weakenings(
    outgoing: (&ProviderCapabilities, &Assurance),
    incoming: (&ProviderCapabilities, &Assurance),
) -> Vec<String> {
    let (oc, oa) = outgoing;
    let (ic, ia) = incoming;
    let mut out = Vec::new();
    if ic.write_confinement.rank() < oc.write_confinement.rank() {
        out.push(format!(
            "weaker write confinement ({:?} instead of {:?})",
            ic.write_confinement, oc.write_confinement
        ));
    }
    if ic.escalations.rank() < oc.escalations.rank() {
        out.push("risky actions would no longer be controlled".into());
    }
    if oc.workspace_changes == WorkspaceChanges::RoutedToUser
        && ic.workspace_changes == WorkspaceChanges::AutoApproved
    {
        out.push("project edits would no longer be approved by you".into());
    }
    if billing_rank(&ia.billing) < billing_rank(&oa.billing) {
        out.push("weaker billing assurance".into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quota::TelemetryCapability;

    fn codex_like() -> ProviderCapabilities {
        ProviderCapabilities {
            integration: IntegrationStatus::Permitted {
                basis: "test".into(),
            },
            auth_check: "account/read".into(),
            quota_telemetry: TelemetryCapability::Percentages,
            streaming: true,
            interruption: Interruption::Protocol,
            graceful_stop: true,
            write_confinement: WriteConfinement::OsSandbox,
            escalations: EscalationHandling::RoutedToUser,
            workspace_changes: WorkspaceChanges::AutoApproved,
            execution_modes: vec![ExecutionMode::PersistentSession],
            verification: Verification::Live,
        }
    }

    fn subscription(overage: OverageRisk) -> Assurance {
        Assurance {
            auth: AuthMethod::Subscription { plan: None },
            billing: BillingAssurance::SubscriptionVerified {
                how: "test".into(),
                overage,
            },
            notes: vec![],
        }
    }

    #[test]
    fn verified_subscription_agent_is_eligible_by_default() {
        let e = evaluate(
            &codex_like(),
            &subscription(OverageRisk::NotDetected),
            &SecurityRequirements::default(),
        );
        assert!(e.is_eligible(), "{e:?}");
        assert!(e.warnings.is_empty());
    }

    #[test]
    fn signed_in_is_not_the_same_as_permitted() {
        let mut caps = codex_like();
        caps.integration = IntegrationStatus::Unconfirmed {
            reason: "awaiting confirmation".into(),
        };
        let e = evaluate(
            &caps,
            &subscription(OverageRisk::NotDetected),
            &SecurityRequirements::default(),
        );
        assert!(!e.is_eligible());
        assert!(e.blockers[0].contains("not confirmed"));
    }

    #[test]
    fn paid_or_unverified_billing_is_refused_and_overage_is_a_warning() {
        let req = SecurityRequirements::default();
        let paid = Assurance {
            auth: AuthMethod::ApiKey,
            billing: BillingAssurance::PaidUsage {
                reason: "API key".into(),
            },
            notes: vec![],
        };
        assert!(!evaluate(&codex_like(), &paid, &req).is_eligible());
        assert!(!evaluate(&codex_like(), &Assurance::unverified("no check"), &req).is_eligible());

        let possible = subscription(OverageRisk::Possible {
            reason: "credits".into(),
        });
        let e = evaluate(&codex_like(), &possible, &req);
        assert!(e.is_eligible());
        assert_eq!(e.warnings.len(), 1);
        let strict = SecurityRequirements {
            refuse_possible_overage: true,
            ..req
        };
        assert!(!evaluate(&codex_like(), &possible, &strict).is_eligible());
    }

    #[test]
    fn real_provider_cannot_claim_not_applicable_billing() {
        let e = evaluate(
            &codex_like(),
            &Assurance::simulated(),
            &SecurityRequirements::default(),
        );
        assert!(!e.is_eligible());
        let e = evaluate(
            &ProviderCapabilities::simulated(),
            &Assurance::simulated(),
            &SecurityRequirements::default(),
        );
        assert!(e.is_eligible());
    }

    #[test]
    fn auto_approved_escalations_and_unconfined_writes_are_refused() {
        let mut caps = codex_like();
        caps.escalations = EscalationHandling::AutoApproved;
        caps.write_confinement = WriteConfinement::None;
        let e = evaluate(
            &caps,
            &subscription(OverageRisk::NotDetected),
            &SecurityRequirements::default(),
        );
        assert_eq!(e.blockers.len(), 2);
    }

    #[test]
    fn detects_weaker_handoffs() {
        let codex = codex_like();
        let mut claude = codex_like();
        claude.write_confinement = WriteConfinement::PermissionSystem;
        claude.escalations = EscalationHandling::Denied;
        let strong = subscription(OverageRisk::NotDetected);
        let unknown = subscription(OverageRisk::Unknown { reason: "?".into() });
        let w = weakenings((&codex, &strong), (&claude, &unknown));
        assert_eq!(w.len(), 2, "{w:?}");
        assert!(weakenings((&claude, &unknown), (&codex, &strong)).is_empty());
    }

    #[test]
    fn requirements_deserialize_with_safe_defaults() {
        let req: SecurityRequirements = serde_json::from_str("{}").expect("json");
        assert_eq!(req, SecurityRequirements::default());
        let req: SecurityRequirements =
            serde_json::from_str(r#"{"allow_weaker_handoff":true}"#).expect("json");
        assert!(req.allow_weaker_handoff && req.subscription_billing_only);
    }
}
