//! The built-in skills library, in the open Agent Skills format.
//!
//! Each skill is a folder under `crates/core/skills/` holding a `SKILL.md`
//! with `name` and `description` frontmatter and a playbook body. Continuum
//! writes the skills a project uses into `.agents/skills/` (read by Codex)
//! and `.claude/skills/` (read by Claude Code), and built-in roles carry a
//! few by default (their descriptions go into the role's brief for desk and
//! team steps).

use std::sync::OnceLock;

/// One built-in skill.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillDoc {
    pub name: &'static str,
    /// A role category label in lowercase (`build`, `review`, …).
    pub category: &'static str,
    pub description: String,
    /// The whole `SKILL.md`, frontmatter included.
    pub body: &'static str,
}

macro_rules! skill {
    ($name:literal, $category:literal) => {
        (
            $name,
            $category,
            include_str!(concat!("../skills/", $name, "/SKILL.md")),
        )
    };
}

static LIBRARY: &[(&str, &str, &str)] = &[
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
            .map(|(name, category, body)| SkillDoc {
                name,
                category,
                description: frontmatter(body).map(|(_, d)| d).unwrap_or_default(),
                body,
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
        assert!(skills.len() >= 50, "{}", skills.len());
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
