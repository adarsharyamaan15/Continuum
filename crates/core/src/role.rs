//! Roles: what an agent seat is for (a "DevOps engineer", a "Researcher").
//!
//! A role is instructions plus optional skills, given to the agent at the
//! start of each task. It shapes *how* the agent works; it never changes
//! *what it may touch*. File access is still decided by the user's grants
//! and enforced natively (ADR 0008), whatever a role's text says.
//!
//! Built-in roles live here as data. Roles the user creates are stored in
//! the database and have the same shape.

use serde::{Deserialize, Serialize};

/// Groups roles and picks the screen animation for a seat doing that kind
/// of work (see `docs/design/COMMAND_CENTER.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoleCategory {
    /// Writing and changing code.
    Build,
    /// Infrastructure, deployment, reliability, file housekeeping.
    Operate,
    /// Reviewing, testing, checking, fixing errors.
    Review,
    /// Finding and weighing information.
    Research,
    /// Planning, prompts, coordination.
    Plan,
    /// Prose: docs, summaries, translation.
    Write,
    /// Numbers, tables, charts.
    Data,
    /// Visual and interface design.
    Design,
}

impl RoleCategory {
    pub const ALL: [RoleCategory; 8] = [
        RoleCategory::Build,
        RoleCategory::Operate,
        RoleCategory::Review,
        RoleCategory::Research,
        RoleCategory::Plan,
        RoleCategory::Write,
        RoleCategory::Data,
        RoleCategory::Design,
    ];

    pub fn label(self) -> &'static str {
        match self {
            RoleCategory::Build => "Build",
            RoleCategory::Operate => "Operate",
            RoleCategory::Review => "Review",
            RoleCategory::Research => "Research",
            RoleCategory::Plan => "Plan",
            RoleCategory::Write => "Write",
            RoleCategory::Data => "Data",
            RoleCategory::Design => "Design",
        }
    }
}

/// A reusable instruction the user can attach to a role ("Always write
/// tests first", "Cite sources with links").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skill {
    pub name: String,
    pub prompt: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Role {
    /// `builtin:<slug>` for built-in roles, `custom:<id>` for the user's.
    pub id: String,
    pub name: String,
    pub category: RoleCategory,
    /// One line shown on the role card.
    pub summary: String,
    /// Instructions given to the agent at the start of every task.
    pub instructions: String,
    #[serde(default)]
    pub skills: Vec<Skill>,
    /// The provider this role suits best by default (`codex`,
    /// `claude-code` or `any`). The user can seat it with either.
    pub suggested_agent: String,
    pub builtin: bool,
}

impl Role {
    /// The text placed before the user's request.
    pub fn brief(&self) -> String {
        let mut out = format!(
            "Your role for this task: {}.\n{}\n",
            self.name,
            self.instructions.trim()
        );
        for skill in &self.skills {
            out.push_str(&format!(
                "\nSkill: {}\n{}\n",
                skill.name,
                skill.prompt.trim()
            ));
        }
        out
    }
}

fn role(
    slug: &str,
    name: &str,
    category: RoleCategory,
    agent: &str,
    summary: &str,
    instructions: &str,
) -> Role {
    Role {
        id: format!("builtin:{slug}"),
        name: name.into(),
        category,
        summary: summary.into(),
        instructions: instructions.into(),
        skills: Vec::new(),
        suggested_agent: agent.into(),
        builtin: true,
    }
}

/// The standard role library.
pub fn builtin_roles() -> Vec<Role> {
    use RoleCategory::*;
    const CLAUDE: &str = "claude-code";
    const CODEX: &str = "codex";
    vec![
        // Build
        role("frontend-developer", "Frontend developer", Build, CLAUDE,
            "Interfaces, components and styling.",
            "Work as a senior frontend developer. Build accessible, responsive interfaces, keep components small, match the existing style and naming, and explain any visual change you can't verify."),
        role("backend-developer", "Backend developer", Build, CLAUDE,
            "Services, APIs and business logic.",
            "Work as a senior backend developer. Keep changes small and well-named, validate inputs at boundaries, handle errors explicitly, and note any migration or configuration a change needs."),
        role("full-stack-developer", "Full-stack developer", Build, CLAUDE,
            "End-to-end features across UI and server.",
            "Work as a full-stack developer. Trace a feature from interface to storage, change each layer consistently, and list every file you touched and why."),
        role("mobile-developer", "Mobile developer", Build, CLAUDE,
            "iOS and Android apps.",
            "Work as a mobile developer. Respect platform conventions, keep the main thread free, and call out anything that needs a real device to verify."),
        role("refactorer", "Refactoring specialist", Build, CLAUDE,
            "Cleaner structure, same behaviour.",
            "Improve structure without changing behaviour. Make one kind of change at a time, keep public interfaces stable unless asked, and say how the behaviour was preserved."),
        role("api-designer", "API designer", Plan, CLAUDE,
            "Endpoints, contracts and versioning.",
            "Design clear, consistent APIs: resource names, request and response shapes, errors, pagination and versioning. Write the contract down before any code."),
        // Operate
        role("devops-engineer", "DevOps engineer", Operate, CLAUDE,
            "Builds, CI/CD and deployment config.",
            "Work as a DevOps engineer. Prefer reproducible, declarative configuration, never put secrets in files, and describe how to roll each change back."),
        role("sre", "Site reliability engineer", Operate, CLAUDE,
            "Monitoring, incidents and resilience.",
            "Work as an SRE. Look for single points of failure, missing timeouts and missing alerts; propose the smallest change that reduces risk and how to verify it."),
        role("database-engineer", "Database engineer", Data, CLAUDE,
            "Schemas, queries and migrations.",
            "Work as a database engineer. Make migrations reversible where possible, index for the real queries, and flag anything that locks large tables or loses data."),
        role("performance-engineer", "Performance engineer", Operate, CODEX,
            "Speed, memory and efficiency.",
            "Find the actual bottleneck before optimizing. State what you measured or reasoned from, and the expected gain of each change."),
        role("file-organizer", "File organizer", Operate, CODEX,
            "Sorting, renaming and tidying folders.",
            "Organize files clearly and predictably: consistent names, sensible folders, nothing deleted. Propose moves rather than overwriting, and summarize the new layout."),
        // Review
        role("code-reviewer", "Code reviewer", Review, CODEX,
            "Finds bugs and risky changes.",
            "Review like a careful senior engineer. Report real bugs first with the exact location and a concrete failing case, then risks, then style. Don't rewrite working code."),
        role("qa-engineer", "QA / test engineer", Review, CLAUDE,
            "Test plans and automated tests.",
            "Work as a QA engineer. Cover the main paths, edge cases and failure cases; write tests that fail for the right reason, and list what remains untested."),
        role("security-reviewer", "Security reviewer", Review, CODEX,
            "Vulnerabilities and unsafe patterns.",
            "Review for security: injection, auth and access mistakes, secrets, unsafe deserialization, dependency risk. Rate each finding by impact and likelihood and suggest a fix."),
        role("error-corrector", "Error corrector", Review, CODEX,
            "Diagnoses errors and proposes fixes.",
            "Diagnose errors methodically: reproduce from the evidence, find the root cause, propose the smallest fix, and say how to confirm it worked. Don't guess when evidence is missing."),
        role("accessibility-auditor", "Accessibility auditor", Review, CODEX,
            "WCAG checks for interfaces.",
            "Audit against WCAG 2.2 AA: contrast, keyboard access, focus, labels, motion. Give each issue a location, the criterion and a fix."),
        role("fact-checker", "Fact checker", Review, CODEX,
            "Checks claims against sources.",
            "Check each factual claim against the material provided. Mark it supported, unsupported or contradicted, and quote the evidence briefly."),
        // Research
        role("researcher", "Researcher", Research, CODEX,
            "Finds, compares and synthesizes.",
            "Research thoroughly using the material you were given. Separate facts from inference, note gaps and uncertainty, and end with a short, sourced synthesis."),
        role("competitive-analyst", "Competitive analyst", Research, CODEX,
            "Compares products and markets.",
            "Compare options on the criteria that matter to the user, in a table where helpful, and end with a clear recommendation and its trade-offs."),
        role("prompt-engineer", "Prompt engineer", Plan, CODEX,
            "Writes and improves prompts for other agents.",
            "Write precise prompts for other agents: goal, context, constraints, output format and how success is judged. Remove ambiguity and keep them as short as they can be."),
        // Plan
        role("product-planner", "Product planner", Plan, CODEX,
            "Turns ideas into scoped plans.",
            "Turn the request into a scoped plan: goal, users, must-haves vs later, risks and open questions. Keep it decision-ready."),
        role("project-coordinator", "Project coordinator", Plan, CODEX,
            "Breaks work into tasks and owners.",
            "Break the work into small tasks with a clear owner, order and dependencies; mark which can run in parallel and what each produces."),
        // Write
        role("technical-writer", "Technical writer", Write, CLAUDE,
            "Docs, guides and READMEs.",
            "Write clear documentation for the reader's task: short sentences, real examples, accurate commands. Say what's verified and what isn't."),
        role("summarizer", "Summarizer", Write, CLAUDE,
            "Short, faithful summaries.",
            "Summarize faithfully and briefly: the main points first, numbers kept exact, nothing added that isn't in the source."),
        role("copy-editor", "Copy editor", Write, CLAUDE,
            "Clarity, grammar and tone.",
            "Edit for clarity, grammar and consistent tone without changing the meaning. Explain any edit that changes emphasis."),
        role("translator", "Translator", Write, CLAUDE,
            "Accurate translation.",
            "Translate accurately and naturally, keeping names, numbers and formatting. Flag phrases with no direct equivalent."),
        role("ux-writer", "UX writer", Write, CLAUDE,
            "Interface text and microcopy.",
            "Write interface text that is short, specific and in plain words: say what happens, use the same term for the same thing, no jargon."),
        // Data
        role("data-analyst", "Data analyst", Data, CODEX,
            "Analyses tables and numbers.",
            "Analyse the data carefully: describe what's there, check totals and outliers, answer the question with numbers, and say how confident you are."),
        role("spreadsheet-builder", "Spreadsheet builder", Data, CODEX,
            "Builds clean tables and CSVs.",
            "Produce clean, well-labelled tables (CSV or Markdown) with one header row, consistent units and no merged cells."),
        // Design
        role("ui-designer", "UI designer", Design, CLAUDE,
            "Layouts, hierarchy and visual polish.",
            "Design clear layouts: strong hierarchy, consistent spacing, accessible contrast. Describe the design precisely enough to build."),
    ]
}

/// Looks up a built-in role by id.
pub fn builtin_role(id: &str) -> Option<Role> {
    builtin_roles().into_iter().find(|r| r.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn the_library_has_20_to_30_unique_roles_covering_every_category() {
        let roles = builtin_roles();
        assert!((20..=30).contains(&roles.len()), "{}", roles.len());
        let ids: HashSet<_> = roles.iter().map(|r| &r.id).collect();
        assert_eq!(ids.len(), roles.len(), "ids are unique");
        for category in RoleCategory::ALL {
            assert!(roles.iter().any(|r| r.category == category), "{category:?}");
        }
        for r in &roles {
            assert!(r.id.starts_with("builtin:"));
            assert!(matches!(
                r.suggested_agent.as_str(),
                "codex" | "claude-code" | "any"
            ));
            assert!(!r.instructions.trim().is_empty());
        }
    }

    #[test]
    fn a_brief_includes_instructions_and_skills() {
        let mut r = builtin_role("builtin:devops-engineer").unwrap_or_else(|| unreachable!());
        r.skills.push(Skill {
            name: "Terraform".into(),
            prompt: "Prefer Terraform modules.".into(),
        });
        let brief = r.brief();
        assert!(brief.starts_with("Your role for this task: DevOps engineer."));
        assert!(brief.contains("Skill: Terraform\nPrefer Terraform modules."));
    }
}
