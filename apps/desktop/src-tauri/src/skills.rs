//! Skills in projects, in the open Agent Skills format: one folder per
//! skill with a `SKILL.md`, written to `.agents/skills/` (read by Codex) and
//! `.claude/skills/` (read by Claude Code), so both agents load the same
//! playbooks natively.

use continuum_core::skills::{Target, MAX_PER_AGENT};
use continuum_storage::Store;
use std::path::Path;

/// Where each agent looks for a project's skills.
pub const SKILL_DIRS: [&str; 2] = [".agents/skills", ".claude/skills"];

/// The folder each agent reads, with its agent id.
const AGENT_DIRS: [(&str, &str); 2] = [
    ("codex", ".agents/skills"),
    ("claude-code", ".claude/skills"),
];

/// A skill ready to write into a project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillFile {
    pub name: String,
    pub md: String,
    pub target: Target,
}

/// `names` without repeats, in first-seen order (earlier names win the
/// per-agent cap).
pub fn ordered(names: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for n in names {
        if !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

/// A skill name as the standard allows: lowercase letters, digits and
/// dashes, at most 64 characters.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// The default skills of a built-in role.
pub fn role_defaults(role_id: &str) -> Vec<String> {
    continuum_core::role::builtin_roles()
        .into_iter()
        .find(|r| r.id == role_id)
        .map(|r| {
            r.skills
                .into_iter()
                .map(|s| s.name)
                .filter(|n| valid_name(n))
                .collect()
        })
        .unwrap_or_default()
}

/// The full `SKILL.md` of a built-in skill, if there is one by that name.
pub fn builtin_skill(name: &str) -> Option<String> {
    continuum_core::skills::skill_doc(name).map(|d| d.body.to_owned())
}

/// `SKILL.md` text for a skill the user wrote.
pub fn custom_skill_md(name: &str, description: &str, body: &str) -> String {
    let description = description.replace(['\n', '\r'], " ");
    format!(
        "---\nname: {name}\ndescription: {}\n---\n\n{}\n",
        description.trim(),
        body.trim()
    )
}

/// The skill for each name that exists (built-in first, then the user's
/// own, which are for both agents), in the order given.
pub fn files_for(store: &Store, names: &[String]) -> Vec<SkillFile> {
    let custom = store.custom_skills().unwrap_or_default();
    names
        .iter()
        .filter(|n| valid_name(n))
        .filter_map(|n| {
            if let Some(doc) = continuum_core::skills::skill_doc(n) {
                return Some(SkillFile {
                    name: n.clone(),
                    md: doc.body.to_owned(),
                    target: doc.target,
                });
            }
            custom.iter().find(|c| &c.name == n).map(|c| SkillFile {
                name: n.clone(),
                md: custom_skill_md(&c.name, &c.description, &c.body),
                target: Target::Both,
            })
        })
        .collect()
}

/// Writes skills into a project, each into the folder of every agent it's
/// for, at most [`MAX_PER_AGENT`] per agent (earlier skills first).
/// Returns how many skills were written for at least one agent.
pub fn install(root: &Path, files: &[SkillFile]) -> usize {
    let mut count = 0;
    let mut per_agent = [
        installed_in(root, AGENT_DIRS[0].1),
        installed_in(root, AGENT_DIRS[1].1),
    ];
    for f in files {
        if !valid_name(&f.name) {
            continue;
        }
        let mut wrote = false;
        for (i, (agent, dir)) in AGENT_DIRS.iter().enumerate() {
            if !f.target.includes(agent) {
                continue;
            }
            let folder = root.join(dir).join(&f.name);
            let present = folder.join("SKILL.md").is_file();
            if !present && per_agent[i] >= MAX_PER_AGENT {
                continue;
            }
            if std::fs::create_dir_all(&folder).is_ok()
                && std::fs::write(folder.join("SKILL.md"), &f.md).is_ok()
            {
                wrote = true;
                if !present {
                    per_agent[i] += 1;
                }
            }
        }
        if wrote {
            count += 1;
        }
    }
    count
}

fn installed_in(root: &Path, dir: &str) -> usize {
    std::fs::read_dir(root.join(dir))
        .map(|d| {
            d.flatten()
                .filter(|e| e.path().join("SKILL.md").is_file())
                .count()
        })
        .unwrap_or(0)
}

/// Removes a skill from a project (both agents' folders).
pub fn uninstall(root: &Path, name: &str) -> std::io::Result<()> {
    if !valid_name(name) {
        return Ok(());
    }
    for dir in SKILL_DIRS {
        let folder = root.join(dir).join(name);
        if folder.join("SKILL.md").is_file() {
            std::fs::remove_dir_all(&folder)?;
        }
    }
    Ok(())
}

/// The skills a project has, by folder name.
pub fn installed(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = SKILL_DIRS
        .iter()
        .filter_map(|d| std::fs::read_dir(root.join(d)).ok())
        .flatten()
        .flatten()
        .filter(|e| e.path().join("SKILL.md").is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| valid_name(n))
        .collect();
    names.sort();
    names.dedup();
    names
}

// ---------------------------------------------------------------- commands

use crate::state::AppState;
use continuum_core::ProjectId;
use serde::Serialize;
use tauri::State;

type CmdResult<T> = Result<T, String>;

/// A skill as the SKILLS drawer shows it.
#[derive(Serialize)]
pub struct SkillInfo {
    name: String,
    description: String,
    category: String,
    builtin: bool,
    /// `both`, `claude` or `codex`: which agents get it.
    target: &'static str,
    /// For the user's own skills: its id, to edit or delete it.
    id: Option<String>,
}

/// Every skill: the built-in library, then the user's own.
#[tauri::command]
pub fn skill_catalog(state: State<'_, AppState>) -> CmdResult<Vec<SkillInfo>> {
    let mut out: Vec<SkillInfo> = builtin_catalog();
    out.extend(
        state
            .store
            .custom_skills()
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|c| SkillInfo {
                name: c.name,
                description: c.description,
                category: "yours".into(),
                builtin: false,
                target: Target::Both.label(),
                id: Some(c.id),
            }),
    );
    Ok(out)
}

fn builtin_catalog() -> Vec<SkillInfo> {
    continuum_core::skills::builtin_skills()
        .iter()
        .map(|d| SkillInfo {
            name: d.name.to_owned(),
            description: d.description.clone(),
            category: d.category.to_owned(),
            builtin: true,
            target: d.target.label(),
            id: None,
        })
        .collect()
}

fn project_root(state: &AppState, project_id: &str) -> CmdResult<std::path::PathBuf> {
    state
        .store
        .project(&ProjectId::new(project_id))
        .map(|p| p.root)
        .map_err(|_| "That project no longer exists.".to_owned())
}

/// The skills installed in a project.
#[tauri::command]
pub fn project_skills(state: State<'_, AppState>, project_id: String) -> CmdResult<Vec<String>> {
    Ok(installed(&project_root(&state, &project_id)?))
}

/// Turns a skill on (writes it for both agents) or off in a project.
#[tauri::command]
pub fn set_project_skill(
    state: State<'_, AppState>,
    project_id: String,
    name: String,
    on: bool,
) -> CmdResult<Vec<String>> {
    let root = project_root(&state, &project_id)?;
    if !valid_name(&name) {
        return Err("That isn't a valid skill name.".into());
    }
    if on {
        let files = files_for(&state.store, std::slice::from_ref(&name));
        if files.is_empty() {
            return Err(format!("There's no skill called {name}."));
        }
        install(&root, &files);
    } else {
        uninstall(&root, &name).map_err(|e| e.to_string())?;
    }
    Ok(installed(&root))
}

/// Creates or replaces one of the user's own skills.
#[tauri::command]
pub fn save_custom_skill(
    state: State<'_, AppState>,
    name: String,
    description: String,
    body: String,
) -> CmdResult<()> {
    let name = name.trim().to_lowercase().replace(' ', "-");
    if !valid_name(&name) {
        return Err("Use lowercase letters, digits and dashes for the name (at most 64).".into());
    }
    if builtin_skill(&name).is_some() {
        return Err(format!("{name} is a built-in skill; pick another name."));
    }
    let description = crate::validate::text("Description", &description, 1024, true)?;
    let body = crate::validate::text("Instructions", &body, 20_000, true)?;
    state
        .store
        .save_custom_skill(&name, &description, &body)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_custom_skill(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    state
        .store
        .delete_custom_skill(&id)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_skills_and_role_defaults_resolve() {
        assert!(builtin_skill("seo").unwrap().starts_with("---\nname: seo"));
        let defaults = role_defaults("builtin:frontend-developer");
        assert!(defaults.contains(&"frontend-design".to_owned()));
        assert!(role_defaults("custom:x").is_empty());
    }

    #[test]
    fn skills_install_for_both_agents_and_come_off_again() {
        let dir = tempfile::tempdir().unwrap();
        let files = vec![
            SkillFile {
                name: "seo".to_owned(),
                md: custom_skill_md("seo", "Search\nfriendly", "Do it."),
                target: Target::Both,
            },
            SkillFile {
                name: "../escape".to_owned(),
                md: "x".to_owned(),
                target: Target::Both,
            },
        ];
        assert_eq!(install(dir.path(), &files), 1, "bad names are skipped");
        let md = std::fs::read_to_string(dir.path().join(".agents/skills/seo/SKILL.md")).unwrap();
        assert!(md.starts_with("---\nname: seo\ndescription: Search friendly\n---"));
        assert!(dir.path().join(".claude/skills/seo/SKILL.md").is_file());
        assert_eq!(installed(dir.path()), vec!["seo".to_owned()]);
        uninstall(dir.path(), "seo").unwrap();
        assert!(installed(dir.path()).is_empty());
        assert!(!dir.path().parent().unwrap().join("escape").exists());
    }

    #[test]
    fn each_agent_gets_only_its_skills_and_at_most_the_cap() {
        let dir = tempfile::tempdir().unwrap();
        let store = continuum_storage::Store::open_in_memory(std::sync::Arc::new(
            continuum_core::ManualClock::new(0),
        ))
        .unwrap();
        let files = files_for(
            &store,
            &ordered(
                [
                    "final-self-review",
                    "precise-patch-edits",
                    "design-references",
                    "final-self-review",
                ]
                .map(String::from),
            ),
        );
        assert_eq!(files.len(), 3, "repeats are dropped");
        install(dir.path(), &files);
        let has = |dir_name: &str, skill: &str| {
            dir.path()
                .join(dir_name)
                .join(skill)
                .join("SKILL.md")
                .is_file()
        };
        assert!(
            has(".claude/skills", "final-self-review")
                && !has(".agents/skills", "final-self-review")
        );
        assert!(
            has(".agents/skills", "precise-patch-edits")
                && !has(".claude/skills", "precise-patch-edits")
        );
        assert!(
            has(".agents/skills", "design-references")
                && has(".claude/skills", "design-references")
        );
        // The cap: far more skills than fit, and each folder stops at it.
        let all: Vec<String> = continuum_core::skills::builtin_skills()
            .iter()
            .map(|d| d.name.to_owned())
            .collect();
        install(dir.path(), &files_for(&store, &all));
        for d in SKILL_DIRS {
            let n = std::fs::read_dir(dir.path().join(d)).unwrap().count();
            assert_eq!(n, MAX_PER_AGENT, "{d}");
        }
    }
}
