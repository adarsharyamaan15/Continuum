//! Team plans: how a coordinator splits one request across agent seats.
//!
//! The coordinator agent writes a plan as JSON; Continuum never trusts it
//! as-is. [`validate`] checks that every step goes to a seat that exists,
//! that prerequisites name real steps, that nothing waits on itself or in a
//! cycle, and that the plan stays small. Steps without prerequisites run in
//! parallel; the rest start when everything they wait for has finished.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_STEPS: usize = 8;
const MAX_INSTRUCTIONS: usize = 6_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanStep {
    /// Short unique name, e.g. `organize`.
    pub key: String,
    /// The seat id that does this step.
    pub seat: String,
    /// One line shown on the team board.
    pub title: String,
    /// What the step's agent is asked to do.
    pub instructions: String,
    /// Keys of the steps whose results this step needs.
    #[serde(default)]
    pub depends_on: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamPlan {
    pub steps: Vec<PlanStep>,
    /// The step whose output is the team's final result. Defaults to the
    /// last step in dependency order.
    #[serde(default)]
    pub final_step: Option<String>,
    /// A short name for what the team builds; the run's project folder is
    /// named after it. Untrusted: Continuum turns it into a safe file name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// Parses the coordinator's plan file. Accepts `steps` or `tasks` as the
/// list name, since models vary.
pub fn parse(json: &str) -> Result<TeamPlan, String> {
    let mut value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("the plan isn't valid JSON: {e}"))?;
    if let Some(obj) = value.as_object_mut() {
        if !obj.contains_key("steps") {
            if let Some(tasks) = obj.remove("tasks") {
                obj.insert("steps".into(), tasks);
            }
        }
        if !obj.contains_key("final_step") {
            if let Some(f) = obj.remove("final") {
                obj.insert("final_step".into(), f);
            }
        }
    }
    serde_json::from_value(value)
        .map_err(|e| format!("the plan doesn't have the expected shape: {e}"))
}

/// Checks a plan against the seats that exist and returns the step keys in
/// an order where every step comes after its prerequisites.
pub fn validate(plan: &TeamPlan, seats: &[String]) -> Result<Vec<String>, String> {
    if plan.steps.is_empty() {
        return Err("the plan has no steps".into());
    }
    if plan.steps.len() > MAX_STEPS {
        return Err(format!(
            "the plan has {} steps; at most {MAX_STEPS} are allowed",
            plan.steps.len()
        ));
    }
    let mut keys = BTreeSet::new();
    for step in &plan.steps {
        let key = step.key.trim();
        if key.is_empty() || key.len() > 40 {
            return Err("every step needs a short key".into());
        }
        if !keys.insert(key.to_owned()) {
            return Err(format!("two steps are called `{key}`"));
        }
        if !seats.iter().any(|s| s == &step.seat) {
            return Err(format!(
                "step `{key}` is assigned to `{}`, which isn't one of your screens",
                step.seat
            ));
        }
        if step.instructions.trim().is_empty() {
            return Err(format!("step `{key}` has no instructions"));
        }
        if step.instructions.chars().count() > MAX_INSTRUCTIONS {
            return Err(format!("step `{key}` has instructions that are too long"));
        }
    }
    for step in &plan.steps {
        for dep in &step.depends_on {
            if dep == &step.key {
                return Err(format!("step `{}` waits for itself", step.key));
            }
            if !keys.contains(dep.as_str()) {
                return Err(format!(
                    "step `{}` waits for `{dep}`, which isn't in the plan",
                    step.key
                ));
            }
        }
    }
    // Kahn's algorithm, stable by plan order.
    let mut remaining: BTreeMap<&str, BTreeSet<&str>> = plan
        .steps
        .iter()
        .map(|s| {
            (
                s.key.as_str(),
                s.depends_on.iter().map(String::as_str).collect(),
            )
        })
        .collect();
    let mut order = Vec::new();
    while !remaining.is_empty() {
        let ready: Vec<&str> = plan
            .steps
            .iter()
            .map(|s| s.key.as_str())
            .filter(|k| remaining.get(k).is_some_and(BTreeSet::is_empty))
            .collect();
        if ready.is_empty() {
            return Err("some steps wait for each other in a circle".into());
        }
        for key in ready {
            remaining.remove(key);
            for deps in remaining.values_mut() {
                deps.remove(key);
            }
            order.push(key.to_owned());
        }
    }
    if let Some(f) = &plan.final_step {
        if !keys.contains(f.as_str()) {
            return Err(format!("the final step `{f}` isn't in the plan"));
        }
    }
    Ok(order)
}

/// The final step: the named one, or the last in dependency order.
pub fn final_step(plan: &TeamPlan, order: &[String]) -> Option<String> {
    plan.final_step.clone().or_else(|| order.last().cloned())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn step(key: &str, seat: &str, deps: &[&str]) -> PlanStep {
        PlanStep {
            key: key.into(),
            seat: seat.into(),
            title: key.into(),
            instructions: format!("do {key}"),
            depends_on: deps.iter().map(|d| (*d).to_owned()).collect(),
        }
    }

    fn seats() -> Vec<String> {
        vec!["codex".into(), "claude".into()]
    }

    #[test]
    fn the_example_plans_into_two_parallel_steps_then_an_index() {
        let json = r#"{"tasks":[
            {"key":"organize","seat":"codex","title":"Organize by month","instructions":"Sort the reports into month folders."},
            {"key":"summarize","seat":"claude","title":"Summarize","instructions":"Summarize each report."},
            {"key":"index","seat":"codex","title":"Index","instructions":"Write index.md.","depends_on":["organize","summarize"]}
        ],"final":"index"}"#;
        let plan = parse(json).unwrap();
        let order = validate(&plan, &seats()).unwrap();
        assert_eq!(order, vec!["organize", "summarize", "index"]);
        assert_eq!(final_step(&plan, &order).as_deref(), Some("index"));
    }

    #[test]
    fn bad_plans_are_refused_with_a_reason() {
        let mut plan = TeamPlan {
            steps: vec![step("a", "codex", &["b"]), step("b", "claude", &["a"])],
            final_step: None,
            name: None,
        };
        assert!(validate(&plan, &seats()).unwrap_err().contains("circle"));
        plan.steps = vec![step("a", "nobody", &[])];
        assert!(validate(&plan, &seats())
            .unwrap_err()
            .contains("isn't one of your screens"));
        plan.steps = vec![step("a", "codex", &["missing"])];
        assert!(validate(&plan, &seats())
            .unwrap_err()
            .contains("isn't in the plan"));
        plan.steps = vec![step("a", "codex", &["a"])];
        assert!(validate(&plan, &seats()).unwrap_err().contains("itself"));
        plan.steps = vec![step("a", "codex", &[]), step("a", "claude", &[])];
        assert!(validate(&plan, &seats()).unwrap_err().contains("two steps"));
        plan.steps = (0..9)
            .map(|i| step(&format!("s{i}"), "codex", &[]))
            .collect();
        assert!(validate(&plan, &seats()).unwrap_err().contains("at most"));
        plan.steps = vec![];
        assert!(validate(&plan, &seats()).is_err());
        assert!(parse("not json").is_err());
    }
}
