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
];

pub fn migrate(conn: &Connection) -> rusqlite::Result<()> {
    let current: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    for (index, sql) in MIGRATIONS.iter().enumerate() {
        let version = i64::try_from(index).unwrap_or(i64::MAX) + 1;
        if version <= current {
            continue;
        }
        conn.execute_batch(&format!(
            "BEGIN; {sql} PRAGMA user_version = {version}; COMMIT;"
        ))?;
    }
    Ok(())
}
