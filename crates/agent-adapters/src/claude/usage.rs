//! Claude plan usage, from Claude Code itself.
//!
//! Two sources, both produced by the user's own Claude Code CLI (no
//! credentials are read):
//!
//! - `claude -p /usage` prints the plan's current-session and weekly usage.
//!   Verified with Claude Code 2.1.341 on a Pro plan (2026-12-12): it runs
//!   locally with **zero model turns, zero tokens and zero cost**, so the app
//!   can refresh it any time.
//! - Every model call streams a `rate_limit_event` whose `unifiedWindows`
//!   carry exact utilization and reset times; runs report it as they go.

use continuum_core::{Millis, Provenance, TelemetrySource, UsageWindowReading};
use serde_json::Value;

/// Flags for the usage check: no tools, settings, MCP servers or session.
pub const USAGE_ARGS: &[&str] = &[
    "-p",
    "/usage",
    "--output-format",
    "json",
    "--no-session-persistence",
    "--tools",
    "",
    "--setting-sources",
    "",
    "--strict-mcp-config",
    "--mcp-config",
    r#"{"mcpServers":{}}"#,
];

fn reading(
    window: &str,
    percent: f64,
    resets_at: Option<Millis>,
    now: Millis,
) -> UsageWindowReading {
    UsageWindowReading {
        window: window.to_owned(),
        used_percent: Some(percent.clamp(0.0, 100.0)),
        window_minutes: match window {
            "five_hour" => Some(300),
            "weekly" => Some(7 * 24 * 60),
            _ => None,
        },
        resets_at,
        provenance: Provenance::Confirmed,
        source: TelemetrySource::Provider,
        observed_at: now,
    }
}

/// The number before "% used" on a line, if any.
fn percent_used(line: &str) -> Option<f64> {
    let at = line.find("% used")?;
    let digits: String = line[..at]
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    digits.parse().ok()
}

/// Parses the text `/usage` prints. Lines look like
/// `Current session: 54% used · 58m of 5h · resets …` and
/// `Current week (all models): 53% used · …`.
pub fn parse_usage_text(text: &str, now: Millis) -> Vec<UsageWindowReading> {
    let mut out = Vec::new();
    for line in text.lines().map(str::trim) {
        let lower = line.to_lowercase();
        let window = if lower.starts_with("current session") {
            "five_hour".to_owned()
        } else if lower.starts_with("current week (all models)")
            || lower.starts_with("current week:")
        {
            "weekly".to_owned()
        } else if let Some(rest) = lower.strip_prefix("current week (") {
            // Model-specific weekly limits, e.g. "Current week (Opus): 12% used".
            let model: String = rest.chars().take_while(|c| *c != ')').collect();
            format!("weekly_{}", model.trim().replace(' ', "_"))
        } else {
            continue;
        };
        if let Some(p) = percent_used(line) {
            if !out.iter().any(|r: &UsageWindowReading| r.window == window) {
                out.push(reading(&window, p, None, now));
            }
        }
    }
    out
}

/// Parses a stream-json `rate_limit_event` (`unifiedWindows` with
/// utilization 0–1 and `resetsAt` in seconds).
pub fn parse_rate_limit_event(event: &Value, now: Millis) -> Vec<UsageWindowReading> {
    let Some(windows) = event
        .pointer("/rate_limit_info/unifiedWindows")
        .and_then(Value::as_object)
    else {
        return Vec::new();
    };
    windows
        .iter()
        .filter_map(|(name, w)| {
            let utilization = w.get("utilization")?.as_f64()?;
            let window = match name.as_str() {
                "five_hour" => "five_hour".to_owned(),
                "seven_day" => "weekly".to_owned(),
                other => other.to_owned(),
            };
            let resets_at = w.get("resetsAt").and_then(Value::as_i64).map(|s| s * 1000);
            Some(reading(&window, utilization * 100.0, resets_at, now))
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const SAMPLE: &str = "You are currently using your subscription to power your Claude Code usage\n\n\
        Current session: 54% used · 58m of 5h · resets Dec 12 at 11:40pm (Asia/Calcutta)\n\
        Current week (all models): 53% used · day 7 of 7 · resets Dec 13 at 3:30pm (Asia/Calcutta)\n\
        Current week (Opus): 7.5% used · resets Dec 13\n\n\
        What's contributing to your usage?\n  100%  Start fresh when you switch tasks";

    #[test]
    fn usage_text_gives_session_weekly_and_model_windows() {
        let r = parse_usage_text(SAMPLE, 5);
        assert_eq!(r.len(), 3);
        assert_eq!(r[0].window, "five_hour");
        assert_eq!(r[0].used_percent, Some(54.0));
        assert_eq!(r[1].window, "weekly");
        assert_eq!(r[1].used_percent, Some(53.0));
        assert_eq!(r[2].window, "weekly_opus");
        assert_eq!(r[2].used_percent, Some(7.5));
        assert!(r.iter().all(|x| x.provenance == Provenance::Confirmed));
        // The "contributing" lines with percentages are not usage windows.
        assert!(parse_usage_text("  100%  Start fresh", 0).is_empty());
        assert!(parse_usage_text("Please run /login", 0).is_empty());
    }

    #[test]
    fn rate_limit_events_give_exact_utilization_and_resets() {
        let event = serde_json::json!({"type":"rate_limit_event","rate_limit_info":{"status":"allowed",
            "unifiedWindows":{"five_hour":{"utilization":0.21,"resetsAt":1797081000,"status":"allowed"},
                              "seven_day":{"utilization":0.45,"resetsAt":1797156000,"status":"allowed"}}}});
        let mut r = parse_rate_limit_event(&event, 1);
        r.sort_by(|a, b| a.window.cmp(&b.window));
        assert_eq!(r[0].window, "five_hour");
        assert!((r[0].used_percent.unwrap() - 21.0).abs() < 1e-9);
        assert_eq!(r[0].resets_at, Some(1_797_081_000_000));
        assert_eq!(r[1].window, "weekly");
        assert!((r[1].used_percent.unwrap() - 45.0).abs() < 1e-9);
    }
}
