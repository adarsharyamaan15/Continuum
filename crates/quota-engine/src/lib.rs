//! Quota intelligence.
//!
//! Rules:
//! 1. Only *confirmed* telemetry can trigger a proactive handoff by default.
//!    A confirmed percentage at or above the threshold (85% by default), or a
//!    confirmed provider warning event, counts.
//! 2. *Estimated* readings are recorded and shown, but do not trigger unless
//!    explicitly enabled.
//! 3. *Unavailable* telemetry yields [`QuotaAssessment::Unknown`]. We never
//!    synthesize a percentage. Such agents are handled reactively, when a
//!    confirmed limit event arrives.
//! 4. An agent that hit a limit is ineligible until its reset time. If the
//!    provider gave no reset time, a configurable cooldown applies. That
//!    cooldown is a scheduling policy, not a claim about the provider.
//! 5. Multiple windows (e.g. 5-hour and weekly) are tracked independently;
//!    the most constrained one wins.

use continuum_core::{
    AgentId, Millis, Provenance, QuotaSignal, TelemetrySource, UsageWindowReading,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QuotaConfig {
    pub warn_threshold_percent: f64,
    pub allow_estimated_triggers: bool,
    /// How long an agent stays ineligible after a limit event that carried no
    /// reset time.
    pub unknown_reset_cooldown_ms: i64,
}

impl Default for QuotaConfig {
    fn default() -> Self {
        Self {
            warn_threshold_percent: 85.0,
            allow_estimated_triggers: false,
            unknown_reset_cooldown_ms: 60 * 60 * 1000,
        }
    }
}

/// Why an agent is considered close to its limit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TriggerBasis {
    ConfirmedPercentage {
        used_percent: f64,
        threshold_percent: f64,
        source: TelemetrySource,
    },
    ConfirmedWarningEvent {
        source: TelemetrySource,
    },
    EstimatedPercentage {
        used_percent: f64,
        threshold_percent: f64,
    },
}

impl TriggerBasis {
    pub fn describe(&self, window: &str) -> String {
        let mock = |s: &TelemetrySource| {
            if *s == TelemetrySource::Mock {
                " [MOCK telemetry]"
            } else {
                ""
            }
        };
        match self {
            TriggerBasis::ConfirmedPercentage {
                used_percent,
                threshold_percent,
                source,
            } => format!(
                "{window} usage at {used_percent:.0}% (confirmed), threshold {threshold_percent:.0}%{}",
                mock(source)
            ),
            TriggerBasis::ConfirmedWarningEvent { source } => {
                format!("provider warned that the {window} limit is near{}", mock(source))
            }
            TriggerBasis::EstimatedPercentage {
                used_percent,
                threshold_percent,
            } => format!(
                "{window} usage estimated at {used_percent:.0}%, threshold {threshold_percent:.0}% (estimate)"
            ),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum QuotaAssessment {
    /// Confirmed telemetry exists and every window is below threshold.
    Healthy,
    /// No usable telemetry. Not the same as healthy, but not a reason to avoid
    /// the agent either.
    Unknown,
    ApproachingLimit {
        window: String,
        basis: TriggerBasis,
    },
    Exhausted {
        window: Option<String>,
        /// When the agent becomes eligible again.
        eligible_at: Millis,
        /// Whether `eligible_at` came from the provider or from the cooldown
        /// policy.
        reset_time_confirmed: bool,
    },
}

impl QuotaAssessment {
    pub fn is_eligible(&self) -> bool {
        !matches!(
            self,
            QuotaAssessment::Exhausted { .. } | QuotaAssessment::ApproachingLimit { .. }
        )
    }
}

#[derive(Clone, Debug)]
struct Warning {
    resets_at: Option<Millis>,
    source: TelemetrySource,
    observed_at: Millis,
}

#[derive(Clone, Debug)]
struct Exhaustion {
    window: Option<String>,
    resets_at: Option<Millis>,
    observed_at: Millis,
}

#[derive(Clone, Debug, Default)]
struct AgentQuota {
    readings: BTreeMap<String, UsageWindowReading>,
    warnings: BTreeMap<String, Warning>,
    exhausted: Option<Exhaustion>,
    telemetry_unavailable: bool,
}

#[derive(Clone, Debug, Default)]
pub struct QuotaEngine {
    config: QuotaConfig,
    agents: HashMap<AgentId, AgentQuota>,
}

impl QuotaEngine {
    pub fn new(config: QuotaConfig) -> Self {
        Self {
            config,
            agents: HashMap::new(),
        }
    }

    pub fn config(&self) -> &QuotaConfig {
        &self.config
    }

    pub fn observe(&mut self, agent: &AgentId, signal: &QuotaSignal) {
        let threshold = self.config.warn_threshold_percent;
        let state = self.agents.entry(agent.clone()).or_default();
        match signal {
            QuotaSignal::Reading { reading } => {
                let newer_than = |t: Millis| reading.observed_at > t;
                if reading.provenance == Provenance::Confirmed {
                    if let Some(pct) = reading.used_percent {
                        // A fresh confirmed reading below 100% for the window
                        // that was exhausted means the window has reset.
                        let clears_exhaustion = state.exhausted.as_ref().is_some_and(|ex| {
                            pct < 100.0
                                && newer_than(ex.observed_at)
                                && ex.window.as_deref().map_or(true, |w| w == reading.window)
                        });
                        if clears_exhaustion {
                            state.exhausted = None;
                        }
                        let clears_warning = state
                            .warnings
                            .get(&reading.window)
                            .is_some_and(|w| pct < threshold && newer_than(w.observed_at));
                        if clears_warning {
                            state.warnings.remove(&reading.window);
                        }
                    }
                    state.telemetry_unavailable = false;
                }
                state
                    .readings
                    .insert(reading.window.clone(), reading.clone());
            }
            QuotaSignal::Warning {
                window,
                resets_at,
                source,
                observed_at,
            } => {
                state.warnings.insert(
                    window.clone(),
                    Warning {
                        resets_at: *resets_at,
                        source: *source,
                        observed_at: *observed_at,
                    },
                );
            }
            QuotaSignal::LimitReached {
                window,
                resets_at,
                observed_at,
                ..
            } => {
                state.exhausted = Some(Exhaustion {
                    window: window.clone(),
                    resets_at: *resets_at,
                    observed_at: *observed_at,
                });
            }
            QuotaSignal::TelemetryUnavailable { .. } => {
                state.telemetry_unavailable = true;
            }
        }
    }

    pub fn assess(&self, agent: &AgentId, now: Millis) -> QuotaAssessment {
        let Some(state) = self.agents.get(agent) else {
            return QuotaAssessment::Unknown;
        };

        if let Some(ex) = &state.exhausted {
            let (eligible_at, confirmed) = match ex.resets_at {
                Some(t) => (t, true),
                None => (
                    ex.observed_at + self.config.unknown_reset_cooldown_ms,
                    false,
                ),
            };
            if now < eligible_at {
                return QuotaAssessment::Exhausted {
                    window: ex.window.clone(),
                    eligible_at,
                    reset_time_confirmed: confirmed,
                };
            }
        }

        for (window, warning) in &state.warnings {
            let still_relevant = warning.resets_at.map_or(true, |r| now < r);
            if still_relevant {
                return QuotaAssessment::ApproachingLimit {
                    window: window.clone(),
                    basis: TriggerBasis::ConfirmedWarningEvent {
                        source: warning.source,
                    },
                };
            }
        }

        let threshold = self.config.warn_threshold_percent;
        let fresh = |r: &&UsageWindowReading| r.resets_at.map_or(true, |t| now < t);
        let mut worst: Option<(&UsageWindowReading, f64)> = None;
        let mut any_confirmed = false;
        for reading in state.readings.values().filter(fresh) {
            let Some(pct) = reading.used_percent else {
                continue;
            };
            let counts = match reading.provenance {
                Provenance::Confirmed => {
                    any_confirmed = true;
                    true
                }
                Provenance::Estimated => self.config.allow_estimated_triggers,
                Provenance::Unavailable => false,
            };
            if counts && pct >= threshold && worst.map_or(true, |(_, w)| pct > w) {
                worst = Some((reading, pct));
            }
        }
        if let Some((reading, pct)) = worst {
            let basis = match reading.provenance {
                Provenance::Confirmed => TriggerBasis::ConfirmedPercentage {
                    used_percent: pct,
                    threshold_percent: threshold,
                    source: reading.source,
                },
                _ => TriggerBasis::EstimatedPercentage {
                    used_percent: pct,
                    threshold_percent: threshold,
                },
            };
            return QuotaAssessment::ApproachingLimit {
                window: reading.window.clone(),
                basis,
            };
        }

        if any_confirmed {
            QuotaAssessment::Healthy
        } else {
            QuotaAssessment::Unknown
        }
    }

    /// Latest readings for display. Includes provenance so a UI can label them.
    pub fn readings(&self, agent: &AgentId) -> Vec<UsageWindowReading> {
        self.agents
            .get(agent)
            .map(|s| s.readings.values().cloned().collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent() -> AgentId {
        AgentId::new("a")
    }

    fn reading(window: &str, pct: f64, provenance: Provenance, at: Millis) -> QuotaSignal {
        QuotaSignal::Reading {
            reading: UsageWindowReading {
                window: window.into(),
                used_percent: Some(pct),
                window_minutes: Some(300),
                resets_at: Some(at + 1_000_000),
                provenance,
                source: TelemetrySource::Mock,
                observed_at: at,
            },
        }
    }

    #[test]
    fn no_telemetry_is_unknown_not_healthy() {
        let e = QuotaEngine::default();
        assert_eq!(e.assess(&agent(), 0), QuotaAssessment::Unknown);
    }

    #[test]
    fn confirmed_percentage_over_threshold_triggers() {
        let mut e = QuotaEngine::new(QuotaConfig::default());
        e.observe(
            &agent(),
            &reading("five_hour", 50.0, Provenance::Confirmed, 1),
        );
        assert_eq!(e.assess(&agent(), 2), QuotaAssessment::Healthy);
        e.observe(
            &agent(),
            &reading("five_hour", 86.0, Provenance::Confirmed, 3),
        );
        assert!(matches!(
            e.assess(&agent(), 4),
            QuotaAssessment::ApproachingLimit { .. }
        ));
    }

    #[test]
    fn estimated_percentage_does_not_trigger_by_default() {
        let mut e = QuotaEngine::new(QuotaConfig::default());
        e.observe(
            &agent(),
            &reading("five_hour", 95.0, Provenance::Estimated, 1),
        );
        assert_eq!(e.assess(&agent(), 2), QuotaAssessment::Unknown);

        let mut e = QuotaEngine::new(QuotaConfig {
            allow_estimated_triggers: true,
            ..QuotaConfig::default()
        });
        e.observe(
            &agent(),
            &reading("five_hour", 95.0, Provenance::Estimated, 1),
        );
        assert!(matches!(
            e.assess(&agent(), 2),
            QuotaAssessment::ApproachingLimit {
                basis: TriggerBasis::EstimatedPercentage { .. },
                ..
            }
        ));
    }

    #[test]
    fn most_constrained_window_wins() {
        let mut e = QuotaEngine::default();
        e.observe(
            &agent(),
            &reading("five_hour", 20.0, Provenance::Confirmed, 1),
        );
        e.observe(&agent(), &reading("weekly", 91.0, Provenance::Confirmed, 1));
        match e.assess(&agent(), 2) {
            QuotaAssessment::ApproachingLimit { window, .. } => assert_eq!(window, "weekly"),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn limit_reached_until_reset_then_eligible() {
        let mut e = QuotaEngine::default();
        e.observe(
            &agent(),
            &QuotaSignal::LimitReached {
                window: Some("five_hour".into()),
                resets_at: Some(100),
                source: TelemetrySource::Mock,
                observed_at: 10,
            },
        );
        assert!(!e.assess(&agent(), 50).is_eligible());
        assert!(e.assess(&agent(), 100).is_eligible());
    }

    #[test]
    fn limit_without_reset_uses_cooldown_and_says_so() {
        let mut e = QuotaEngine::new(QuotaConfig {
            unknown_reset_cooldown_ms: 1_000,
            ..QuotaConfig::default()
        });
        e.observe(
            &agent(),
            &QuotaSignal::LimitReached {
                window: None,
                resets_at: None,
                source: TelemetrySource::Mock,
                observed_at: 0,
            },
        );
        assert_eq!(
            e.assess(&agent(), 10),
            QuotaAssessment::Exhausted {
                window: None,
                eligible_at: 1_000,
                reset_time_confirmed: false
            }
        );
        assert!(e.assess(&agent(), 1_000).is_eligible());
    }

    #[test]
    fn warning_event_triggers_and_fresh_low_reading_clears_it() {
        let mut e = QuotaEngine::default();
        e.observe(
            &agent(),
            &QuotaSignal::Warning {
                window: "five_hour".into(),
                resets_at: None,
                source: TelemetrySource::Mock,
                observed_at: 5,
            },
        );
        assert!(matches!(
            e.assess(&agent(), 6),
            QuotaAssessment::ApproachingLimit {
                basis: TriggerBasis::ConfirmedWarningEvent { .. },
                ..
            }
        ));
        e.observe(
            &agent(),
            &reading("five_hour", 3.0, Provenance::Confirmed, 7),
        );
        assert_eq!(e.assess(&agent(), 8), QuotaAssessment::Healthy);
    }
}
