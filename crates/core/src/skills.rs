//! The built-in skills library, in the open Agent Skills format.
//!
//! Each skill is a folder under `crates/core/skills/` holding a `SKILL.md`
//! with `name` and `description` frontmatter and a playbook body. Continuum
//! writes the skills a project uses into `.agents/skills/` (read by Codex)
//! and `.claude/skills/` (read by Claude Code), and built-in roles carry a
//! few by default (their descriptions go into the role's brief for desk and
//! team steps).
//!
//! A skill can be written for one agent: Claude-only skills use Claude
//! Code's tools (subagents, task lists, hooks) and go only to
//! `.claude/skills/`; Codex-only skills use Codex's (patches, terminal
//! loops, reviews) and go only to `.agents/skills/`. Each agent lists the
//! skills it has within a small part of its context, so a project gets only
//! the skills that fit it ([`MAX_PER_AGENT`] at most).

use std::sync::OnceLock;

/// Which agents a skill is written for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Both,
    /// Claude Code only (`.claude/skills/`).
    Claude,
    /// Codex only (`.agents/skills/`).
    Codex,
}

impl Target {
    pub fn label(self) -> &'static str {
        match self {
            Target::Both => "both",
            Target::Claude => "claude",
            Target::Codex => "codex",
        }
    }

    /// Whether `agent` (`codex` or `claude-code`) gets the skill.
    pub fn includes(self, agent: &str) -> bool {
        match self {
            Target::Both => true,
            Target::Claude => agent == "claude-code",
            Target::Codex => agent == "codex",
        }
    }
}

/// The most skills written for one agent in a project: each agent keeps a
/// list of its skills in context, so more would crowd out the work.
pub const MAX_PER_AGENT: usize = 24;

/// Skills every project gets for each agent: how that agent works best.
pub fn agent_defaults(agent: &str) -> &'static [&'static str] {
    match agent {
        "claude-code" => &["final-self-review", "long-horizon-execution"],
        "codex" => &[
            "precise-patch-edits",
            "test-first-bugfix",
            "bugs-first-code-review",
        ],
        _ => &[],
    }
}

/// One built-in skill.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillDoc {
    pub name: &'static str,
    /// A role category label in lowercase (`build`, `review`, …).
    pub category: &'static str,
    pub description: String,
    /// The whole `SKILL.md`, frontmatter included.
    pub body: &'static str,
    pub target: Target,
}

macro_rules! skill {
    ($name:literal, $category:literal) => {
        skill!($name, $category, Both)
    };
    ($name:literal, $category:literal, $target:ident) => {
        (
            $name,
            $category,
            Target::$target,
            include_str!(concat!("../skills/", $name, "/SKILL.md")),
        )
    };
}

static LIBRARY: &[(&str, &str, Target, &str)] = &[
    skill!("api-design", "build"),
    skill!("database-schema", "build"),
    skill!("migrations", "build"),
    skill!("auth-setup", "build"),
    skill!("payments-test-mode", "build"),
    skill!("i18n", "build"),
    skill!("error-handling", "build"),
    skill!("refactor", "build"),
    skill!("threejs-scene", "build"),
    skill!("game-loop", "build"),
    skill!("browser-extension", "build"),
    skill!("bot-commands", "build"),
    skill!("docker", "operate"),
    skill!("ci-setup", "operate"),
    skill!("deploy-vercel", "operate"),
    skill!("deploy-netlify", "operate"),
    skill!("deploy-fly", "operate"),
    skill!("analytics", "operate"),
    skill!("logging", "operate"),
    skill!("dependency-upgrade", "operate"),
    skill!("file-organizing", "operate"),
    skill!("responsive-check", "review"),
    skill!("accessibility-audit", "review"),
    skill!("write-tests", "review"),
    skill!("code-review", "review"),
    skill!("security-review", "review"),
    skill!("performance", "review"),
    skill!("fact-check", "review"),
    skill!("bug-triage", "review"),
    skill!("research-with-citations", "research"),
    skill!("competitor-scan", "research"),
    skill!("prompt-design", "plan"),
    skill!("project-plan", "plan"),
    skill!("pitch-outline", "plan"),
    skill!("meeting-notes", "plan"),
    skill!("readme", "write"),
    skill!("changelog", "write"),
    skill!("release-notes", "write"),
    skill!("summarize-docs", "write"),
    skill!("pdf-report", "write"),
    skill!("copywriting", "write"),
    skill!("ux-writing", "write"),
    skill!("email-drafts", "write"),
    skill!("translation", "write"),
    skill!("seo", "write"),
    skill!("spreadsheet-cleanup", "data"),
    skill!("data-analysis", "data"),
    skill!("charts", "data"),
    skill!("frontend-design", "design"),
    skill!("mobile-ui", "design"),
    skill!("brand-palette", "design"),
    skill!("landing-page", "design"),
    skill!("design-references", "design"),
    skill!("award-winning-web", "design"),
    skill!("design-system-tokens", "design"),
    skill!("typography-system", "design"),
    skill!("color-system-oklch", "design"),
    skill!("layout-composition", "design"),
    skill!("hero-and-first-screen", "design"),
    skill!("motion-design-principles", "design"),
    skill!("gsap-scroll-animations", "design"),
    skill!("motion-react-animations", "design"),
    skill!("css-scroll-driven-animations", "design"),
    skill!("view-transitions", "design"),
    skill!("text-animation", "design"),
    skill!("micro-interactions", "design"),
    skill!("webgl-shader-effects", "design"),
    skill!("react-three-fiber-scenes", "design"),
    skill!("svg-and-vector-animation", "design"),
    skill!("scroll-storytelling", "design"),
    skill!("animation-performance", "design"),
    skill!("tailwind-design-craft", "design"),
    skill!("component-library-shadcn", "design"),
    skill!("design-critique", "review"),
    skill!("figma-to-code", "design"),
    skill!("dashboard-design", "design"),
    skill!("brand-identity", "design"),
    skill!("loading-and-empty-states", "design"),
    skill!("creative-coding-canvas", "design"),
    skill!("email-design", "design"),
    skill!("parallel-subagent-research", "research", Claude),
    skill!("long-horizon-execution", "plan", Claude),
    skill!("architecture-design-doc", "plan", Claude),
    skill!("codebase-deep-map", "research", Claude),
    skill!("frontend-art-direction", "design", Claude),
    skill!("long-form-writing", "write", Claude),
    skill!("careful-large-refactor", "build", Claude),
    skill!("spec-driven-development", "plan", Claude),
    skill!("agent-workflow-design", "plan", Claude),
    skill!("hooks-and-automation", "operate", Claude),
    skill!("document-craft", "write", Claude),
    skill!("final-self-review", "review", Claude),
    skill!("product-thinking", "plan", Claude),
    skill!("teaching-and-explaining", "write", Claude),
    skill!("precise-patch-edits", "build", Codex),
    skill!("terminal-debug-loop", "review", Codex),
    skill!("test-first-bugfix", "review", Codex),
    skill!("bugs-first-code-review", "review", Codex),
    skill!("ci-failure-triage", "operate", Codex),
    skill!("type-error-sweep", "build", Codex),
    skill!("codemods-at-scale", "build", Codex),
    skill!("performance-profiling", "review", Codex),
    skill!("sql-query-tuning", "data", Codex),
    skill!("log-forensics", "data", Codex),
    skill!("shell-script-safety", "operate", Codex),
    skill!("dependency-audit", "review", Codex),
    skill!("flaky-test-hunter", "review", Codex),
    skill!("api-client-from-openapi", "build", Codex),
    skill!("data-scripts", "data", Codex),
    skill!("git-history-forensics", "research", Codex),
    skill!("dev-environment-repro", "operate", Codex),
    skill!("visual-qa-loop", "review"),
    skill!("e2e-playwright-tests", "review"),
    skill!("react-performance", "build"),
    skill!("nextjs-app-router", "build"),
    skill!("state-management", "build"),
    skill!("forms-and-validation", "build"),
    skill!("web-vitals-optimization", "review"),
    skill!("pwa-offline", "build"),
    skill!("graphql-api", "build"),
    skill!("realtime-websockets", "build"),
    skill!("background-jobs-queues", "build"),
    skill!("caching-strategy", "build"),
    skill!("rate-limiting-and-abuse", "build"),
    skill!("file-uploads-storage", "build"),
    skill!("search-indexing", "build"),
    skill!("webhooks-integration", "build"),
    skill!("feature-flags", "build"),
    skill!("observability-setup", "operate"),
    skill!("rag-pipeline", "data"),
    skill!("llm-evals", "review"),
    skill!("mcp-server-builder", "build"),
    skill!("expo-react-native", "build"),
    skill!("swiftui-app", "build"),
    skill!("flutter-app", "build"),
    skill!("app-store-release", "operate"),
    skill!("kubernetes-deploy", "operate"),
    skill!("terraform-infra", "operate"),
    skill!("secrets-management", "operate"),
    skill!("backups-and-restore", "operate"),
    skill!("threat-modeling", "review"),
    skill!("game-feel-and-juice", "design"),
    skill!("api-docs-writing", "write"),
    skill!("tutorial-writing", "write"),
    skill!("runbook-writing", "operate"),
    skill!("user-research-synthesis", "research"),
    skill!("pricing-page", "design"),
    skill!("onboarding-flow", "design"),
    skill!("growth-experiments", "plan"),
    skill!("ab-test-analysis", "data"),
    skill!("seo-content-strategy", "write"),
    skill!("social-media-posts", "write"),
    skill!("newsletter-writing", "write"),
    skill!("investor-update", "write"),
    skill!("plain-language-summaries", "write"),
    skill!("product-analytics-metrics", "data"),
    skill!("forecasting-basics", "data"),
    skill!("okr-planning", "plan"),
    skill!("customer-support-replies", "write"),
    skill!("case-study-writing", "write"),
    skill!("presentation-design", "design"),
    skill!("video-script-writing", "write"),
    skill!("multiplayer-netcode", "build"),
    skill!("level-design", "design"),
];

/// Reads `name` and `description` from a `SKILL.md`'s frontmatter.
pub fn frontmatter(md: &str) -> Option<(String, String)> {
    let rest = md.strip_prefix("---\n")?;
    let end = rest.find("\n---")?;
    let mut name = None;
    let mut description = None;
    for line in rest[..end].lines() {
        if let Some((key, value)) = line.split_once(':') {
            let value = value.trim().trim_matches('"').to_owned();
            match key.trim() {
                "name" => name = Some(value),
                "description" => description = Some(value),
                _ => {}
            }
        }
    }
    Some((name?, description?))
}

/// Every built-in skill, in library order.
pub fn builtin_skills() -> &'static [SkillDoc] {
    static PARSED: OnceLock<Vec<SkillDoc>> = OnceLock::new();
    PARSED.get_or_init(|| {
        LIBRARY
            .iter()
            .map(|(name, category, target, body)| SkillDoc {
                name,
                category,
                description: frontmatter(body).map(|(_, d)| d).unwrap_or_default(),
                body,
                target: *target,
            })
            .collect()
    })
}

pub fn skill_doc(name: &str) -> Option<&'static SkillDoc> {
    builtin_skills().iter().find(|s| s.name == name)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_skill_follows_the_agent_skills_format() {
        let skills = builtin_skills();
        assert!(skills.len() >= 160, "{}", skills.len());
        let mut names = HashSet::new();
        for s in skills {
            let (name, description) =
                frontmatter(s.body).unwrap_or_else(|| panic!("{} has no frontmatter", s.name));
            assert_eq!(name, s.name, "the name matches the folder");
            assert!(names.insert(name.clone()), "{name} twice");
            assert!(
                name.len() <= 64
                    && name
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            );
            assert!(
                !description.is_empty() && description.len() <= 1024,
                "{name}"
            );
            // Reserved by Anthropic's skill rules.
            assert!(
                !name.contains("claude") && !name.contains("anthropic"),
                "{name}"
            );
            assert!(
                s.body.lines().count() >= 10,
                "{name} is too short to be a playbook"
            );
            assert!(
                ["build", "operate", "review", "research", "plan", "write", "data", "design"]
                    .contains(&s.category),
                "{name}"
            );
        }
    }

    #[test]
    fn each_agent_has_its_own_skills_and_defaults_that_exist() {
        let claude = builtin_skills()
            .iter()
            .filter(|s| s.target == Target::Claude)
            .count();
        let codex = builtin_skills()
            .iter()
            .filter(|s| s.target == Target::Codex)
            .count();
        assert!(claude >= 10 && codex >= 10, "{claude} / {codex}");
        for agent in ["claude-code", "codex"] {
            for name in agent_defaults(agent) {
                let doc = skill_doc(name).unwrap_or_else(|| panic!("{name}"));
                assert!(doc.target.includes(agent), "{name} isn't for {agent}");
            }
        }
        assert!(Target::Claude.includes("claude-code") && !Target::Claude.includes("codex"));
        assert!(Target::Both.includes("codex"));
    }

    #[test]
    fn skills_never_tell_agents_to_use_real_money_or_ship_on_their_own() {
        for s in builtin_skills() {
            let text = s.body.to_lowercase();
            assert!(
                !text.contains("live key") || text.contains("never"),
                "{}",
                s.name
            );
            if s.name.starts_with("deploy-") {
                assert!(
                    text.contains("without the user"),
                    "{} must wait for the user",
                    s.name
                );
            }
        }
        assert!(skill_doc("payments-test-mode")
            .expect("payments-test-mode")
            .body
            .contains("test mode"));
    }
}
