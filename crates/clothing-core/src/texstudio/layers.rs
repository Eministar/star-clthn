//! Local layer drafts. No access to YTD writes or remote image sources.
use crate::{CoreError, Engine, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;

fn bad() -> CoreError {
    CoreError::Invalid("Invalid layer document or size limit exceeded".into())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stroke {
    width: f64,
    color: String,
    erase: bool,
    points: Vec<[f64; 2]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Layer {
    id: String,
    name: String,
    kind: String,
    text: String,
    color: String,
    src: Option<String>,
    x: f64,
    y: f64,
    size: f64,
    angle: f64,
    opacity: f64,
    hidden: bool,
    locked: bool,
    flip: bool,
    blend: String,
    font: String,
    outline: f64,
    group: Option<String>,
    italic: Option<bool>,
    bold: Option<bool>,
    shadow: Option<bool>,
    stroke: Option<String>,
    paint: Option<Vec<Stroke>>,
    mask: Option<Vec<Stroke>>,
}
fn color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s.as_bytes()[1..].iter().all(|c| c.is_ascii_hexdigit())
}
fn validate(raw: &str) -> Result<()> {
    if raw.len() > 32 * 1024 * 1024 {
        return Err(bad());
    }
    let layers: Vec<Layer> = serde_json::from_str(raw)?;
    let mut ids = HashSet::new();
    let mut points = 0usize;
    if layers.len() > 256 {
        return Err(bad());
    }
    for l in layers {
        let _ = (l.hidden, l.locked, l.flip, l.bold, l.italic, l.shadow);
        if l.id.is_empty()
            || l.id.len() > 128
            || !ids.insert(l.id)
            || l.name.len() > 512
            || l.text.len() > 4096
            || l.group.is_some_and(|s| s.len() > 128)
            || !matches!(
                l.kind.as_str(),
                "text" | "image" | "rect" | "ellipse" | "paint"
            )
            || !matches!(
                l.font.as_str(),
                "Segoe UI" | "Arial" | "Impact" | "Georgia" | "Consolas"
            )
            || !matches!(
                l.blend.as_str(),
                "source-over"
                    | "multiply"
                    | "screen"
                    | "overlay"
                    | "soft-light"
                    | "destination-out"
            )
            || !color(&l.color)
            || l.stroke.is_some_and(|s| !color(&s))
            || l.x.abs() > 65536.
            || l.y.abs() > 65536.
            || !(0. ..=8192.).contains(&l.size)
            || l.angle.abs() > 180.
            || !(0. ..=100.).contains(&l.opacity)
            || !(0. ..=30.).contains(&l.outline)
            || (l.kind == "image") != l.src.is_some()
        {
            return Err(bad());
        }
        if let Some(src) = l.src {
            let (prefix, data) = src.split_once(',').ok_or_else(bad)?;
            if !matches!(
                prefix,
                "data:image/png;base64" | "data:image/jpeg;base64" | "data:image/webp;base64"
            ) || data.len() > 22369624
                || !data
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'='))
            {
                return Err(bad());
            }
        }
        for stroke in l.paint.into_iter().chain(l.mask).flatten() {
            let _ = stroke.erase;
            points += stroke.points.len();
            if points > 200000
                || stroke.points.is_empty()
                || !color(&stroke.color)
                || !(1. ..=512.).contains(&stroke.width)
                || stroke.points.iter().flatten().any(|a| a.abs() > 65536.)
            {
                return Err(bad());
            }
        }
    }
    Ok(())
}

fn identity(key: &str) -> Result<String> {
    let data: (Option<String>, String, u16, u16, String) = serde_json::from_str(key)?;
    if key.len() > 65536
        || data.1.is_empty()
        || data.2 == 0
        || data.3 == 0
        || data.2.max(data.3) > 4096
        || data.4.len() != 64
        || !data.4.bytes().all(|c| c.is_ascii_hexdigit())
    {
        return Err(bad());
    }
    Ok(serde_json::to_string(&data)?)
}
fn db(engine: &Engine) -> Result<Connection> {
    let path = engine.paths().data_dir.join("layer-drafts.sqlite");
    let c = Connection::open(path)?;
    c.execute_batch("CREATE TABLE IF NOT EXISTS drafts(identity TEXT PRIMARY KEY, rev INTEGER NOT NULL, doc TEXT NOT NULL)")?;
    Ok(c)
}
pub fn read(engine: &Engine, key: &str) -> Result<Value> {
    let k = identity(key)?;
    let row: Option<(i64, String)> = db(engine)?
        .query_row("SELECT rev,doc FROM drafts WHERE identity=?", [k], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?;
    if let Some((rev, raw)) = row {
        validate(&raw)?;
        Ok(json!({"revision":rev,"document":raw}))
    } else {
        Ok(json!({"revision":0,"document":null}))
    }
}
pub fn save(engine: &Engine, key: &str, rev: i64, raw: &str) -> Result<i64> {
    let k = identity(key)?;
    validate(raw)?;
    let c = db(engine)?;
    let n = if rev == 0 {
        c.execute(
            "INSERT OR IGNORE INTO drafts VALUES(?,1,?)",
            params![k, raw],
        )?
    } else {
        c.execute(
            "UPDATE drafts SET doc=?, rev=rev+1 WHERE identity=? AND rev=?",
            params![raw, k, rev],
        )?
    };
    if n != 1 {
        return Err(CoreError::Invalid(
            "Draft changed. Reopen before editing.".into(),
        ));
    }
    Ok(rev + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layer_drafts_are_bound_and_revision_checked() {
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::new(crate::settings::AppPaths::at(dir.path()));
        let key = |s: &str| json!(["test.ytd", "feet", 128, 128, s.repeat(64)]).to_string();
        assert_eq!(save(&engine, &key("a"), 0, "[]").unwrap(), 1);
        assert!(save(&engine, &key("a"), 0, "[]").is_err());
        assert_eq!(read(&engine, &key("a")).unwrap()["revision"], 1);
        assert_eq!(read(&engine, &key("b")).unwrap()["revision"], 0);
        let mut layer = json!({"id":"1","name":"X","kind":"image","color":"#000000","text":"T","src":"https://example.org/x.png","x":0,"y":0,"size":1,"angle":0,"opacity":100,"hidden":false,"locked":false,"flip":false,"blend":"source-over","font":"Arial","outline":0});
        assert!(validate(&json!([layer]).to_string()).is_err());
        layer["src"] = json!("data:image/png;base64,AAAA");
        assert!(validate(&json!([layer]).to_string()).is_ok());
        assert!(validate(&json!([layer, layer]).to_string()).is_err());
    }
}
