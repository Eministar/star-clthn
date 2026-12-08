//! Per-project SQLite database: connection setup and schema migrations.

use crate::error::Result;
use rusqlite::Connection;
use std::path::Path;
use std::time::Duration;

pub const SCHEMA_VERSION: i32 = 2;

const MIGRATION_1: &str = r#"
CREATE TABLE sources (
    id            INTEGER PRIMARY KEY,
    root_path     TEXT NOT NULL UNIQUE,
    resource_name TEXT NOT NULL,
    manifest_kind TEXT NOT NULL,           -- fxmanifest | legacy | none
    manifest_json TEXT,
    imported_at   TEXT NOT NULL
);

CREATE TABLE items (
    id          INTEGER PRIMARY KEY,
    source_id   INTEGER NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
    ped         TEXT NOT NULL DEFAULT '',
    gender      TEXT,                      -- male | female | NULL (unknown ped)
    kind        TEXT NOT NULL,             -- component | prop
    slot_index  INTEGER NOT NULL,
    slot_code   TEXT NOT NULL,
    collection  TEXT NOT NULL DEFAULT '',
    drawable    INTEGER NOT NULL,
    variant     TEXT,                      -- u | r | NULL
    label       TEXT,
    has_model   INTEGER NOT NULL DEFAULT 0,
    has_physics INTEGER NOT NULL DEFAULT 0,
    texture_count INTEGER NOT NULL DEFAULT 0,
    UNIQUE (source_id, ped, kind, slot_index, collection, drawable)
);
CREATE INDEX idx_items_slot ON items(kind, slot_index, drawable);
CREATE INDEX idx_items_gender ON items(gender);

CREATE TABLE files (
    id            INTEGER PRIMARY KEY,
    source_id     INTEGER NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
    abs_path      TEXT NOT NULL UNIQUE,
    rel_path      TEXT NOT NULL,
    file_name     TEXT NOT NULL,
    ext           TEXT NOT NULL,
    size          INTEGER NOT NULL,
    mtime         INTEGER NOT NULL,
    hash          TEXT,
    in_stream     INTEGER NOT NULL DEFAULT 0,
    rsc_version   INTEGER,
    parse_ok      INTEGER NOT NULL DEFAULT 1,
    parse_error   TEXT,
    name_ok       INTEGER NOT NULL DEFAULT 0,
    name_error    TEXT,
    canonical_name TEXT,
    role          TEXT,                    -- drawable | texture | physics | ymt | meta | manifest
    texture_letter TEXT,
    race          TEXT,
    item_id       INTEGER REFERENCES items(id) ON DELETE SET NULL
);
CREATE INDEX idx_files_source ON files(source_id);
CREATE INDEX idx_files_item ON files(item_id);
CREATE INDEX idx_files_hash ON files(hash);
CREATE INDEX idx_files_name ON files(file_name);
CREATE INDEX idx_files_ext ON files(ext);

CREATE TABLE ytd_textures (
    id        INTEGER PRIMARY KEY,
    file_id   INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    idx       INTEGER NOT NULL,
    name      TEXT NOT NULL,
    width     INTEGER NOT NULL,
    height    INTEGER NOT NULL,
    format    TEXT NOT NULL,
    format_raw INTEGER NOT NULL,
    compressed INTEGER NOT NULL,
    levels    INTEGER NOT NULL,
    data_size INTEGER
);
CREATE INDEX idx_ytd_textures_file ON ytd_textures(file_id);

CREATE TABLE issues (
    id         INTEGER PRIMARY KEY,
    severity   INTEGER NOT NULL,           -- 0 critical .. 4 info
    code       TEXT NOT NULL,
    params     TEXT NOT NULL,              -- JSON object for localisation
    message    TEXT NOT NULL,              -- English fallback
    suggestion TEXT NOT NULL,
    item_id    INTEGER,
    file_ids   TEXT NOT NULL               -- JSON array
);
CREATE INDEX idx_issues_severity ON issues(severity);
CREATE INDEX idx_issues_item ON issues(item_id);

CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
"#;

/// v2: user defined display names of texture variants.
const MIGRATION_2: &str = r#"
CREATE TABLE variant_labels (
    ymt_key    TEXT NOT NULL,              -- lower-case YMT path
    kind       TEXT NOT NULL,
    slot_index INTEGER NOT NULL,
    drawable   INTEGER NOT NULL,
    letter     TEXT NOT NULL,
    label      TEXT NOT NULL,
    PRIMARY KEY (ymt_key, kind, slot_index, drawable, letter)
);
"#;

pub fn open(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(Duration::from_secs(10))?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA temp_store = MEMORY;
         PRAGMA cache_size = -16000;",
    )?;
    migrate(&conn)?;
    Ok(conn)
}

fn migrate(conn: &Connection) -> Result<()> {
    let v: i32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if v > SCHEMA_VERSION {
        return Err(crate::error::CoreError::UnsupportedVersion(v as u32));
    }
    if v < 1 {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(MIGRATION_1)?;
        tx.execute_batch("PRAGMA user_version = 1")?;
        tx.commit()?;
    }
    if v < 2 {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(MIGRATION_2)?;
        tx.execute_batch("PRAGMA user_version = 2")?;
        tx.commit()?;
    }
    Ok(())
}

pub fn set_meta(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute("INSERT INTO meta(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", (key, value))?;
    Ok(())
}

pub fn get_meta(conn: &Connection, key: &str) -> Result<Option<String>> {
    use rusqlite::OptionalExtension;
    Ok(conn
        .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
        .optional()?)
}
