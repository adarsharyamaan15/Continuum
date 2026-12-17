//! Schema and migrations, versioned with `PRAGMA user_version`.

use rusqlite::Connection;

const MIGRATIONS: &[&str] = &[
    // v1: initial schema.
    r#"
    CREATE TABLE projects (
        id          TEXT PRIMARY KEY,
        root        TEXT NOT NULL,
        created_at  INTEGER NOT NULL
    );

    CREATE TABLE tasks (
        id             TEXT PRIMARY KEY,
        project_id     TEXT NOT NULL REFERENCES projects(id),
        objective      TEXT NOT NULL,
        spec_json      TEXT NOT NULL,
        state          TEXT NOT NULL,
        current_agent  TEXT,
        handoff_count  INTEGER NOT NULL DEFAULT 0,
        runner         TEXT,
        created_at     INTEGER NOT NULL,
        updated_at     INTEGER NOT NULL
    );

    CREATE TABLE task_transitions (
        id          INTEGER PRIMARY KEY AUTOINCREMENT,
        task_id     TEXT NOT NULL REFERENCES tasks(id),
        from_state  TEXT,
        to_state    TEXT NOT NULL,
        reason      TEXT NOT NULL,
        at          INTEGER NOT NULL
    );

    CREATE TABLE events (
        seq           INTEGER PRIMARY KEY AUTOINCREMENT,
        task_id       TEXT NOT NULL REFERENCES tasks(id),
        source        TEXT NOT NULL CHECK (source IN ('agent', 'system')),
        agent_id      TEXT,
        kind          TEXT NOT NULL,
        payload_json  TEXT NOT NULL,
        simulated     INTEGER NOT NULL,
        at            INTEGER NOT NULL
    );
    CREATE INDEX events_by_task ON events(task_id, seq);

    CREATE TABLE subtask_completions (
        task_id     TEXT NOT NULL REFERENCES tasks(id),
        subtask_id  TEXT NOT NULL,
        agent_id    TEXT NOT NULL,
        at          INTEGER NOT NULL,
        PRIMARY KEY (task_id, subtask_id)
    );

    CREATE TABLE checkpoints (
        id            TEXT PRIMARY KEY,
        task_id       TEXT NOT NULL REFERENCES tasks(id),
        reason        TEXT NOT NULL,
        payload_json  TEXT NOT NULL,
        digest        TEXT NOT NULL,
        valid         INTEGER NOT NULL,
        issues_json   TEXT NOT NULL,
        at            INTEGER NOT NULL
    );

    CREATE TABLE quota_signals (
        id           INTEGER PRIMARY KEY AUTOINCREMENT,
        agent_id     TEXT NOT NULL,
        signal_json  TEXT NOT NULL,
        simulated    INTEGER NOT NULL,
        at           INTEGER NOT NULL
    );

    CREATE TABLE approvals (
        id           INTEGER PRIMARY KEY AUTOINCREMENT,
        task_id      TEXT NOT NULL REFERENCES tasks(id),
        request_id   TEXT NOT NULL,
        action_json  TEXT NOT NULL,
        action_key   TEXT NOT NULL,
        decision     TEXT NOT NULL,
        scope        TEXT NOT NULL,
        origin       TEXT NOT NULL,
        agent_id     TEXT,
        at           INTEGER NOT NULL
    );

    -- History is append-only.
    CREATE TRIGGER events_no_update BEFORE UPDATE ON events
        BEGIN SELECT RAISE(ABORT, 'events are append-only'); END;
    CREATE TRIGGER events_no_delete BEFORE DELETE ON events
        BEGIN SELECT RAISE(ABORT, 'events are append-only'); END;
    CREATE TRIGGER transitions_no_update BEFORE UPDATE ON task_transitions
        BEGIN SELECT RAISE(ABORT, 'transitions are append-only'); END;
    CREATE TRIGGER transitions_no_delete BEFORE DELETE ON task_transitions
        BEGIN SELECT RAISE(ABORT, 'transitions are append-only'); END;
    CREATE TRIGGER checkpoints_no_update BEFORE UPDATE ON checkpoints
        BEGIN SELECT RAISE(ABORT, 'checkpoints are immutable'); END;
    CREATE TRIGGER checkpoints_no_delete BEFORE DELETE ON checkpoints
        BEGIN SELECT RAISE(ABORT, 'checkpoints are immutable'); END;
    "#,
    // v2: named projects with settings, and searchable project memory.
    r#"
    ALTER TABLE projects ADD COLUMN name TEXT NOT NULL DEFAULT '';
    ALTER TABLE projects ADD COLUMN settings_json TEXT NOT NULL DEFAULT '{}';
    ALTER TABLE projects ADD COLUMN snapshot_json TEXT;

    CREATE TABLE memory (
        id          INTEGER PRIMARY KEY AUTOINCREMENT,
        project_id  TEXT NOT NULL REFERENCES projects(id),
        kind        TEXT NOT NULL,
        title       TEXT NOT NULL,
        body        TEXT NOT NULL,
        source      TEXT NOT NULL,
        at          INTEGER NOT NULL
    );
    CREATE INDEX memory_by_project ON memory(project_id, id);

    CREATE VIRTUAL TABLE memory_fts USING fts5(
        title, body, content='memory', content_rowid='id'
    );
    CREATE TRIGGER memory_fts_insert AFTER INSERT ON memory BEGIN
        INSERT INTO memory_fts(rowid, title, body) VALUES (new.id, new.title, new.body);
    END;
    CREATE TRIGGER memory_fts_delete AFTER DELETE ON memory BEGIN
        INSERT INTO memory_fts(memory_fts, rowid, title, body)
        VALUES ('delete', old.id, old.title, old.body);
    END;
    "#,
    // v3: per-entry control over whether memory may be sent to agents.
    r#"
    ALTER TABLE memory ADD COLUMN shared INTEGER NOT NULL DEFAULT 1;
    "#,
    // v4: the execution context an approval was given in. Older rows have no
    // context, so their approvals are never reused (denials still apply).
    r#"
    ALTER TABLE approvals ADD COLUMN context_key TEXT;
    "#,
    // v5: operation ledger (ADR 0007). One immutable row per operation and
    // append-only lifecycle events; state is derived by folding the events.
    r#"
    CREATE TABLE operations (
        id                TEXT PRIMARY KEY,
        task_id           TEXT NOT NULL REFERENCES tasks(id),
        run_id            TEXT NOT NULL,
        agent_id          TEXT NOT NULL,
        correlation       TEXT,
        observation_json  TEXT NOT NULL,
        workspace_root    TEXT NOT NULL,
        context_digest    TEXT NOT NULL,
        at                INTEGER NOT NULL,
        -- The subtask in progress when it was first reported, if any.
        subtask           TEXT,
        -- An operation of an earlier run that reported the same provider
        -- identifiers (e.g. a resumed session reusing an item id).
        prior_operation   TEXT REFERENCES operations(id)
    );
    -- Repeated reports about one provider item *within one run* land on one
    -- record. Another run never merges into it. Records without a
    -- correlation id (NULL) are never merged.
    CREATE UNIQUE INDEX operations_by_item ON operations(task_id, run_id, agent_id, correlation);
    CREATE INDEX operations_by_task ON operations(task_id, at);

    CREATE TABLE operation_events (
        seq           INTEGER PRIMARY KEY AUTOINCREMENT,
        operation_id  TEXT NOT NULL REFERENCES operations(id),
        event_json    TEXT NOT NULL,
        at            INTEGER NOT NULL
    );
    CREATE INDEX operation_events_by_operation ON operation_events(operation_id, seq);

    CREATE TRIGGER operations_no_update BEFORE UPDATE ON operations
        BEGIN SELECT RAISE(ABORT, 'operations are immutable'); END;
    CREATE TRIGGER operations_no_delete BEFORE DELETE ON operations
        BEGIN SELECT RAISE(ABORT, 'operations are immutable'); END;
    CREATE TRIGGER operation_events_no_update BEFORE UPDATE ON operation_events
        BEGIN SELECT RAISE(ABORT, 'operation events are append-only'); END;
    CREATE TRIGGER operation_events_no_delete BEFORE DELETE ON operation_events
        BEGIN SELECT RAISE(ABORT, 'operation events are append-only'); END;
    "#,
    // v6: general desktop work (ADR 0008): user grants, apps, and tasks that
    // run outside code projects. Grants are never deleted, only revoked.
    r#"
    CREATE TABLE grants (
        id          INTEGER PRIMARY KEY AUTOINCREMENT,
        path        TEXT NOT NULL,
        kind        TEXT NOT NULL CHECK (kind IN ('file', 'folder')),
        can_read    INTEGER NOT NULL,
        can_send    INTEGER NOT NULL,
        can_modify  INTEGER NOT NULL,
        created_at  INTEGER NOT NULL,
        revoked_at  INTEGER
    );
    CREATE TABLE app_grants (
        id          INTEGER PRIMARY KEY AUTOINCREMENT,
        path        TEXT NOT NULL,
        name        TEXT NOT NULL,
        created_at  INTEGER NOT NULL,
        revoked_at  INTEGER
    );
    CREATE TABLE desk_tasks (
        id          TEXT PRIMARY KEY,
        request     TEXT NOT NULL,
        agent       TEXT NOT NULL,
        state       TEXT NOT NULL,
        -- JSON array of the grant ids whose contents the task may use.
        grant_ids   TEXT NOT NULL,
        staging     TEXT,
        result      TEXT,
        detail      TEXT,
        created_at  INTEGER NOT NULL,
        updated_at  INTEGER NOT NULL
    );
    CREATE TABLE desk_events (
        seq         INTEGER PRIMARY KEY AUTOINCREMENT,
        task_id     TEXT NOT NULL REFERENCES desk_tasks(id),
        kind        TEXT NOT NULL,
        payload     TEXT NOT NULL,
        at          INTEGER NOT NULL
    );
    CREATE INDEX desk_events_by_task ON desk_events(task_id, seq);
    -- Changes Continuum proposes or makes on the user's behalf. `state` moves
    -- proposed -> applied | discarded | failed and never back, so an applied
    -- action is never repeated after a restart.
    CREATE TABLE desk_actions (
        id              INTEGER PRIMARY KEY AUTOINCREMENT,
        task_id         TEXT NOT NULL REFERENCES desk_tasks(id),
        kind            TEXT NOT NULL,
        payload         TEXT NOT NULL,
        needs_approval  INTEGER NOT NULL,
        state           TEXT NOT NULL,
        outcome         TEXT,
        created_at      INTEGER NOT NULL,
        updated_at      INTEGER NOT NULL
    );
    CREATE INDEX desk_actions_by_task ON desk_actions(task_id, id);
    "#,
    // v7: the command center. Roles the user writes, the agent "seats" (one
    // screen each) and which seat and role a desk task ran as. Built-in roles
    // are code, not rows. Two seats are created to start with.
    r#"
    CREATE TABLE custom_roles (
        id               TEXT PRIMARY KEY,
        name             TEXT NOT NULL,
        category         TEXT NOT NULL,
        summary          TEXT NOT NULL,
        instructions     TEXT NOT NULL,
        skills_json      TEXT NOT NULL,
        suggested_agent  TEXT NOT NULL,
        created_at       INTEGER NOT NULL,
        updated_at       INTEGER NOT NULL,
        deleted_at       INTEGER
    );
    CREATE TABLE seats (
        id          TEXT PRIMARY KEY,
        label       TEXT NOT NULL,
        agent       TEXT NOT NULL,
        role_id     TEXT,
        position    INTEGER NOT NULL,
        created_at  INTEGER NOT NULL,
        removed_at  INTEGER
    );
    INSERT INTO seats (id, label, agent, role_id, position, created_at)
        VALUES ('seat_codex_1', 'Codex', 'codex', NULL, 0, 0),
               ('seat_claude_1', 'Claude', 'claude-code', NULL, 1, 0);
    ALTER TABLE desk_tasks ADD COLUMN seat_id TEXT;
    ALTER TABLE desk_tasks ADD COLUMN role_id TEXT;
    "#,
    // v8: team runs. A coordinator plans one request into steps for several
    // seats; steps wait for the steps they depend on, run in parallel
    // otherwise, and receive their prerequisites' results.
    r#"
    CREATE TABLE team_runs (
        id                TEXT PRIMARY KEY,
        request           TEXT NOT NULL,
        coordinator_seat  TEXT,
        state             TEXT NOT NULL,
        plan_json         TEXT,
        detail            TEXT,
        created_at        INTEGER NOT NULL,
        updated_at        INTEGER NOT NULL
    );
    ALTER TABLE desk_tasks ADD COLUMN team_id TEXT;
    -- JSON array of desk task ids this step waits for.
    ALTER TABLE desk_tasks ADD COLUMN depends_on TEXT;
    -- The step's key in the plan ("plan" for the coordinator's own step).
    ALTER TABLE desk_tasks ADD COLUMN plan_key TEXT;
    CREATE INDEX desk_tasks_by_team ON desk_tasks(team_id);
    "#,
    // v9: app settings (where new projects are created, the last open
    // project) and the user's own skills, written into projects next to
    // the built-in ones.
    r#"
    CREATE TABLE app_settings (
        key    TEXT PRIMARY KEY,
        value  TEXT NOT NULL
    );
    CREATE TABLE custom_skills (
        id           TEXT PRIMARY KEY,
        name         TEXT NOT NULL,
        description  TEXT NOT NULL,
        body         TEXT NOT NULL,
        created_at   INTEGER NOT NULL,
        updated_at   INTEGER NOT NULL,
        deleted_at   INTEGER
    );
    CREATE UNIQUE INDEX custom_skills_by_name ON custom_skills(name) WHERE deleted_at IS NULL;
    "#,
    // v10: the model and effort each screen runs with, and the universal
    // memory every agent shares (global notes and per-project notes, with
    // full-text search).
    r#"
    ALTER TABLE seats ADD COLUMN model TEXT;
    ALTER TABLE seats ADD COLUMN effort TEXT;
    CREATE TABLE memories (
        id            INTEGER PRIMARY KEY AUTOINCREMENT,
        -- 'global', or the id of the project the note is about.
        scope         TEXT NOT NULL,
        kind          TEXT NOT NULL,
        text          TEXT NOT NULL,
        source        TEXT NOT NULL,
        pinned        INTEGER NOT NULL DEFAULT 0,
        -- How often it was put in a prompt, and how often it was learned.
        uses          INTEGER NOT NULL DEFAULT 0,
        seen          INTEGER NOT NULL DEFAULT 1,
        created_at    INTEGER NOT NULL,
        updated_at    INTEGER NOT NULL,
        last_used_at  INTEGER
    );
    CREATE INDEX memories_by_scope ON memories(scope, updated_at);
    CREATE VIRTUAL TABLE memories_fts USING fts5(text, content='memories', content_rowid='id');
    CREATE TRIGGER memories_fts_insert AFTER INSERT ON memories BEGIN
        INSERT INTO memories_fts(rowid, text) VALUES (new.id, new.text);
    END;
    CREATE TRIGGER memories_fts_delete AFTER DELETE ON memories BEGIN
        INSERT INTO memories_fts(memories_fts, rowid, text) VALUES ('delete', old.id, old.text);
    END;
    CREATE TRIGGER memories_fts_update AFTER UPDATE OF text ON memories BEGIN
        INSERT INTO memories_fts(memories_fts, rowid, text) VALUES ('delete', old.id, old.text);
        INSERT INTO memories_fts(rowid, text) VALUES (new.id, new.text);
    END;
    "#,
    // v11: archived projects. Archiving only hides a project; its history,
    // memory and folder are kept, and unarchiving brings it back as it was.
    r#"
    ALTER TABLE projects ADD COLUMN archived_at INTEGER;
    "#,
];

pub fn migrate(conn: &Connection) -> rusqlite::Result<()> {
    migrate_to(conn, i64::try_from(MIGRATIONS.len()).unwrap_or(i64::MAX))
}

/// The newest schema version.
#[cfg(test)]
pub const LATEST: usize = MIGRATIONS.len();

/// Applies migrations up to and including `target` (tests build databases
/// as older releases left them).
pub(crate) fn migrate_to(conn: &Connection, target: i64) -> rusqlite::Result<()> {
    let current: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    for (index, sql) in MIGRATIONS.iter().enumerate() {
        let version = i64::try_from(index).unwrap_or(i64::MAX) + 1;
        if version <= current || version > target {
            continue;
        }
        conn.execute_batch(&format!(
            "BEGIN; {sql} PRAGMA user_version = {version}; COMMIT;"
        ))?;
    }
    Ok(())
}
