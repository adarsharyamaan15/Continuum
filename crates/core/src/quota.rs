//! Quota telemetry types.
//!
//! Continuum never invents usage numbers. Every reading records where it came
//! from (`TelemetrySource`) and how trustworthy it is (`Provenance`). When a
//! provider exposes nothing, the reading is `Unavailable`, not a guess.

use crate::Millis;
use serde::{Deserialize, Serialize};

/// How trustworthy a reading is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provenance {
    /// Reported directly by the provider (e.g. Codex `account/rateLimits`).
    Confirmed,
    /// Derived by Continuum (e.g. token counting). Never triggers handoff by
    /// default.
    Estimated,
    /// The provider exposes no usage information.
    Unavailable,
}

/// Who produced the signal. `Mock` marks simulated data everywhere it is
/// stored or displayed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TelemetrySource {
    Provider,
    Mock,
}

/// What an adapter can tell us about usage, declared up front.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TelemetryCapability {
    /// Percentage readings per usage window.
    Percentages,
    /// Warning / limit events without percentages.
    WarningsOnly,
    /// Nothing until a request is refused.
    Unavailable,
}

/// One usage window, e.g. Codex's 5-hour (`primary`) or weekly (`secondary`)
/// window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UsageWindowReading {
    pub window: String,
    pub used_percent: Option<f64>,
    pub window_minutes: Option<i64>,
    pub resets_at: Option<Millis>,
    pub provenance: Provenance,
    pub source: TelemetrySource,
    pub observed_at: Millis,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum QuotaSignal {
    Reading {
        reading: UsageWindowReading,
    },
    /// A provider-issued warning that a limit is near, without a percentage.
    Warning {
        window: String,
        resets_at: Option<Millis>,
        source: TelemetrySource,
        observed_at: Millis,
    },
    /// A confirmed refusal: the agent cannot continue in this window.
    LimitReached {
        window: Option<String>,
        resets_at: Option<Millis>,
        source: TelemetrySource,
        observed_at: Millis,
    },
    /// The adapter explicitly reports that no telemetry exists.
    TelemetryUnavailable {
        source: TelemetrySource,
        observed_at: Millis,
    },
}

impl QuotaSignal {
    pub fn source(&self) -> TelemetrySource {
        match self {
            QuotaSignal::Reading { reading } => reading.source,
            QuotaSignal::Warning { source, .. }
            | QuotaSignal::LimitReached { source, .. }
            | QuotaSignal::TelemetryUnavailable { source, .. } => *source,
        }
    }
}
