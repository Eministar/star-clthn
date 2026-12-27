//! Project-local outfits. SQLite row IDs are transient and never used for restoration.
use crate::{catalog, project::Project, CoreError, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Pick {
    pub item_id: i64,
    pub variant_id: Option<i64>,
}
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    source: i64,
    resource: String,
    gender: String,
    collection: String,
    kind: String,
    slot: String,
    slot_index: i64,
    drawable: i64,
    texture_index: Option<u8>,
    model_hash: String,
    texture_hash: Option<String>,
}
#[derive(Serialize, Deserialize, PartialEq, Debug)]
pub struct Outfit {
    pub name: String,
    pub parts: Vec<Part>,
}

fn invalid(s: &str) -> CoreError {
    CoreError::Invalid(s.into())
}
fn ensure(c: &Connection) -> Result<()> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS star_outfits(id TEXT PRIMARY KEY, revision INTEGER NOT NULL, document TEXT NOT NULL)")?;
    Ok(())
}
fn compose(c: &Connection, name: &str, picks: &[Pick]) -> Result<Outfit> {
    let name = name.trim();
    if name.is_empty() || name.len() > 180 || picks.is_empty() || picks.len() > 32 {
        return Err(invalid("Ungültiger Name oder Umfang"));
    }
    let mut parts: Vec<Part> = Vec::new();
    for pick in picks {
        let d = catalog::get_item(c, pick.item_id)?;
        let i = d.item;
        let gender = i.gender.ok_or_else(|| invalid("Geschlecht unbekannt"))?;
        if parts
            .iter()
            .any(|p| p.gender != gender || p.slot == i.slot_code)
        {
            return Err(invalid(
                "Unterschiedliche Geschlechter oder doppelte Kategorie",
            ));
        }
        let [model] = d.drawables.as_slice() else {
            return Err(invalid("Modell fehlt oder ist mehrdeutig"));
        };
        let (texture_index, texture_hash) = match pick.variant_id {
            None if d.variations.is_empty() => (None, None),
            Some(id) => {
                let v = d
                    .variations
                    .iter()
                    .find(|v| v.file.id == id)
                    .ok_or_else(|| invalid("Fremde Variante"))?;
                let l = v
                    .file
                    .texture_letter
                    .as_deref()
                    .and_then(|s| s.as_bytes().first())
                    .filter(|b| b.is_ascii_lowercase())
                    .ok_or_else(|| invalid("Ungültiger Variantenindex"))?;
                if d.variations
                    .iter()
                    .filter(|x| x.file.texture_letter == v.file.texture_letter)
                    .count()
                    != 1
                {
                    return Err(invalid("Mehrdeutige Variante"));
                }
                (
                    Some(*l - b'a'),
                    Some(
                        v.file
                            .hash
                            .clone()
                            .ok_or_else(|| invalid("Textur nicht lesbar"))?,
                    ),
                )
            }
            _ => return Err(invalid("Variante fehlt")),
        };
        parts.push(Part {
            source: i.source_id,
            resource: i.source_name,
            gender,
            collection: i.collection,
            kind: i.kind,
            slot: i.slot_code,
            slot_index: i.slot_index,
            drawable: i.drawable,
            texture_index,
            model_hash: model
                .hash
                .clone()
                .ok_or_else(|| invalid("Modell nicht lesbar"))?,
            texture_hash,
        });
    }
    Ok(Outfit {
        name: name.into(),
        parts,
    })
}
pub fn preview(p: &Project, name: &str, picks: &[Pick]) -> Result<Outfit> {
    compose(&p.conn()?, name, picks)
}
fn resolve(c: &Connection, p: &Part) -> Result<Option<Pick>> {
    let mut stmt=c.prepare("SELECT id FROM items WHERE source_id=? AND gender=? AND kind=? AND slot_index=? AND collection=? AND drawable=? LIMIT 2")?;
    let ids = stmt
        .query_map(
            params![
                p.source,
                p.gender,
                p.kind,
                p.slot_index,
                p.collection,
                p.drawable
            ],
            |r| r.get::<_, i64>(0),
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let [id] = ids.as_slice() else {
        return Ok(None);
    };
    let d = catalog::get_item(c, *id)?;
    let variant_id = d
        .variations
        .iter()
        .find(|v| {
            v.file.hash == p.texture_hash
                && v.file
                    .texture_letter
                    .as_deref()
                    .and_then(|s| s.as_bytes().first())
                    .and_then(|b| b.checked_sub(b'a'))
                    == p.texture_index
        })
        .map(|v| v.file.id);
    let pick = Pick {
        item_id: *id,
        variant_id,
    };
    Ok(compose(c, "check", std::slice::from_ref(&pick))
        .ok()
        .filter(|o| o.parts[0] == *p)
        .map(|_| pick))
}
pub fn list(p: &Project) -> Result<Vec<Value>> {
    let mut c = p.conn()?;
    if !c.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='star_outfits')",
        [],
        |row| row.get::<_, bool>(0),
    )? {
        return Ok(vec![]);
    }
    let tx = c.transaction()?;
    let mut q = tx.prepare("SELECT id,revision,document FROM star_outfits ORDER BY rowid DESC")?;
    let mut rows = q.query([])?;
    let mut result = vec![];
    while let Some(row) = rows.next()? {
        let o: Outfit = serde_json::from_str(&row.get::<_, String>(2)?)?;
        let picks = o
            .parts
            .iter()
            .map(|part| resolve(&tx, part))
            .collect::<Result<Vec<_>>>()?;
        result.push(json!({"id":row.get::<_,String>(0)?,"revision":row.get::<_,i64>(1)?,"document":o,"picks":picks}));
    }
    Ok(result)
}
pub fn write(
    p: &Project,
    project: &str,
    id: Option<&str>,
    revision: i64,
    document: Option<&Outfit>,
) -> Result<String> {
    if p.manifest().id != project {
        return Err(invalid("Projekt gewechselt"));
    }
    let mut c = p.conn()?;
    ensure(&c)?;
    let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let key = id
        .map(str::to_owned)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let old = tx
        .query_row(
            "SELECT revision FROM star_outfits WHERE id=?",
            [&key],
            |r| r.get::<_, i64>(0),
        )
        .optional()?;
    if old != id.map(|_| revision) {
        return Err(invalid("Outfit wurde zwischenzeitlich geändert"));
    }
    if let Some(o) = document {
        let picks = o
            .parts
            .iter()
            .map(|part| resolve(&tx, part)?.ok_or_else(|| invalid("Zuordnung geändert")))
            .collect::<Result<Vec<_>>>()?;
        if compose(&tx, &o.name, &picks)? != *o {
            return Err(invalid("Ungültige Zuordnung"));
        }
        tx.execute(
            "INSERT OR REPLACE INTO star_outfits VALUES(?,?,?)",
            params![key, old.unwrap_or(0) + 1, serde_json::to_string(o)?],
        )?;
    } else if id.is_some() {
        tx.execute("DELETE FROM star_outfits WHERE id=?", [&key])?;
    } else {
        return Err(invalid("ID fehlt"));
    }
    tx.commit()?;
    Ok(key)
}
