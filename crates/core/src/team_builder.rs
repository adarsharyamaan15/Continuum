//! Suggests the team for a new project from its first request.
//!
//! Deterministic and local (no model call): the request is matched against
//! the built-in roles' keyword lists (as the orchestrator does), the chosen
//! stack adds the roles that stack always needs, and the result is shaped
//! into a team: the best-fitting workers, a coordinator when there's more
//! than one worker, and a reviewer for build work. Each member gets Codex or
//! Claude from the role's preference, which agents can run, and how much
//! usage each has left. Screens the user already has are reused.
//!
//! Three plans are offered: **Best result** (more hands, a reviewer, the
//! strongest models at high effort), **Balanced** (strong models where the
//! work is hard) and **Lowest usage** (one screen, two for clearly mixed
//! work, on light models). See [`crate::models`].

use crate::models::{tier_for, ModelCatalog, ModelChoice, Plan};
use crate::role::{builtin_roles, Role, RoleCategory};
use crate::router;
use crate::stack::{Stack, StackGroup};
use serde::Serialize;

/// A screen the user already has.
#[derive(Clone, Debug)]
pub struct ExistingSeat<'a> {
    pub id: &'a str,
    pub agent: &'a str,
    pub role_id: Option<&'a str>,
}

/// What Continuum knows about the two agents right now.
#[derive(Clone, Copy, Debug)]
pub struct AgentHealth {
    pub codex_ready: bool,
    pub claude_ready: bool,
    /// The fullest usage window, in percent used (0–100).
    pub codex_used: f64,
    pub claude_used: f64,
}

impl Default for AgentHealth {
    fn default() -> Self {
        AgentHealth {
            codex_ready: true,
            claude_ready: true,
            codex_used: 0.0,
            claude_used: 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Member {
    pub role_id: String,
    pub role_name: String,
    pub category: RoleCategory,
    /// `codex` or `claude-code`.
    pub agent: String,
    /// Why this role is on the team, in a few words.
    pub reason: String,
    /// A screen the user already has that fills this place.
    pub seat_id: Option<String>,
    /// `worker`, `coordinator` or `reviewer`.
    pub kind: &'static str,
    /// The model and effort the plan gives this member.
    pub model: ModelChoice,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TeamSuggestion {
    pub plan: Plan,
    pub members: Vec<Member>,
    /// Run the first message as a team (more than one member).
    pub team: bool,
    /// One line describing the team.
    pub summary: String,
    /// Members left out because there's no room for more screens.
    pub left_out: Vec<String>,
}

/// At most this many members in a suggestion.
pub const MAX_MEMBERS: usize = 6;
const CODEX: &str = "codex";
const CLAUDE: &str = "claude-code";
/// Above this much usage, an agent gets fewer new screens.
const BUSY: f64 = 85.0;

/// Roles a stack always needs, with how strongly.
fn stack_roles(stack: &Stack) -> Vec<(&'static str, u32, &'static str)> {
    let mut out: Vec<(&'static str, u32, &'static str)> = match stack.group {
        StackGroup::Start => match stack.id {
            "notes-docs" => vec![("builtin:researcher", 4, "writes and sources the documents")],
            "blank" => vec![],
            _ => vec![("builtin:frontend-developer", 4, "builds the pages")],
        },
        StackGroup::Web => vec![
            ("builtin:frontend-developer", 5, "builds the site"),
            ("builtin:ui-designer", 2, "designs the look"),
        ],
        StackGroup::Backend => vec![
            ("builtin:backend-developer", 5, "builds the API"),
            ("builtin:database-engineer", 2, "designs the data"),
        ],
        StackGroup::Mobile => vec![
            ("builtin:mobile-developer", 5, "builds the app"),
            ("builtin:ui-designer", 2, "designs the screens"),
        ],
        StackGroup::Desktop => vec![
            ("builtin:desktop-developer", 5, "builds the app"),
            ("builtin:ui-designer", 2, "designs the windows"),
        ],
        StackGroup::Cli => vec![
            ("builtin:backend-developer", 4, "writes the code"),
            ("builtin:technical-writer", 2, "writes the docs"),
        ],
        StackGroup::Games => vec![("builtin:game-developer", 5, "builds the game")],
        StackGroup::Data => vec![("builtin:data-analyst", 5, "works the data")],
        StackGroup::Extensions => vec![(
            if stack.id.ends_with("-bot") {
                "builtin:bot-developer"
            } else {
                "builtin:extension-developer"
            },
            5,
            "builds it",
        )],
        StackGroup::Docs => match stack.id {
            "mdbook" => vec![("builtin:technical-writer", 5, "writes the book")],
            _ => vec![("builtin:devops-engineer", 5, "sets up the infrastructure")],
        },
    };
    match stack.id {
        "threejs-site" | "threejs-game" | "babylon" | "bevy" | "godot" => {
            out.push(("builtin:3d-artist", 3, "makes the 3D assets"))
        }
        "pytorch" | "gradio" => out.push(("builtin:ml-engineer", 4, "builds the model")),
        "streamlit" => out.push(("builtin:dashboard-designer", 3, "designs the dashboard")),
        "nextjs" | "react-router" | "nuxt" | "sveltekit" => {
            out.push(("builtin:backend-developer", 1, "builds the server side"))
        }
        _ => {}
    }
    out
}

/// Roles that plan or check rather than make; added on purpose, not by
/// keyword.
const NOT_WORKERS: &[&str] = &[
    "builtin:project-coordinator",
    "builtin:product-planner",
    "builtin:qa-engineer",
    "builtin:code-reviewer",
];

fn short_reason(matched: &[String]) -> String {
    // Longest first, skipping words a longer match already covers
    // ("3d asset" when "3d assets" is there).
    let mut sorted: Vec<&str> = matched.iter().map(String::as_str).collect();
    sorted.sort_by_key(|w| std::cmp::Reverse(w.len()));
    let mut words: Vec<&str> = Vec::new();
    for w in sorted {
        if words.len() < 3 && !words.iter().any(|kept| kept.contains(w)) {
            words.push(w);
        }
    }
    let quoted: Vec<String> = words.iter().map(|w| format!("“{w}”")).collect();
    format!("you mentioned {}", quoted.join(", "))
}

/// Everything a suggestion is made from.
#[derive(Clone, Copy, Debug)]
pub struct Inputs<'a> {
    pub request: &'a str,
    pub stack: Option<&'a Stack>,
    pub seats: &'a [ExistingSeat<'a>],
    pub health: AgentHealth,
    /// How many more screens can be added.
    pub room: usize,
    pub models: &'a ModelCatalog,
}

/// The three plans, best result first.
pub fn suggest_plans(inputs: Inputs<'_>) -> Vec<TeamSuggestion> {
    [Plan::Best, Plan::Balanced, Plan::Lowest]
        .into_iter()
        .map(|plan| suggest_team(inputs, plan))
        .collect()
}

/// Suggests a team for a new project under one plan.
pub fn suggest_team(inputs: Inputs<'_>, plan: Plan) -> TeamSuggestion {
    let Inputs {
        request,
        stack,
        seats,
        health,
        room,
        models,
    } = inputs;
    let roles = builtin_roles();
    let role = |id: &str| roles.iter().find(|r| r.id == id);

    // 1. Score every role: its keywords, plus what the stack needs.
    let boosts = stack.map(stack_roles).unwrap_or_default();
    let mut scored: Vec<(&Role, u32, String, bool)> = roles
        .iter()
        .filter(|r| !NOT_WORKERS.contains(&r.id.as_str()))
        .filter_map(|r| {
            let fit = router::fit(request, Some(r));
            let boost = boosts.iter().find(|(id, _, _)| *id == r.id);
            let score = fit.score + boost.map(|b| b.1).unwrap_or(0);
            if score < 2 {
                return None;
            }
            let reason = match (boost, fit.matched.is_empty()) {
                (Some((_, _, why)), true) => {
                    format!("{why} ({})", stack.map(|s| s.name).unwrap_or("stack"))
                }
                (Some((_, _, why)), false) => format!("{why}; {}", short_reason(&fit.matched)),
                (None, _) => short_reason(&fit.matched),
            };
            Some((r, score, reason, boost.is_some()))
        })
        .collect();
    scored.sort_by_key(|s| std::cmp::Reverse(s.1));

    // 2. How many workers: broad requests get more hands.
    let kinds = router::kinds_of_work(request).len();
    let wants_team =
        request.to_lowercase().contains("team") || request.to_lowercase().contains("coordinate");
    let cap = if wants_team || kinds >= 3 {
        4
    } else if kinds == 2 || scored.len() >= 3 {
        3
    } else {
        2
    };
    let cap = match plan {
        Plan::Best => (cap + 1).min(4),
        Plan::Balanced => cap.min(3),
        // One screen, two when the request clearly mixes kinds of work.
        Plan::Lowest => {
            if kinds >= 2 {
                2
            } else {
                1
            }
        }
    };
    let mut workers: Vec<(&Role, String)> = Vec::new();
    for (r, score, reason, boosted) in &scored {
        if workers.len() >= cap {
            break;
        }
        // Beyond the first worker, a role joins on a strong match (two or
        // more of its words) or because the stack needs it, never on one
        // passing word ("table" doesn't make a spreadsheet builder).
        if !workers.is_empty() && !boosted && *score < 5 {
            continue;
        }
        // A second role of the same kind only when it clearly fits too.
        let same_kind = workers
            .iter()
            .filter(|(w, _)| w.category == r.category)
            .count();
        if same_kind >= 2 || (same_kind == 1 && *score < 4) {
            continue;
        }
        workers.push((r, reason.clone()));
    }
    if workers.is_empty() {
        let fallback = if kinds == 0
            && !request
                .to_lowercase()
                .split_whitespace()
                .any(|w| ["build", "make", "create", "app", "code", "site"].contains(&w))
        {
            ("builtin:researcher", "researches and writes it")
        } else {
            ("builtin:full-stack-developer", "builds it end to end")
        };
        if let Some(r) = role(fallback.0) {
            workers.push((r, fallback.1.to_owned()));
        }
    }

    // 3. Shape the team: a coordinator for several workers, a reviewer for
    //    build work.
    let mut shape: Vec<(&Role, String, &'static str)> = Vec::new();
    if workers.len() >= 2 && plan != Plan::Lowest {
        if let Some(r) = role("builtin:project-coordinator") {
            shape.push((
                r,
                "plans the work and hands each part to the right screen".into(),
                "coordinator",
            ));
        }
    }
    for (r, reason) in &workers {
        shape.push((r, reason.clone(), "worker"));
    }
    let builds = workers
        .iter()
        .any(|(r, _)| matches!(r.category, RoleCategory::Build | RoleCategory::Design));
    let wants_reviewer = match plan {
        Plan::Best => builds,
        Plan::Balanced => workers.len() >= 2 && builds,
        Plan::Lowest => false,
    };
    if wants_reviewer {
        let code = stack.is_some_and(|s| matches!(s.group, StackGroup::Backend | StackGroup::Cli));
        let reviewer = if code {
            "builtin:code-reviewer"
        } else {
            "builtin:qa-engineer"
        };
        if let Some(r) = role(reviewer) {
            shape.push((
                r,
                "tests and checks the result before you see it".into(),
                "reviewer",
            ));
        }
    }
    shape.truncate(MAX_MEMBERS);

    // 4. Reuse screens the user already has for the same role.
    let mut used: Vec<&str> = Vec::new();
    let mut members: Vec<Member> = Vec::new();
    let mut load = [0usize; 2]; // new screens given to codex, claude
    for (r, reason, kind) in shape {
        let existing = seats
            .iter()
            .find(|s| s.role_id == Some(r.id.as_str()) && !used.contains(&s.id));
        let agent = match existing {
            Some(s) => {
                used.push(s.id);
                s.agent.to_owned()
            }
            None => {
                let a = pick_agent(&r.suggested_agent, health, load);
                load[usize::from(a == CLAUDE)] += 1;
                a.to_owned()
            }
        };
        members.push(Member {
            role_id: r.id.clone(),
            role_name: r.name.clone(),
            category: r.category,
            agent,
            reason,
            seat_id: existing.map(|s| s.id.to_owned()),
            kind,
            model: ModelChoice {
                pick: Default::default(),
                label: String::new(),
                why: String::new(),
            },
        });
    }

    let left_out = fit_room(&mut members, room);
    balance(&mut members, health);
    for m in &mut members {
        let (tier, effort) = tier_for(plan, m.kind, m.category);
        m.model = models.choose(&m.agent, tier, effort);
    }
    let team = members.len() >= 2;
    let summary = describe(&members);
    TeamSuggestion {
        plan,
        members,
        team,
        summary,
        left_out,
    }
}

/// Keeps the new screens within `room`: the reviewer goes first, then the
/// coordinator, then workers from the least needed. Returns the names of
/// the roles left out.
fn fit_room(members: &mut Vec<Member>, room: usize) -> Vec<String> {
    let mut left_out = Vec::new();
    loop {
        let new = members.iter().filter(|m| m.seat_id.is_none()).count();
        if new <= room {
            break;
        }
        let drop = ["reviewer", "coordinator", "worker"]
            .iter()
            .find_map(|kind| {
                members
                    .iter()
                    .rposition(|m| m.seat_id.is_none() && m.kind == *kind)
            });
        match drop {
            Some(i) => left_out.push(members.remove(i).role_name),
            None => break,
        }
    }
    // A coordinator with a single worker left has nothing to coordinate.
    let workers = members.iter().filter(|m| m.kind == "worker").count();
    if workers < 2 {
        members.retain(|m| m.kind != "coordinator" || m.seat_id.is_some());
    }
    left_out
}

/// Codex or Claude for a new screen: the role's preference, unless that
/// agent can't run or is nearly out of usage and the other is fine; roles
/// that suit either go to the agent with more room.
fn pick_agent(preferred: &str, h: AgentHealth, load: [usize; 2]) -> &'static str {
    let ok = |a: &str| {
        if a == CODEX {
            h.codex_ready
        } else {
            h.claude_ready
        }
    };
    let used = |a: &str| {
        if a == CODEX {
            h.codex_used
        } else {
            h.claude_used
        }
    };
    let other = |a: &'static str| if a == CODEX { CLAUDE } else { CODEX };
    let first: &'static str = match preferred {
        "codex" => CODEX,
        "claude-code" => CLAUDE,
        _ => {
            // Either suits: balance new screens, weighted by usage left.
            let score =
                |a: &str, n: usize| n as f64 + used(a) / 50.0 + if ok(a) { 0.0 } else { 100.0 };
            if score(CLAUDE, load[1]) < score(CODEX, load[0]) {
                CLAUDE
            } else {
                CODEX
            }
        }
    };
    let alt = other(first);
    if !ok(first) && ok(alt) {
        return alt;
    }
    if used(first) >= BUSY && used(alt) < BUSY && ok(alt) {
        return alt;
    }
    first
}

/// With both agents ready and neither nearly out, no agent gets more than
/// about 60% of the new screens: the extra ones move to the other agent,
/// reviewer first. The first worker keeps the agent its role prefers.
fn balance(members: &mut [Member], h: AgentHealth) {
    if !(h.codex_ready && h.claude_ready) || h.codex_used >= BUSY || h.claude_used >= BUSY {
        return;
    }
    let fresh: Vec<usize> = (0..members.len())
        .filter(|&i| members[i].seat_id.is_none())
        .collect();
    let cap = (fresh.len() * 3).div_ceil(5);
    let first_worker = members.iter().position(|m| m.kind == "worker");
    for agent in [CODEX, CLAUDE] {
        let other = if agent == CODEX { CLAUDE } else { CODEX };
        let mut count = fresh.iter().filter(|&&i| members[i].agent == agent).count();
        for &i in fresh.iter().rev() {
            if count <= cap {
                break;
            }
            if members[i].agent == agent && Some(i) != first_worker {
                members[i].agent = other.to_owned();
                count -= 1;
            }
        }
    }
}

fn describe(members: &[Member]) -> String {
    let names = |kind: &str| {
        members
            .iter()
            .filter(|m| m.kind == kind)
            .map(|m| m.role_name.clone())
            .collect::<Vec<_>>()
    };
    let workers = names("worker");
    let mut parts = Vec::new();
    if let Some(c) = names("coordinator").first() {
        parts.push(format!("{c} plans"));
    }
    if !workers.is_empty() {
        let list = match workers.len() {
            1 => workers[0].clone(),
            n => format!("{} and {}", workers[..n - 1].join(", "), workers[n - 1]),
        };
        parts.push(format!(
            "{list} {}",
            if workers.len() == 1 {
                "does the work"
            } else {
                "do the work"
            }
        ));
    }
    if let Some(r) = names("reviewer").first() {
        parts.push(format!("{r} checks"));
    }
    parts.join(" · ")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::stack::find;

    const ROOM: usize = 12;

    fn catalog() -> ModelCatalog {
        ModelCatalog {
            claude: crate::models::claude_models(),
            ..Default::default()
        }
    }

    /// The balanced plan, as the panel opens.
    fn suggest(
        request: &str,
        stack: Option<&Stack>,
        seats: &[ExistingSeat<'_>],
        health: AgentHealth,
        room: usize,
    ) -> TeamSuggestion {
        let models = catalog();
        suggest_team(
            Inputs {
                request,
                stack,
                seats,
                health,
                room,
                models: &models,
            },
            Plan::Balanced,
        )
    }

    fn plans(request: &str, stack: Option<&Stack>) -> Vec<TeamSuggestion> {
        let models = catalog();
        suggest_plans(Inputs {
            request,
            stack,
            seats: &[],
            health: AgentHealth::default(),
            room: ROOM,
            models: &models,
        })
    }

    #[test]
    fn three_plans_trade_strength_for_usage() {
        let p = plans(
            "make me an amazing website on coffee with 3d assets and everything",
            find("threejs-site"),
        );
        assert_eq!(
            p.iter().map(|s| s.plan).collect::<Vec<_>>(),
            vec![Plan::Best, Plan::Balanced, Plan::Lowest]
        );
        let (best, balanced, lowest) = (&p[0], &p[1], &p[2]);
        assert!(best.members.len() >= balanced.members.len());
        assert!(balanced.members.len() > lowest.members.len());
        // Lowest: one or two screens, no coordinator or reviewer.
        assert!(lowest.members.len() <= 2);
        assert!(lowest.members.iter().all(|m| m.kind == "worker"));
        // Best has a reviewer even for one-worker build work.
        let small = plans("build a landing page website", find("astro"));
        assert!(small[0].members.iter().any(|m| m.kind == "reviewer"));
        // Models: the best plan's builders get the top tier at very high
        // effort; the lowest plan never uses the top tier.
        let fe = |s: &TeamSuggestion| {
            s.members
                .iter()
                .find(|m| m.role_id == "builtin:frontend-developer")
                .unwrap()
                .model
                .clone()
        };
        assert_eq!(fe(best).pick.model.as_deref(), Some("fable"));
        assert_eq!(fe(best).pick.effort.as_deref(), Some("xhigh"));
        assert_eq!(fe(balanced).pick.model.as_deref(), Some("opus"));
        assert_eq!(fe(lowest).pick.model.as_deref(), Some("sonnet"));
        assert!(lowest
            .members
            .iter()
            .all(|m| m.model.pick.model.as_deref() != Some("fable")));
        assert!(p
            .iter()
            .flat_map(|s| &s.members)
            .all(|m| !m.model.label.is_empty() && !m.model.why.is_empty()));
    }

    fn ids(s: &TeamSuggestion) -> Vec<&str> {
        s.members
            .iter()
            .map(|m| m.role_id.trim_start_matches("builtin:"))
            .collect()
    }

    #[test]
    fn a_3d_coffee_website_gets_a_coordinated_build_team() {
        let s = suggest(
            "make me an amazing website on coffee with 3d assets and everything",
            find("threejs-site"),
            &[],
            AgentHealth::default(),
            ROOM,
        );
        let roles = ids(&s);
        assert_eq!(roles[0], "project-coordinator");
        assert!(roles.contains(&"frontend-developer"), "{roles:?}");
        assert!(roles.contains(&"3d-artist"), "{roles:?}");
        assert_eq!(*roles.last().unwrap(), "qa-engineer");
        assert!(s.team && s.members.len() <= MAX_MEMBERS);
        assert!(s.summary.contains("Project coordinator plans"));
        assert!(s
            .members
            .iter()
            .all(|m| !m.reason.is_empty() && m.seat_id.is_none()));
    }

    #[test]
    fn every_role_and_stack_named_here_exists() {
        let roles = builtin_roles();
        let has_role = |id: &str| roles.iter().any(|r| r.id == id);
        for stack in crate::stack::catalog() {
            for (id, _, _) in stack_roles(stack) {
                assert!(has_role(id), "{} names unknown role {id}", stack.id);
            }
        }
        for id in NOT_WORKERS {
            assert!(has_role(id), "unknown role {id}");
        }
        for id in [
            "notes-docs",
            "blank",
            "threejs-site",
            "threejs-game",
            "babylon",
            "bevy",
            "godot",
            "pytorch",
            "gradio",
            "streamlit",
            "nextjs",
            "react-router",
            "nuxt",
            "sveltekit",
            "mdbook",
            "discord-bot",
        ] {
            assert!(find(id).is_some(), "unknown stack {id}");
        }
        assert!(has_role("builtin:full-stack-developer") && has_role("builtin:researcher"));
    }

    #[test]
    fn reasons_skip_words_a_longer_match_covers() {
        let r = short_reason(&[
            "3d".into(),
            "3d asset".into(),
            "3d assets".into(),
            "website".into(),
        ]);
        assert_eq!(r, "you mentioned “3d assets”, “website”");
    }

    #[test]
    fn a_small_request_gets_a_small_team() {
        let s = suggest(
            "translate this letter into French",
            None,
            &[],
            AgentHealth::default(),
            ROOM,
        );
        assert_eq!(ids(&s), vec!["translator"]);
        assert!(!s.team);
    }

    #[test]
    fn one_passing_word_doesnt_add_a_role() {
        let s = suggest("fix the login bug", None, &[], AgentHealth::default(), ROOM);
        assert_eq!(ids(&s), vec!["error-corrector"]);
        let s = suggest(
            "Make a 2D platformer with three levels, coins, enemies and a high-score table",
            find("phaser"),
            &[],
            AgentHealth::default(),
            ROOM,
        );
        assert!(!ids(&s).contains(&"spreadsheet-builder"), "{:?}", ids(&s));
        assert!(ids(&s).contains(&"game-developer"));
    }

    #[test]
    fn new_screens_are_spread_over_both_agents() {
        let s = suggest(
            "make me an amazing website on coffee with 3d assets and everything",
            find("threejs-site"),
            &[],
            AgentHealth::default(),
            ROOM,
        );
        let claude = s
            .members
            .iter()
            .filter(|m| m.agent == "claude-code")
            .count();
        assert!(
            claude * 5 <= s.members.len() * 3 + 4,
            "{claude} of {} on Claude",
            s.members.len()
        );
        let lead = s.members.iter().find(|m| m.kind == "worker").unwrap();
        assert_eq!(lead.agent, "claude-code", "the lead keeps its role's agent");
    }

    #[test]
    fn a_full_office_gets_a_smaller_team() {
        let req = "make me an amazing website on coffee with 3d assets and everything";
        let full = suggest(req, find("threejs-site"), &[], AgentHealth::default(), ROOM);
        assert_eq!(full.members.len(), 5);
        // Room for three: the reviewer and the coordinator wait.
        let s = suggest(req, find("threejs-site"), &[], AgentHealth::default(), 3);
        assert_eq!(
            ids(&s),
            vec!["frontend-developer", "ui-designer", "3d-artist"]
        );
        assert_eq!(
            s.left_out,
            vec!["QA / test engineer", "Project coordinator"]
        );
        // Room for one: one worker, no coordinator.
        let s = suggest(req, find("threejs-site"), &[], AgentHealth::default(), 1);
        assert_eq!(ids(&s), vec!["frontend-developer"]);
        assert!(!s.team);
        // No room: screens you already have still count.
        let seats = [ExistingSeat {
            id: "s1",
            agent: "codex",
            role_id: Some("builtin:3d-artist"),
        }];
        let s = suggest(req, find("threejs-site"), &seats, AgentHealth::default(), 0);
        assert_eq!(ids(&s), vec!["3d-artist"]);
        assert_eq!(s.members[0].seat_id.as_deref(), Some("s1"));
    }

    #[test]
    fn a_vague_request_still_gets_someone() {
        let s = suggest("hello", None, &[], AgentHealth::default(), ROOM);
        assert_eq!(s.members.len(), 1);
        let s = suggest(
            "build me something nice",
            None,
            &[],
            AgentHealth::default(),
            ROOM,
        );
        assert_eq!(ids(&s), vec!["full-stack-developer"]);
    }

    #[test]
    fn the_stack_brings_the_roles_it_needs() {
        let s = suggest(
            "a small tool that renames my photos",
            find("rust-cli"),
            &[],
            AgentHealth::default(),
            ROOM,
        );
        assert!(ids(&s).contains(&"backend-developer"), "{:?}", ids(&s));
        let s = suggest(
            "a dice bot for my server",
            find("discord-bot"),
            &[],
            AgentHealth::default(),
            ROOM,
        );
        assert!(ids(&s).contains(&"bot-developer"));
        // Backend and CLI work is reviewed as code, not clicked through.
        let s = suggest(
            "an API for orders with a database and auth",
            find("fastapi"),
            &[],
            AgentHealth::default(),
            ROOM,
        );
        assert!(ids(&s).contains(&"code-reviewer"), "{:?}", ids(&s));
    }

    #[test]
    fn screens_you_already_have_are_reused() {
        let seats = [ExistingSeat {
            id: "s1",
            agent: "claude-code",
            role_id: Some("builtin:frontend-developer"),
        }];
        let s = suggest(
            "build a landing page website",
            find("astro"),
            &seats,
            AgentHealth::default(),
            ROOM,
        );
        let fe = s
            .members
            .iter()
            .find(|m| m.role_id == "builtin:frontend-developer")
            .unwrap();
        assert_eq!(fe.seat_id.as_deref(), Some("s1"));
        assert_eq!(fe.agent, "claude-code");
    }

    #[test]
    fn agents_that_cant_run_or_are_nearly_out_get_no_new_screens() {
        let no_claude = AgentHealth {
            claude_ready: false,
            ..AgentHealth::default()
        };
        let s = suggest(
            "make me an amazing website on coffee with 3d assets",
            find("threejs-site"),
            &[],
            no_claude,
            ROOM,
        );
        assert!(s.members.iter().all(|m| m.agent == "codex"));
        let claude_busy = AgentHealth {
            claude_used: 95.0,
            ..AgentHealth::default()
        };
        let s = suggest(
            "make me an amazing website on coffee with 3d assets",
            find("threejs-site"),
            &[],
            claude_busy,
            ROOM,
        );
        assert!(s.members.iter().all(|m| m.agent == "codex"));
        // With both fine, roles that suit either are spread over both.
        let s = suggest(
            "research the market, write the copy and build a website with charts",
            find("nextjs"),
            &[],
            AgentHealth::default(),
            ROOM,
        );
        assert!(
            s.members.iter().any(|m| m.agent == "codex")
                && s.members.iter().any(|m| m.agent == "claude-code")
        );
    }
}
