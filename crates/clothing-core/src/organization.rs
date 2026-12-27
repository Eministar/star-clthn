//! Annotations are keyed by the source and GTA identity, never an ephemeral row ID.
use crate::{CoreError, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

pub(crate) const KEY: &str =
    "json_array(s.root_path,i.ped,i.kind,i.slot_index,i.collection,i.drawable)";

#[derive(Default, Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Annotation {
    pub revision: String,
    pub tags: Vec<String>,
    pub favorite: bool,
    pub description: String,
    pub notes: String,
}

pub(crate) fn exists(c: &Connection) -> Result<bool> {
    Ok(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='star_annotations')",
        [],
        |r| r.get(0),
    )?)
}
pub(crate) fn identity(c: &Connection, id: i64) -> Result<String> {
    Ok(c.query_row(
        &format!("SELECT {KEY} FROM items i JOIN sources s ON s.id=i.source_id WHERE i.id=?"),
        [id],
        |r| r.get(0),
    )?)
}
fn read(c: &Connection, k: &str) -> Result<Annotation> {
    let raw: Option<String> = if exists(c)? {
        c.query_row(
            "SELECT doc FROM star_annotations WHERE identity=?",
            [k],
            |r| r.get(0),
        )
        .optional()?
    } else {
        None
    };
    let mut doc: Annotation = match &raw {
        Some(v) => serde_json::from_str(v)?,
        None => Annotation::default(),
    };
    doc.revision = blake3::hash(format!("{k}\0{}", raw.unwrap_or_default()).as_bytes())
        .to_hex()
        .to_string();
    if c.table_exists(None, "star_covers")? {
        let hash: Option<String> = c.query_row("SELECT digest FROM star_covers WHERE identity=?", [k], |r| r.get(0)).optional()?;
        if let Some(hash) = hash {
            doc.revision.push_str(&hash);
        }
    }
    Ok(doc)
}
pub fn get(c: &Connection, id: i64) -> Result<Annotation> {
    read(c, &identity(c, id)?)
}

pub fn save(c: &Connection, changes: Vec<(i64, Annotation)>) -> Result<Vec<Annotation>> {
    if changes.is_empty() || changes.len() > 500 {
        return Err(CoreError::Invalid("1–500 items".into()));
    }
    let tx = c.unchecked_transaction()?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS star_annotations(identity TEXT PRIMARY KEY,doc TEXT NOT NULL,edited INTEGER NOT NULL)")?;
    let mut result = Vec::new();
    for (id, mut doc) in changes {
        let k = identity(&tx, id)?;
        if read(&tx, &k)?.revision != doc.revision {
            return Err(CoreError::Invalid(
                "Item changed. Reload before editing.".into(),
            ));
        }
        if doc.tags.len() > 32 || doc.description.len() > 2048 || doc.notes.len() > 16384 {
            return Err(CoreError::Invalid("Annotation too large".into()));
        }
        let mut seen = std::collections::HashSet::new();
        for t in &mut doc.tags {
            *t = t.trim().to_owned();
            if t.is_empty()
                || t.len() > 64
                || t.chars()
                    .any(|c| c.is_whitespace() || c.is_control() || c == ',')
            {
                return Err(CoreError::Invalid("Invalid tag".into()));
            }
        }
        doc.tags.retain(|t| seen.insert(t.to_lowercase()));
        doc.revision.clear();
        tx.execute("INSERT INTO star_annotations VALUES(?,?,unixepoch()) ON CONFLICT(identity) DO UPDATE SET doc=excluded.doc,edited=excluded.edited",params![k,serde_json::to_string(&doc)?])?;
        result.push(read(&tx, &k)?);
    }
    tx.commit()?;
    Ok(result)
}
