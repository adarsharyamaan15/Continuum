//! Which model each agent runs, at what effort, and the three plans that
//! trade the strength of the result against plan usage.
//!
//! Claude Code's models are its own aliases, described as Claude Code
//! describes them ("Fable for the hardest problems, Opus for complex work,
//! Sonnet for most tasks, Haiku for quick questions"). Codex's models come
//! from its app server's `model/list`, so nothing here names a Codex model
//! that the installed Codex doesn't offer. A pick with no model keeps the
//! agent's own default.

use crate::role::RoleCategory;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const CODEX: &str = "codex";
pub const CLAUDE: &str = "claude-code";

/// The model and effort a screen runs with. `None` keeps the agent's own
/// default.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelPick {
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
}

/// Effort levels Claude Code accepts (`--effort`).
pub const CLAUDE_EFFORTS: &[&str] = &["low", "medium", "high", "xhigh", "max"];
/// Reasoning efforts Codex models may advertise.
pub const CODEX_EFFORTS: &[&str] = &["minimal", "low", "medium", "high", "xhigh"];

/// A model id or effort that is safe to pass as one CLI argument or TOML
/// value: 1–64 of `A-Z a-z 0-9 . _ : -`, not starting with `-`.
pub fn safe_token(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 64
        && !text.starts_with('-')
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '-'))
}

impl ModelPick {
    pub fn is_default(&self) -> bool {
        self.model.is_none() && self.effort.is_none()
    }

    /// Checks a pick for `agent`: safe tokens, and an effort that agent
    /// knows. Empty strings mean "default".
    pub fn validated(self, agent: &str) -> Result<ModelPick, String> {
        let clean = |v: Option<String>| v.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
        let model = clean(self.model);
        let effort = clean(self.effort);
        if let Some(m) = &model {
            if !safe_token(m) {
                return Err("That model name isn't valid.".into());
            }
        }
        if let Some(e) = &effort {
            let known = if agent == CLAUDE {
                CLAUDE_EFFORTS
            } else {
                CODEX_EFFORTS
            };
            if !known.contains(&e.as_str()) {
                return Err(format!("{e} isn't an effort level this agent knows."));
            }
        }
        Ok(ModelPick { model, effort })
    }
}

/// How strong a model is, from the agent's own descriptions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Light,
    Standard,
    Strong,
    Top,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ModelInfo {
    /// What is passed to the CLI (`--model` / `-m`).
    pub id: String,
    pub name: String,
    pub description: String,
    pub tier: Tier,
    pub efforts: Vec<String>,
    pub default_effort: Option<String>,
    pub is_default: bool,
}

/// The models each agent offers right now.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ModelCatalog {
    pub codex: Vec<ModelInfo>,
    pub claude: Vec<ModelInfo>,
    /// Why Codex's list is empty, if it is.
    pub codex_note: Option<String>,
}

/// Claude Code's model aliases (each resolves to the latest model of that
/// name on the user's plan).
pub fn claude_models() -> Vec<ModelInfo> {
    let efforts: Vec<String> = CLAUDE_EFFORTS.iter().map(|e| (*e).to_owned()).collect();
    [
        (
            "fable",
            "Fable",
            "Most capable: for the hardest problems",
            Tier::Top,
        ),
        ("opus", "Opus", "For complex work", Tier::Strong),
        ("sonnet", "Sonnet", "For most tasks", Tier::Standard),
        (
            "haiku",
            "Haiku",
            "Fastest: for quick questions and checks",
            Tier::Light,
        ),
    ]
    .into_iter()
    .map(|(id, name, description, tier)| ModelInfo {
        id: id.to_owned(),
        name: name.to_owned(),
        description: description.to_owned(),
        tier,
        efforts: efforts.clone(),
        default_effort: None,
        is_default: false,
    })
    .collect()
}

/// The models to fall back to when a Claude model is busy or not on the
/// user's plan (Claude Code's `--fallback-model`).
pub fn claude_fallbacks(model: &str) -> &'static [&'static str] {
    match model {
        "fable" => &["opus", "sonnet"],
        "opus" => &["sonnet"],
        _ => &[],
    }
}

/// Codex's models from its app server's `model/list` response. Hidden models
/// are skipped. The default model counts as the strongest; models named
/// "mini" or "nano" as light; others as strong.
pub fn codex_models(response: &Value) -> Vec<ModelInfo> {
    let Some(items) = response.get("data").and_then(Value::as_array) else {
        return Vec::new();
    };
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).unwrap_or("").to_owned();
    items
        .iter()
        .filter(|m| !m.get("hidden").and_then(Value::as_bool).unwrap_or(false))
        .filter_map(|m| {
            let id = Some(text(m, "model"))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| text(m, "id"));
            if !safe_token(&id) {
                return None;
            }
            let is_default = m.get("isDefault").and_then(Value::as_bool).unwrap_or(false);
            let lower = id.to_lowercase();
            let tier = if lower.contains("mini") || lower.contains("nano") {
                Tier::Light
            } else if is_default {
                Tier::Top
            } else {
                Tier::Strong
            };
            let efforts: Vec<String> = m
                .get("supportedReasoningEfforts")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(|e| {
                            e.get("reasoningEffort")
                                .and_then(Value::as_str)
                                .or_else(|| e.as_str())
                        })
                        .filter(|e| CODEX_EFFORTS.contains(e))
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            let name = Some(text(m, "displayName"))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| id.clone());
            Some(ModelInfo {
                id,
                name,
                description: text(m, "description"),
                tier,
                efforts,
                default_effort: m
                    .get("defaultReasoningEffort")
                    .and_then(Value::as_str)
                    .filter(|e| CODEX_EFFORTS.contains(e))
                    .map(str::to_owned),
                is_default,
            })
        })
        .collect()
}

/// The three ways to staff a project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Plan {
    /// The strongest team: more hands, a reviewer, the strongest models at
    /// high effort. Uses the most.
    Best,
    /// Strong models where the work is hard, lighter ones elsewhere.
    Balanced,
    /// The fewest runs on light models: one screen (two for clearly mixed
    /// work), no coordinator or reviewer.
    Lowest,
}

/// The effort a plan asks for, before it's mapped to an agent's levels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Effort {
    Low,
    Medium,
    High,
    VeryHigh,
}

/// Work that makes things (code, designs, data) needs the stronger models.
fn heavy(category: RoleCategory) -> bool {
    matches!(
        category,
        RoleCategory::Build | RoleCategory::Design | RoleCategory::Data
    )
}

/// The model strength and effort a member gets under a plan.
pub fn tier_for(plan: Plan, kind: &str, category: RoleCategory) -> (Tier, Effort) {
    match (plan, kind) {
        (Plan::Best, "coordinator") => (Tier::Top, Effort::High),
        (Plan::Best, "reviewer") => (Tier::Strong, Effort::High),
        (Plan::Best, _) if heavy(category) => (Tier::Top, Effort::VeryHigh),
        (Plan::Best, _) => (Tier::Strong, Effort::High),
        (Plan::Balanced, "coordinator") => (Tier::Strong, Effort::Medium),
        (Plan::Balanced, "reviewer") => (Tier::Standard, Effort::Medium),
        (Plan::Balanced, _) if heavy(category) => (Tier::Strong, Effort::High),
        (Plan::Balanced, _) => (Tier::Standard, Effort::Medium),
        (Plan::Lowest, _) if heavy(category) => (Tier::Standard, Effort::Medium),
        (Plan::Lowest, _) => (Tier::Light, Effort::Low),
    }
}

/// The member's model, as picked and shown.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ModelChoice {
    pub pick: ModelPick,
    /// "Opus · high", or "Default model · medium".
    pub label: String,
    /// Why this model, in a few words.
    pub why: String,
}

fn tier_why(tier: Tier) -> &'static str {
    match tier {
        Tier::Top => "strongest model for the hardest part",
        Tier::Strong => "strong model for complex work",
        Tier::Standard => "capable model for most tasks",
        Tier::Light => "light model: quick work uses little",
    }
}

/// The closest effort an agent offers to what the plan asks for.
fn effort_for(agent: &str, want: Effort, offered: &[String]) -> Option<String> {
    const LADDER: [&str; 4] = ["low", "medium", "high", "xhigh"];
    let index = match want {
        Effort::Low => 0,
        Effort::Medium => 1,
        Effort::High => 2,
        Effort::VeryHigh => 3,
    };
    if agent == CLAUDE {
        // Claude Code takes every level.
        return Some(LADDER[index].to_owned());
    }
    if offered.is_empty() {
        // Without Codex's list, at most "high", which its reasoning models
        // have long offered.
        return Some(LADDER[index.min(2)].to_owned());
    }
    (0..=index)
        .rev()
        .map(|i| LADDER[i])
        .find(|e| offered.iter().any(|o| o == e))
        .map(str::to_owned)
        .or_else(|| offered.first().cloned())
}

impl ModelCatalog {
    /// The model for a member of `agent` at `tier` and `effort`. Claude gets
    /// the alias for that tier. Codex keeps its default model, except that
    /// light work moves to a "mini" model when Codex offers one; effort does
    /// the rest.
    pub fn choose(&self, agent: &str, tier: Tier, effort: Effort) -> ModelChoice {
        let (model, offered): (Option<&ModelInfo>, Vec<String>) = if agent == CLAUDE {
            let m = self
                .claude
                .iter()
                .find(|m| m.tier == tier)
                .or_else(|| self.claude.first());
            (m, m.map(|m| m.efforts.clone()).unwrap_or_default())
        } else {
            let default = self
                .codex
                .iter()
                .find(|m| m.is_default)
                .or_else(|| self.codex.first());
            let light = self.codex.iter().find(|m| m.tier == Tier::Light);
            let m = if tier == Tier::Light {
                light.or(default)
            } else {
                default
            };
            (m, m.map(|m| m.efforts.clone()).unwrap_or_default())
        };
        let effort = effort_for(agent, effort, &offered);
        // Codex's default model is passed only when it isn't the default
        // anyway, so the user's own Codex default still applies.
        let pass_model = match model {
            Some(m) if agent == CLAUDE || !m.is_default => Some(m.id.clone()),
            _ => None,
        };
        let name = match model {
            Some(m) => m.name.clone(),
            None => "Default model".to_owned(),
        };
        let label = match &effort {
            Some(e) => format!("{name} · {e}"),
            None => name,
        };
        ModelChoice {
            pick: ModelPick {
                model: pass_model,
                effort,
            },
            label,
            why: tier_why(tier).to_owned(),
        }
    }
}

/// Tokens a run used: new input plus output (cache reads are cheap and left
/// out), from the usage each CLI reports when a run ends.
pub fn run_tokens(agent: &str, usage: &Value) -> Option<u64> {
    let n = |k: &str| usage.get(k).and_then(Value::as_u64).unwrap_or(0);
    let output = usage.get("output_tokens").and_then(Value::as_u64)?;
    let fresh = if agent == CLAUDE {
        n("input_tokens") + n("cache_creation_input_tokens")
    } else {
        n("input_tokens").saturating_sub(n("cached_input_tokens"))
    };
    Some(fresh + output)
}

/// What the user's own past runs used, per agent.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct UsageHistory {
    pub codex_runs: usize,
    pub codex_median: Option<u64>,
    pub claude_runs: usize,
    pub claude_median: Option<u64>,
}

fn median(mut v: Vec<u64>) -> Option<u64> {
    if v.is_empty() {
        return None;
    }
    v.sort_unstable();
    Some(v[v.len() / 2])
}

/// Medians of the past runs' tokens, from `(agent, usage)` pairs.
pub fn usage_history<'a>(runs: impl IntoIterator<Item = (&'a str, &'a Value)>) -> UsageHistory {
    let mut codex = Vec::new();
    let mut claude = Vec::new();
    for (agent, usage) in runs {
        if let Some(t) = run_tokens(agent, usage) {
            if agent == CLAUDE {
                claude.push(t);
            } else {
                codex.push(t);
            }
        }
    }
    UsageHistory {
        codex_runs: codex.len(),
        claude_runs: claude.len(),
        codex_median: median(codex),
        claude_median: median(claude),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    fn codex_list() -> Value {
        json!({ "data": [
            { "id": "a", "model": "gpt-x-codex", "displayName": "GPT-X Codex", "description": "Best for code", "hidden": false, "isDefault": true,
              "supportedReasoningEfforts": [{ "reasoningEffort": "low", "description": "" }, { "reasoningEffort": "medium", "description": "" }, { "reasoningEffort": "high", "description": "" }, { "reasoningEffort": "xhigh", "description": "" }],
              "defaultReasoningEffort": "medium" },
            { "id": "b", "model": "gpt-x-codex-mini", "displayName": "GPT-X Codex Mini", "description": "Cheaper", "hidden": false, "isDefault": false,
              "supportedReasoningEfforts": [{ "reasoningEffort": "medium", "description": "" }, { "reasoningEffort": "high", "description": "" }],
              "defaultReasoningEffort": "medium" },
            { "id": "c", "model": "secret-internal", "hidden": true, "isDefault": false },
            { "id": "d", "model": "--evil", "hidden": false, "isDefault": false }
        ]})
    }

    fn catalog() -> ModelCatalog {
        ModelCatalog {
            codex: codex_models(&codex_list()),
            claude: claude_models(),
            codex_note: None,
        }
    }

    #[test]
    fn codex_models_come_from_its_own_list() {
        let models = codex_models(&codex_list());
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["gpt-x-codex", "gpt-x-codex-mini"],
            "hidden and unsafe ids are skipped"
        );
        assert_eq!(models[0].tier, Tier::Top);
        assert_eq!(models[1].tier, Tier::Light);
        assert_eq!(models[0].efforts, vec!["low", "medium", "high", "xhigh"]);
        assert!(codex_models(&json!({})).is_empty());
    }

    #[test]
    fn plans_pick_models_by_how_hard_the_work_is() {
        let c = catalog();
        let pick = |agent, plan, kind, cat| {
            let (t, e) = tier_for(plan, kind, cat);
            c.choose(agent, t, e)
        };
        // Claude: aliases by tier.
        let best = pick(CLAUDE, Plan::Best, "worker", RoleCategory::Build);
        assert_eq!(best.pick.model.as_deref(), Some("fable"));
        assert_eq!(best.pick.effort.as_deref(), Some("xhigh"));
        assert_eq!(best.label, "Fable · xhigh");
        let lowest = pick(CLAUDE, Plan::Lowest, "worker", RoleCategory::Write);
        assert_eq!(
            lowest.pick,
            ModelPick {
                model: Some("haiku".into()),
                effort: Some("low".into())
            }
        );
        let balanced = pick(CLAUDE, Plan::Balanced, "worker", RoleCategory::Build);
        assert_eq!(balanced.pick.model.as_deref(), Some("opus"));
        // Codex: the default model is left to Codex; light work goes to mini
        // at the nearest effort it offers.
        let best = pick(CODEX, Plan::Best, "worker", RoleCategory::Build);
        assert_eq!(
            best.pick,
            ModelPick {
                model: None,
                effort: Some("xhigh".into())
            }
        );
        assert_eq!(best.label, "GPT-X Codex · xhigh");
        let light = pick(CODEX, Plan::Lowest, "worker", RoleCategory::Research);
        assert_eq!(light.pick.model.as_deref(), Some("gpt-x-codex-mini"));
        assert_eq!(
            light.pick.effort.as_deref(),
            Some("medium"),
            "mini has no 'low'"
        );
    }

    #[test]
    fn without_a_codex_list_only_effort_is_set() {
        let c = ModelCatalog {
            claude: claude_models(),
            ..Default::default()
        };
        let (t, e) = tier_for(Plan::Best, "worker", RoleCategory::Build);
        let choice = c.choose(CODEX, t, e);
        assert_eq!(
            choice.pick,
            ModelPick {
                model: None,
                effort: Some("high".into())
            }
        );
        assert_eq!(choice.label, "Default model · high");
    }

    #[test]
    fn picks_are_validated() {
        let ok = ModelPick {
            model: Some(" opus ".into()),
            effort: Some("max".into()),
        }
        .validated(CLAUDE)
        .unwrap();
        assert_eq!(ok.model.as_deref(), Some("opus"));
        assert!(ModelPick {
            model: Some("--dangerously".into()),
            effort: None
        }
        .validated(CLAUDE)
        .is_err());
        assert!(ModelPick {
            model: Some("a b".into()),
            effort: None
        }
        .validated(CODEX)
        .is_err());
        assert!(ModelPick {
            model: None,
            effort: Some("max".into())
        }
        .validated(CODEX)
        .is_err());
        assert!(ModelPick {
            model: Some(String::new()),
            effort: Some(" ".into())
        }
        .validated(CODEX)
        .unwrap()
        .is_default());
        assert_eq!(claude_fallbacks("fable"), &["opus", "sonnet"]);
    }

    #[test]
    fn usage_history_counts_new_input_and_output() {
        let codex =
            json!({ "input_tokens": 10_000, "cached_input_tokens": 8_000, "output_tokens": 500 });
        let claude = json!({ "input_tokens": 20, "cache_creation_input_tokens": 3_000, "cache_read_input_tokens": 90_000, "output_tokens": 700 });
        assert_eq!(run_tokens(CODEX, &codex), Some(2_500));
        assert_eq!(run_tokens(CLAUDE, &claude), Some(3_720));
        assert_eq!(run_tokens(CODEX, &json!(null)), None);
        let a = json!({ "input_tokens": 1000, "output_tokens": 0 });
        let b = json!({ "input_tokens": 3000, "output_tokens": 0 });
        let h = usage_history([(CODEX, &codex), (CODEX, &a), (CODEX, &b), (CLAUDE, &claude)]);
        assert_eq!((h.codex_runs, h.codex_median), (3, Some(2_500)));
        assert_eq!((h.claude_runs, h.claude_median), (1, Some(3_720)));
    }
}
