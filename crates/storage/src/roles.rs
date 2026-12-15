//! Custom roles and command-center seats.
//!
//! A seat is one agent screen in the command center: a provider (`codex` or
//! `claude-code`), an optional role, and a position. Several seats can use
//! the same provider; each runs its own tasks in parallel.

use crate::{Result, Store, StoreError};
use continuum_core::generate_id;
use continuum_core::role::{builtin_role, Role, RoleCategory, Skill};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seat {
    pub id: String,
    pub label: String,
    pub agent: String,
    pub role_id: Option<String>,
    pub position: i64,
    /// The model and effort this screen runs with (`None`: the agent's
    /// default).
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
}

impl Seat {
    pub fn model_pick(&self) -> continuum_core::models::ModelPick {
        continuum_core::models::ModelPick {
            model: self.model.clone(),
            effort: self.effort.clone(),
        }
    }
}

/// What the user enters to create or edit a role.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleDraft {
    pub name: String,
    pub category: RoleCategory,
    pub summary: String,
    pub instructions: String,
    #[serde(default)]
    pub skills: Vec<Skill>,
    pub suggested_agent: String,
}

pub const MAX_SEATS: usize = 12;

fn category_text(c: RoleCategory) -> Result<String> {
    Ok(serde_json::to_value(c)?
        .as_str()
        .unwrap_or("build")
        .to_owned())
}

fn role_from_row(row: &Row<'_>) -> rusqlite::Result<Role> {
    let category: String = row.get(2)?;
    let skills: String = row.get(5)?;
    Ok(Role {
        id: row.get(0)?,
        name: row.get(1)?,
        category: serde_json::from_value(serde_json::Value::String(category))
            .unwrap_or(RoleCategory::Build),
        summary: row.get(3)?,
        instructions: row.get(4)?,
        skills: serde_json::from_str(&skills).unwrap_or_default(),
        suggested_agent: row.get(6)?,
        builtin: false,
    })
}

fn seat_from_row(row: &Row<'_>) -> rusqlite::Result<Seat> {
    Ok(Seat {
        id: row.get(0)?,
        label: row.get(1)?,
        agent: row.get(2)?,
        role_id: row.get(3)?,
        position: row.get(4)?,
        model: row.get(5)?,
        effort: row.get(6)?,
    })
}

const ROLE_COLUMNS: &str =
    "id, name, category, summary, instructions, skills_json, suggested_agent";

impl Store {
    // ------------------------------------------------------------------ roles

    pub fn custom_roles(&self) -> Result<Vec<Role>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(&format!(
            "SELECT {ROLE_COLUMNS} FROM custom_roles WHERE deleted_at IS NULL ORDER BY name"
        ))?;
        let rows = stmt.query_map([], role_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// A built-in or (not deleted) custom role.
    pub fn role(&self, id: &str) -> Result<Option<Role>> {
        if let Some(r) = builtin_role(id) {
            return Ok(Some(r));
        }
        let conn = self.conn()?;
        Ok(conn
            .query_row(
                &format!(
                    "SELECT {ROLE_COLUMNS} FROM custom_roles WHERE id = ?1 AND deleted_at IS NULL"
                ),
                params![id],
                role_from_row,
            )
            .optional()?)
    }

    /// Creates a custom role, or updates one when `id` names an existing
    /// custom role. Built-in roles can't be changed (copy one instead).
    pub fn save_custom_role(&self, id: Option<&str>, draft: &RoleDraft) -> Result<Role> {
        let now = self.now();
        let category = category_text(draft.category)?;
        let skills = serde_json::to_string(&draft.skills)?;
        let id = match id {
            Some(id) if id.starts_with("builtin:") => {
                return Err(StoreError::Corrupt("built-in roles can't be edited".into()))
            }
            Some(id) => {
                let n = self.conn()?.execute(
                    "UPDATE custom_roles SET name = ?2, category = ?3, summary = ?4, instructions = ?5,
                     skills_json = ?6, suggested_agent = ?7, updated_at = ?8
                     WHERE id = ?1 AND deleted_at IS NULL",
                    params![id, draft.name, category, draft.summary, draft.instructions, skills, draft.suggested_agent, now],
                )?;
                if n != 1 {
                    return Err(StoreError::Corrupt(format!("role {id} not found")));
                }
                id.to_owned()
            }
            None => {
                let id = format!("custom:{}", generate_id("role"));
                self.conn()?.execute(
                    "INSERT INTO custom_roles (id, name, category, summary, instructions, skills_json,
                     suggested_agent, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
                    params![id, draft.name, category, draft.summary, draft.instructions, skills, draft.suggested_agent, now],
                )?;
                id
            }
        };
        self.role(&id)?
            .ok_or_else(|| StoreError::Corrupt(format!("role {id} not found")))
    }

    /// Deletes a custom role. Seats using it go back to no role; tasks that
    /// already ran keep their record of it.
    pub fn delete_custom_role(&self, id: &str) -> Result<bool> {
        let now = self.now();
        let conn = self.conn()?;
        let n = conn.execute(
            "UPDATE custom_roles SET deleted_at = ?2 WHERE id = ?1 AND deleted_at IS NULL",
            params![id, now],
        )?;
        conn.execute(
            "UPDATE seats SET role_id = NULL WHERE role_id = ?1",
            params![id],
        )?;
        Ok(n == 1)
    }

    // ------------------------------------------------------------------ seats

    pub fn seats(&self) -> Result<Vec<Seat>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, label, agent, role_id, position, model, effort FROM seats
             WHERE removed_at IS NULL ORDER BY position, created_at",
        )?;
        let rows = stmt.query_map([], seat_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn seat(&self, id: &str) -> Result<Option<Seat>> {
        let conn = self.conn()?;
        Ok(conn
            .query_row(
                "SELECT id, label, agent, role_id, position, model, effort FROM seats WHERE id = ?1 AND removed_at IS NULL",
                params![id],
                seat_from_row,
            )
            .optional()?)
    }

    pub fn add_seat(&self, label: &str, agent: &str, role_id: Option<&str>) -> Result<Seat> {
        let count = self.seats()?.len();
        if count >= MAX_SEATS {
            return Err(StoreError::Corrupt(format!(
                "at most {MAX_SEATS} agent screens"
            )));
        }
        let id = generate_id("seat");
        let now = self.now();
        let position: i64 = self.conn()?.query_row(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM seats WHERE removed_at IS NULL",
            [],
            |r| r.get(0),
        )?;
        self.conn()?.execute(
            "INSERT INTO seats (id, label, agent, role_id, position, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, label, agent, role_id, position, now],
        )?;
        self.seat(&id)?
            .ok_or_else(|| StoreError::Corrupt("seat vanished".into()))
    }

    pub fn update_seat(
        &self,
        id: &str,
        label: &str,
        agent: &str,
        role_id: Option<&str>,
    ) -> Result<bool> {
        let n = self.conn()?.execute(
            "UPDATE seats SET label = ?2, agent = ?3, role_id = ?4 WHERE id = ?1 AND removed_at IS NULL",
            params![id, label, agent, role_id],
        )?;
        Ok(n == 1)
    }

    /// Sets the model and effort a screen runs with (`None` for the agent's
    /// default). The caller validates them.
    pub fn set_seat_model(
        &self,
        id: &str,
        pick: &continuum_core::models::ModelPick,
    ) -> Result<bool> {
        let n = self.conn()?.execute(
            "UPDATE seats SET model = ?2, effort = ?3 WHERE id = ?1 AND removed_at IS NULL",
            params![id, pick.model, pick.effort],
        )?;
        Ok(n == 1)
    }

    pub fn remove_seat(&self, id: &str) -> Result<bool> {
        let now = self.now();
        let n = self.conn()?.execute(
            "UPDATE seats SET removed_at = ?2 WHERE id = ?1 AND removed_at IS NULL",
            params![id, now],
        )?;
        Ok(n == 1)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use continuum_core::ManualClock;
    use std::sync::Arc;

    fn store() -> Store {
        Store::open_in_memory(Arc::new(ManualClock::new(1_000))).unwrap()
    }

    fn draft(name: &str) -> RoleDraft {
        RoleDraft {
            name: name.into(),
            category: RoleCategory::Research,
            summary: "s".into(),
            instructions: "Do research.".into(),
            skills: vec![Skill {
                name: "Cite".into(),
                prompt: "Cite sources.".into(),
            }],
            suggested_agent: "codex".into(),
        }
    }

    #[test]
    fn a_fresh_database_starts_with_a_codex_and_a_claude_screen() {
        let s = store();
        let seats = s.seats().unwrap();
        assert_eq!(seats.len(), 2);
        assert_eq!(seats[0].agent, "codex");
        assert_eq!(seats[1].agent, "claude-code");
    }

    #[test]
    fn custom_roles_round_trip_and_builtins_are_read_only() {
        let s = store();
        let r = s.save_custom_role(None, &draft("Market scout")).unwrap();
        assert!(r.id.starts_with("custom:") && !r.builtin);
        assert_eq!(r.skills[0].name, "Cite");
        let edited = s
            .save_custom_role(Some(&r.id), &draft("Market scout 2"))
            .unwrap();
        assert_eq!(edited.name, "Market scout 2");
        assert!(s
            .save_custom_role(Some("builtin:researcher"), &draft("x"))
            .is_err());
        assert!(s.role("builtin:researcher").unwrap().is_some());
        // Deleting a role clears it from seats.
        let seat = s.add_seat("Scout", "codex", Some(&r.id)).unwrap();
        assert!(s.delete_custom_role(&r.id).unwrap());
        assert_eq!(s.seat(&seat.id).unwrap().unwrap().role_id, None);
        assert!(s.role(&r.id).unwrap().is_none());
    }

    #[test]
    fn seats_can_be_added_changed_and_removed_with_a_limit() {
        let s = store();
        let a = s
            .add_seat("Claude 2", "claude-code", Some("builtin:devops-engineer"))
            .unwrap();
        assert_eq!(a.position, 2);
        assert!(s
            .update_seat(&a.id, "Ops", "claude-code", Some("builtin:sre"))
            .unwrap());
        assert_eq!(
            s.seat(&a.id).unwrap().unwrap().role_id.as_deref(),
            Some("builtin:sre")
        );
        assert!(s.remove_seat(&a.id).unwrap());
        assert!(s.seat(&a.id).unwrap().is_none());
        for i in 0..(MAX_SEATS - 2) {
            s.add_seat(&format!("s{i}"), "codex", None).unwrap();
        }
        assert!(s.add_seat("one too many", "codex", None).is_err());
    }
}
