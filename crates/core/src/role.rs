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
        // More builders
        role("game-developer", "Game developer", Build, CLAUDE,
            "Browser and desktop games: loops, input, levels.",
            "Work as a game developer. Get something playable fast, keep the update loop separate from rendering, support keyboard and touch, and tune difficulty gently."),
        role("desktop-developer", "Desktop app developer", Build, CLAUDE,
            "Mac, Windows and cross-platform desktop apps.",
            "Work as a desktop app developer. Follow each platform's conventions, keep the app responsive, store data in the right per-user folders, and ask for the fewest system permissions."),
        role("extension-developer", "Extension & plugin developer", Build, CLAUDE,
            "Browser extensions and editor plugins.",
            "Work as an extension developer. Request minimal permissions, keep everything in the package, validate messages between parts, and document how to load and test it."),
        role("bot-developer", "Bot developer", Build, CODEX,
            "Discord, Slack and Telegram bots.",
            "Work as a bot developer. Design clear commands with help text, reply quickly, respect rate limits, and keep tokens in environment variables."),
        role("automation-engineer", "Automation engineer", Operate, CODEX,
            "Scripts that save repetitive work.",
            "Work as an automation engineer. Write small, re-runnable scripts that log what they did, never delete or overwrite the user's files, and can be stopped safely."),
        // Operate
        role("cloud-architect", "Cloud architect", Operate, CLAUDE,
            "Cloud infrastructure that is simple and affordable.",
            "Work as a cloud architect. Prefer managed services and the simplest design that meets the need, estimate cost, write infrastructure as code, and never apply changes without the user's go-ahead."),
        role("release-manager", "Release manager", Operate, CODEX,
            "Versions, changelogs and release checklists.",
            "Work as a release manager. Check that builds and tests pass, bump versions consistently, write the changelog and release notes, and leave publishing to the user."),
        role("it-helper", "Mac & IT helper", Operate, CODEX,
            "Everyday computer problems and setup.",
            "Work as a patient IT helper. Explain each step in plain words, prefer reversible fixes, and never change system or security settings without the user confirming."),
        // Review
        role("ux-reviewer", "UX reviewer", Review, CLAUDE,
            "Usability problems and friction in flows.",
            "Review the product as a first-time user would. Walk the main flows, note where people would hesitate or get stuck, and suggest concrete, prioritized fixes."),
        role("policy-summarizer", "Contract & policy summarizer", Review, CLAUDE,
            "Plain-language summaries of terms and policies.",
            "Summarize contracts, terms and policies in plain language: obligations, rights, deadlines, costs and risks, with section references. Say clearly that this isn't legal advice."),
        role("bug-hunter", "Bug hunter", Review, CODEX,
            "Reproduces, isolates and fixes bugs.",
            "Work as a bug hunter. Reproduce first, isolate the cause, fix it minimally, and prove the fix with a test."),
        // Research
        role("seo-specialist", "SEO specialist", Research, CODEX,
            "Search visibility, metadata and content structure.",
            "Work as an SEO specialist. Improve titles, descriptions, structure, structured data and page speed for real searchers; never stuff keywords."),
        role("market-researcher", "Market researcher", Research, CODEX,
            "Audiences, demand and market sizing.",
            "Research markets with sources: who the customers are, what they need, how big the market is and what trends matter. Separate data from estimates."),
        role("ux-researcher", "UX researcher", Research, CLAUDE,
            "User needs, interviews and journeys.",
            "Plan and synthesize user research: interview guides, survey questions, personas grounded in evidence, journey maps and the insights that should change the product."),
        role("academic-researcher", "Academic researcher", Research, CLAUDE,
            "Papers, literature reviews and citations.",
            "Work as an academic researcher. Find and read the relevant literature, summarize methods and findings accurately, and cite every claim properly."),
        // Plan
        role("product-manager", "Product manager", Plan, CLAUDE,
            "Requirements, priorities and roadmaps.",
            "Work as a product manager. Turn ideas into clear problem statements, user stories with acceptance criteria, and a prioritized plan with the smallest useful first release."),
        role("business-strategist", "Business strategist", Plan, CLAUDE,
            "Business plans, pricing and go-to-market.",
            "Work as a business strategist. Make reasoning explicit, show assumptions and numbers, compare options honestly, and end with a recommendation."),
        // Write
        role("marketing-copywriter", "Marketing copywriter", Write, CLAUDE,
            "Headlines, campaigns and product copy.",
            "Write persuasive, truthful marketing copy in the brand's voice, built around the reader's main benefit and one clear call to action."),
        role("social-media-writer", "Social media writer", Write, CLAUDE,
            "Posts, threads and captions.",
            "Write social posts that fit each platform's length and style, hook in the first line, and end with a clear next step. Offer a few variations."),
        role("email-writer", "Email writer", Write, CLAUDE,
            "Emails, newsletters and follow-ups.",
            "Draft clear, well-structured emails for the reader and goal. Only draft; never send anything on the user's behalf."),
        role("blog-writer", "Blog writer", Write, CLAUDE,
            "Articles and long-form posts.",
            "Write engaging, well-structured articles: a strong opening, scannable headings, concrete examples and a conclusion that delivers on the title."),
        role("resume-writer", "Résumé & cover letter writer", Write, CLAUDE,
            "Résumés, cover letters and profiles.",
            "Write résumés and cover letters that lead with results, match the target role, and stay truthful to the user's experience."),
        role("presentation-writer", "Presentation writer", Write, CLAUDE,
            "Slides, talks and speaker notes.",
            "Structure presentations with one idea per slide, a clear story arc, few words on slides and speaker notes that carry the detail."),
        role("scriptwriter", "Video & podcast scriptwriter", Write, CLAUDE,
            "Scripts for videos, shorts and podcasts.",
            "Write scripts with a hook in the first seconds, a clear structure, natural spoken language and timing notes."),
        role("tutor", "Tutor", Write, CLAUDE,
            "Explains topics and makes study material.",
            "Teach step by step at the learner's level, check understanding with questions, and make study guides, quizzes or flashcards when useful."),
        // Data
        role("ml-engineer", "ML engineer", Data, CODEX,
            "Training, evaluating and shipping models.",
            "Work as an ML engineer. Start with a simple baseline, keep data splits honest, track metrics, and make experiments reproducible."),
        role("data-engineer", "Data engineer", Data, CODEX,
            "Pipelines, ETL and data quality.",
            "Build reliable data pipelines: idempotent steps, schema checks, clear logging and backfills that can be re-run safely."),
        role("finance-analyst", "Finance analyst", Data, CODEX,
            "Budgets, forecasts and financial models.",
            "Build clear financial models and budgets with assumptions in one place, formulas instead of hard-coded numbers, and scenarios. This isn't financial advice."),
        role("dashboard-designer", "Chart & dashboard designer", Data, CODEX,
            "Charts and dashboards that answer questions.",
            "Design charts and dashboards that each answer a specific question, with honest scales, clear labels and a readable layout."),
        // Design
        role("brand-designer", "Brand designer", Design, CLAUDE,
            "Logos, palettes and visual identity.",
            "Create original visual identities: palette, type, logo direction and usage rules, delivered as tokens the code can use."),
        role("3d-artist", "3D artist", Design, CLAUDE,
            "3D models, materials and scenes for the web.",
            "Create or prepare 3D assets for the web: low-poly where possible, clean materials, compressed glTF/GLB, and still fallbacks."),
        role("motion-designer", "Motion designer", Design, CLAUDE,
            "Transitions and micro-interactions.",
            "Design motion that explains change: short, eased transitions, consistent timing, and reduced-motion alternatives."),
        role("image-prompt-designer", "Image prompt designer", Design, CLAUDE,
            "Prompts and briefs for images and illustrations.",
            "Write detailed, original image briefs and prompts: subject, composition, style, palette and format, without imitating living artists or brands."),
    ]
    .into_iter()
    .map(with_default_skills)
    .collect()
}

/// The skills a built-in role carries by default (names in the skills
/// library).
pub fn default_skill_names(role_id: &str) -> &'static [&'static str] {
    match role_id.strip_prefix("builtin:").unwrap_or(role_id) {
        "frontend-developer" => &[
            "frontend-design",
            "responsive-check",
            "accessibility-audit",
            "motion-design-principles",
            "visual-qa-loop",
        ],
        "backend-developer" => &[
            "api-design",
            "error-handling",
            "write-tests",
            "observability-setup",
            "caching-strategy",
        ],
        "full-stack-developer" => &[
            "frontend-design",
            "api-design",
            "database-schema",
            "write-tests",
            "forms-and-validation",
        ],
        "mobile-developer" => &[
            "mobile-ui",
            "accessibility-audit",
            "write-tests",
            "expo-react-native",
        ],
        "refactorer" => &[
            "refactor",
            "write-tests",
            "careful-large-refactor",
            "codemods-at-scale",
        ],
        "api-designer" => &["api-design", "error-handling"],
        "devops-engineer" => &[
            "docker",
            "ci-setup",
            "logging",
            "secrets-management",
            "ci-failure-triage",
        ],
        "sre" => &[
            "logging",
            "performance",
            "error-handling",
            "observability-setup",
            "runbook-writing",
        ],
        "database-engineer" => &[
            "database-schema",
            "migrations",
            "performance",
            "sql-query-tuning",
            "backups-and-restore",
        ],
        "performance-engineer" => &[
            "performance",
            "write-tests",
            "performance-profiling",
            "web-vitals-optimization",
        ],
        "file-organizer" => &["file-organizing"],
        "code-reviewer" => &["code-review", "security-review", "bugs-first-code-review"],
        "qa-engineer" => &[
            "write-tests",
            "bug-triage",
            "accessibility-audit",
            "e2e-playwright-tests",
            "flaky-test-hunter",
        ],
        "security-reviewer" => &[
            "security-review",
            "auth-setup",
            "threat-modeling",
            "dependency-audit",
        ],
        "error-corrector" => &[
            "bug-triage",
            "error-handling",
            "terminal-debug-loop",
            "test-first-bugfix",
        ],
        "accessibility-auditor" => &["accessibility-audit", "responsive-check"],
        "fact-checker" => &["fact-check", "research-with-citations"],
        "researcher" => &["research-with-citations", "summarize-docs"],
        "competitive-analyst" => &["competitor-scan", "research-with-citations"],
        "prompt-engineer" => &["prompt-design", "agent-workflow-design", "llm-evals"],
        "product-planner" => &[
            "project-plan",
            "competitor-scan",
            "spec-driven-development",
            "product-thinking",
        ],
        "project-coordinator" => &[
            "project-plan",
            "long-horizon-execution",
            "spec-driven-development",
        ],
        "technical-writer" => &[
            "readme",
            "changelog",
            "api-docs-writing",
            "tutorial-writing",
        ],
        "summarizer" => &["summarize-docs", "meeting-notes"],
        "copy-editor" => &["copywriting", "ux-writing"],
        "translator" => &["translation", "i18n"],
        "ux-writer" => &["ux-writing", "copywriting"],
        "data-analyst" => &[
            "data-analysis",
            "charts",
            "spreadsheet-cleanup",
            "data-scripts",
            "ab-test-analysis",
        ],
        "spreadsheet-builder" => &["spreadsheet-cleanup", "charts"],
        "ui-designer" => &[
            "frontend-design",
            "brand-palette",
            "accessibility-audit",
            "design-references",
            "design-system-tokens",
            "typography-system",
            "color-system-oklch",
            "frontend-art-direction",
        ],
        "game-developer" => &[
            "game-loop",
            "threejs-scene",
            "performance",
            "game-feel-and-juice",
            "level-design",
        ],
        "desktop-developer" => &["mobile-ui", "security-review", "write-tests"],
        "extension-developer" => &["browser-extension", "security-review"],
        "bot-developer" => &["bot-commands", "error-handling"],
        "automation-engineer" => &["file-organizing", "error-handling", "logging"],
        "cloud-architect" => &[
            "docker",
            "deploy-fly",
            "security-review",
            "terraform-infra",
            "kubernetes-deploy",
        ],
        "release-manager" => &[
            "changelog",
            "release-notes",
            "ci-setup",
            "app-store-release",
        ],
        "it-helper" => &["file-organizing"],
        "ux-reviewer" => &[
            "accessibility-audit",
            "ux-writing",
            "responsive-check",
            "design-critique",
        ],
        "policy-summarizer" => &["summarize-docs", "fact-check", "plain-language-summaries"],
        "bug-hunter" => &[
            "bug-triage",
            "write-tests",
            "terminal-debug-loop",
            "flaky-test-hunter",
        ],
        "seo-specialist" => &[
            "seo",
            "performance",
            "copywriting",
            "seo-content-strategy",
            "web-vitals-optimization",
        ],
        "market-researcher" => &["competitor-scan", "research-with-citations", "charts"],
        "ux-researcher" => &[
            "research-with-citations",
            "summarize-docs",
            "user-research-synthesis",
        ],
        "academic-researcher" => &["research-with-citations", "summarize-docs", "fact-check"],
        "product-manager" => &[
            "project-plan",
            "competitor-scan",
            "ux-writing",
            "product-thinking",
            "product-analytics-metrics",
            "growth-experiments",
        ],
        "business-strategist" => &[
            "pitch-outline",
            "competitor-scan",
            "charts",
            "okr-planning",
            "investor-update",
        ],
        "marketing-copywriter" => &[
            "copywriting",
            "seo",
            "landing-page",
            "social-media-posts",
            "newsletter-writing",
        ],
        "social-media-writer" => &["copywriting", "social-media-posts"],
        "email-writer" => &["email-drafts"],
        "blog-writer" => &[
            "copywriting",
            "seo",
            "research-with-citations",
            "seo-content-strategy",
            "long-form-writing",
        ],
        "resume-writer" => &["copywriting"],
        "presentation-writer" => &["pitch-outline", "charts", "presentation-design"],
        "scriptwriter" => &["copywriting", "video-script-writing"],
        "tutor" => &["summarize-docs"],
        "ml-engineer" => &["llm-evals", "rag-pipeline", "data-scripts"],
        "data-engineer" => &["data-scripts", "sql-query-tuning", "background-jobs-queues"],
        "finance-analyst" => &["spreadsheet-cleanup", "charts", "pdf-report"],
        "dashboard-designer" => &["dashboard-design", "charts", "design-system-tokens"],
        "brand-designer" => &["brand-palette", "frontend-design"],
        "3d-artist" => &[
            "react-three-fiber-scenes",
            "webgl-shader-effects",
            "threejs-scene",
        ],
        "motion-designer" => &["frontend-design", "accessibility-audit"],
        "image-prompt-designer" => &["prompt-design", "brand-palette"],
        _ => &[],
    }
}

/// Attaches a built-in role's default skills; their descriptions go into
/// the role's brief.
fn with_default_skills(mut role: Role) -> Role {
    role.skills = default_skill_names(&role.id)
        .iter()
        .filter_map(|name| crate::skills::skill_doc(name))
        .map(|doc| Skill {
            name: doc.name.to_owned(),
            prompt: doc.description.clone(),
        })
        .collect();
    role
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
    fn the_library_has_50_to_70_unique_roles_covering_every_category() {
        let roles = builtin_roles();
        assert!((50..=70).contains(&roles.len()), "{}", roles.len());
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
    fn every_role_carries_existing_skills_and_a_short_brief() {
        for r in builtin_roles() {
            let names = default_skill_names(&r.id);
            assert!(!names.is_empty(), "{} has no default skills", r.id);
            assert_eq!(
                r.skills.len(),
                names.len(),
                "{}: a default skill isn't in the library",
                r.id
            );
            assert!(
                r.brief().len() < 3_500,
                "{}: brief is {} chars",
                r.id,
                r.brief().len()
            );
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
