//! App settings and the user's own skills.

use crate::{Result, Store, StoreError};
use continuum_core::generate_id;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

/// A skill the user wrote: written into projects as
/// `.agents/skills/<name>/SKILL.md` and `.claude/skills/<name>/SKILL.md`,
/// like the built-in ones.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomSkill {
    pub id: String,
    pub name: String,
    pub description: String,
    pub body: String,
}

/// Where the token minimizer keeps what it learned.
const TOKEN_MODEL_KEY: &str = "token_model";

impl Store {
    /// What the token minimizer has learned (defaults if nothing yet).
    pub fn token_model(&self) -> continuum_core::tokens::TokenModel {
        self.setting(TOKEN_MODEL_KEY)
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    pub fn save_token_model(&self, model: &continuum_core::tokens::TokenModel) -> Result<()> {
        let json = serde_json::to_string(model)?;
        self.set_setting(TOKEN_MODEL_KEY, Some(&json))
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn()?
            .query_row(
                "SELECT value FROM app_settings WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: Option<&str>) -> Result<()> {
        let conn = self.conn()?;
        match value {
            Some(v) => conn.execute(
                "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, v],
            )?,
            None => conn.execute("DELETE FROM app_settings WHERE key = ?1", params![key])?,
        };
        Ok(())
    }

    pub fn custom_skills(&self) -> Result<Vec<CustomSkill>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, name, description, body FROM custom_skills
             WHERE deleted_at IS NULL ORDER BY name",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(CustomSkill {
                id: r.get(0)?,
                name: r.get(1)?,
                description: r.get(2)?,
                body: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Creates a skill, or replaces the one with the same name.
    pub fn save_custom_skill(
        &self,
        name: &str,
        description: &str,
        body: &str,
    ) -> Result<CustomSkill> {
        let now = self.now();
        let conn = self.conn()?;
        let existing: Option<String> = conn
            .query_row(
                "SELECT id FROM custom_skills WHERE name = ?1 AND deleted_at IS NULL",
                params![name],
                |r| r.get(0),
            )
            .optional()?;
        let id = match existing {
            Some(id) => {
                conn.execute(
                    "UPDATE custom_skills SET description = ?2, body = ?3, updated_at = ?4 WHERE id = ?1",
                    params![id, description, body, now],
                )?;
                id
            }
            None => {
                let id = generate_id("skill");
                conn.execute(
                    "INSERT INTO custom_skills (id, name, description, body, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                    params![id, name, description, body, now],
                )?;
                id
            }
        };
        Ok(CustomSkill {
            id,
            name: name.to_owned(),
            description: description.to_owned(),
            body: body.to_owned(),
        })
    }

    pub fn delete_custom_skill(&self, id: &str) -> Result<()> {
        let n = self.conn()?.execute(
            "UPDATE custom_skills SET deleted_at = ?2 WHERE id = ?1 AND deleted_at IS NULL",
            params![id, self.now()],
        )?;
        if n == 0 {
            return Err(StoreError::Corrupt(format!("skill {id} not found")));
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use crate::Store;
    use continuum_core::ManualClock;
    use std::sync::Arc;

    #[test]
    fn settings_and_custom_skills_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("db"), Arc::new(ManualClock::new(5))).unwrap();
        assert_eq!(store.setting("projects_root").unwrap(), None);
        store.set_setting("projects_root", Some("/tmp/p")).unwrap();
        store.set_setting("projects_root", Some("/tmp/q")).unwrap();
        assert_eq!(
            store.setting("projects_root").unwrap().as_deref(),
            Some("/tmp/q")
        );
        store.set_setting("projects_root", None).unwrap();
        assert_eq!(store.setting("projects_root").unwrap(), None);

        let a = store
            .save_custom_skill("house-style", "Our tone", "Be brief.")
            .unwrap();
        let b = store
            .save_custom_skill("house-style", "Our tone", "Be very brief.")
            .unwrap();
        assert_eq!(a.id, b.id, "same name replaces");
        assert_eq!(store.custom_skills().unwrap()[0].body, "Be very brief.");
        store.delete_custom_skill(&a.id).unwrap();
        assert!(store.custom_skills().unwrap().is_empty());
        assert!(store.delete_custom_skill(&a.id).is_err());
    }
}
