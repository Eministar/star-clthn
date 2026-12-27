//! Read-side queries for the UI and MCP. All list queries are paged so the
//! UI can virtualise lists of any size.

use crate::error::{CoreError, Result};
use rusqlite::{params_from_iter, types::Value, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

const MAX_PAGE: i64 = 2000;

#[derive(Debug, Clone, Serialize)]
pub struct Page<T> {
    pub total: i64,
    pub offset: i64,
    pub rows: Vec<T>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ItemFilter {
    pub search: Option<String>,
    pub gender: Option<String>,
    pub kind: Option<String>,
    pub slot_code: Option<String>,
    pub source_id: Option<i64>,
    pub collection: Option<String>,
    pub order: Option<String>,
    pub with_issues: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemRow {
    pub id: i64,
    pub source_id: i64,
    pub source_name: String,
    pub ped: String,
    pub gender: Option<String>,
    pub kind: String,
    pub slot_index: i64,
    pub slot_code: String,
    pub collection: String,
    pub drawable: i64,
    pub variant: Option<String>,
    pub label: Option<String>,
    pub has_model: bool,
    pub has_physics: bool,
    pub texture_count: i64,
    pub favorite: bool,
    pub tags: Vec<String>,
    pub issue_count: i64,
    pub worst_severity: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileRow {
    pub id: i64,
    pub source_id: i64,
    pub abs_path: String,
    pub rel_path: String,
    pub file_name: String,
    pub ext: String,
    pub size: i64,
    pub hash: Option<String>,
    pub in_stream: bool,
    pub rsc_version: Option<i64>,
    pub parse_ok: bool,
    pub parse_error: Option<String>,
    pub name_ok: bool,
    pub name_error: Option<String>,
    pub canonical_name: Option<String>,
    pub role: Option<String>,
    pub texture_letter: Option<String>,
    pub race: Option<String>,
    pub item_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InnerTexture {
    pub name: String,
    pub width: i64,
    pub height: i64,
    pub format: String,
    pub compressed: bool,
    pub levels: i64,
    pub data_size: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextureVariation {
    pub file: FileRow,
    pub textures: Vec<InnerTexture>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemDetail {
    pub item: ItemRow,
    pub drawables: Vec<FileRow>,
    pub physics: Vec<FileRow>,
    pub variations: Vec<TextureVariation>,
    pub issues: Vec<crate::validate::IssueRow>,
}

const ITEM_SELECT: &str =
    "SELECT i.id, i.source_id, s.resource_name, i.ped, i.gender, i.kind, i.slot_index, i.slot_code,
        i.collection, i.drawable, i.variant, i.label, i.has_model, i.has_physics, i.texture_count,
        (SELECT COUNT(*) FROM issues x WHERE x.item_id = i.id),
        (SELECT MIN(severity) FROM issues x WHERE x.item_id = i.id)
    FROM items i JOIN sources s ON s.id = i.source_id";

fn item_select(conn: &Connection) -> Result<String> {
    let extra = if crate::organization::exists(conn)? {
        format!("(SELECT doc FROM star_annotations WHERE identity={})", crate::organization::KEY)
    } else {
        "NULL".into()
    };
    Ok(ITEM_SELECT.replace("FROM items i", &format!(", {extra} FROM items i")))
}

fn item_row(r: &rusqlite::Row) -> rusqlite::Result<ItemRow> {
    let meta = r.get::<_, Option<String>>(17)?
        .and_then(|v| serde_json::from_str::<crate::organization::Annotation>(&v).ok())
        .unwrap_or_default();
    Ok(ItemRow {
        favorite: meta.favorite,
        tags: meta.tags,
        id: r.get(0)?,
        source_id: r.get(1)?,
        source_name: r.get(2)?,
        ped: r.get(3)?,
        gender: r.get(4)?,
        kind: r.get(5)?,
        slot_index: r.get(6)?,
        slot_code: r.get(7)?,
        collection: r.get(8)?,
        drawable: r.get(9)?,
        variant: r.get(10)?,
        label: r.get(11)?,
        has_model: r.get(12)?,
        has_physics: r.get(13)?,
        texture_count: r.get(14)?,
        issue_count: r.get(15)?,
        worst_severity: r.get(16)?,
    })
}

pub(crate) const FILE_SELECT: &str = "SELECT id, source_id, abs_path, rel_path, file_name, ext, size, hash, in_stream, rsc_version,
        parse_ok, parse_error, name_ok, name_error, canonical_name, role, texture_letter, race, item_id FROM files";

pub(crate) fn file_row(r: &rusqlite::Row) -> rusqlite::Result<FileRow> {
    Ok(FileRow {
        id: r.get(0)?,
        source_id: r.get(1)?,
        abs_path: r.get(2)?,
        rel_path: r.get(3)?,
        file_name: r.get(4)?,
        ext: r.get(5)?,
        size: r.get(6)?,
        hash: r.get(7)?,
        in_stream: r.get(8)?,
        rsc_version: r.get(9)?,
        parse_ok: r.get(10)?,
        parse_error: r.get(11)?,
        name_ok: r.get(12)?,
        name_error: r.get(13)?,
        canonical_name: r.get(14)?,
        role: r.get(15)?,
        texture_letter: r.get(16)?,
        race: r.get(17)?,
        item_id: r.get(18)?,
    })
}

fn like_pattern(s: &str) -> String {
    let esc = s
        .trim()
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{esc}%")
}

fn clamp_page(offset: i64, limit: i64) -> (i64, i64) {
    (offset.max(0), limit.clamp(1, MAX_PAGE))
}

pub fn list_items(
    conn: &Connection,
    f: &ItemFilter,
    offset: i64,
    limit: i64,
) -> Result<Page<ItemRow>> {
    let (offset, limit) = clamp_page(offset, limit);
    let mut wh: Vec<String> = Vec::new();
    let mut args: Vec<Value> = Vec::new();
    if let Some(s) = f.search.as_deref().filter(|s| !s.trim().is_empty()) {
        let mut words = Vec::new();
        for token in s.split_whitespace().take(32) {
            let Some((key, value)) = token.split_once(':') else {
                words.push(token);
                continue;
            };
            if matches!(key, "favorite" | "tag" | "edited") {
                if !crate::organization::exists(conn)? {
                    wh.push("0".into());
                    continue;
                }
                let predicate = match key {
                    "favorite" if matches!(value, "true" | "1") => {
                        "json_extract(a.doc,'$.favorite')=1"
                    }
                    "edited" if value == "7d" => "a.edited>=unixepoch()-604800",
                    "tag" => {
                        args.push(Value::Text(value.into()));
                        "EXISTS(SELECT 1 FROM json_each(a.doc,'$.tags') j WHERE j.value=? COLLATE NOCASE)"
                    }
                    _ => "0",
                };
                wh.push(format!(
                    "EXISTS(SELECT 1 FROM star_annotations a WHERE a.identity={} AND {predicate})",
                    crate::organization::KEY
                ));
                continue;
            }
            if key == "resolution" && value.starts_with('>') {
                let n = value[1..].parse::<u32>().unwrap_or(u32::MAX);
                wh.push("EXISTS(SELECT 1 FROM files f JOIN ytd_textures t ON t.file_id=f.id WHERE f.item_id=i.id AND max(t.width,t.height)>?)".into());
                args.push(Value::Integer(n.into()));
                continue;
            }
            let (sql,arg)=match key.to_ascii_lowercase().as_str(){
                "gender"=>("i.gender=? COLLATE NOCASE",Value::Text(value.into())),
                "type"=>("i.slot_code=? COLLATE NOCASE",Value::Text(value.into())),
                "resource"=>("instr(lower(s.resource_name), lower(?))>0",Value::Text(value.into())),
                "collection"=>("instr(lower(i.collection),lower(?))>0",Value::Text(value.into())),
                "error"=>("EXISTS(SELECT 1 FROM issues x WHERE x.item_id=i.id AND x.code=? COLLATE NOCASE)",Value::Text(value.into())),
                "format"=>("EXISTS(SELECT 1 FROM files f JOIN ytd_textures t ON t.file_id=f.id WHERE f.item_id=i.id AND t.format=? COLLATE NOCASE)",Value::Text(value.into())),
                "size" if value.starts_with('>') || value.starts_with('<')=>{
                    let raw=value[1..].to_ascii_lowercase();
                    let (num,mult)=["gb","mb","kb"].iter().zip([1073741824,1048576,1024]).find_map(|(suffix,m)|raw.strip_suffix(suffix).map(|n|(n,m))).unwrap_or((&raw,1));
                    let Some(n)=num.parse::<i64>().ok().filter(|n|*n>=0).and_then(|n|n.checked_mul(mult)) else {wh.push("0".into());continue};
                    (if value.starts_with('>'){"EXISTS(SELECT 1 FROM files f WHERE f.item_id=i.id AND f.size>?)"}else{"EXISTS(SELECT 1 FROM files f WHERE f.item_id=i.id AND f.size<?)"},Value::Integer(n))
                },
                _=>{words.push(token);continue}
            };
            wh.push(sql.into());
            args.push(arg);
        }
        if !words.is_empty() {
            let pat = like_pattern(&words.join(" "));
            wh.push(r"((i.slot_code || '_' || printf('%03d', i.drawable) || ' ' || i.collection || ' ' || s.resource_name || ' ' || COALESCE(i.label, '')) LIKE ? ESCAPE '\' OR EXISTS(SELECT 1 FROM files f LEFT JOIN ytd_textures t ON t.file_id=f.id WHERE f.item_id=i.id AND (f.file_name LIKE ? ESCAPE '\' OR t.name LIKE ? ESCAPE '\')))".into());
            args.extend([
                Value::Text(pat.clone()),
                Value::Text(pat.clone()),
                Value::Text(pat),
            ]);
        }
    }
    if let Some(g) = &f.gender {
        if g == "unknown" {
            wh.push("i.gender IS NULL".into());
        } else {
            wh.push("i.gender = ?".into());
            args.push(Value::Text(g.clone()));
        }
    }
    if let Some(k) = &f.kind {
        wh.push("i.kind = ?".into());
        args.push(Value::Text(k.clone()));
    }
    if let Some(c) = &f.slot_code {
        wh.push("i.slot_code = ?".into());
        args.push(Value::Text(c.clone()));
    }
    if let Some(sid) = f.source_id {
        wh.push("i.source_id = ?".into());
        args.push(Value::Integer(sid));
    }
    if let Some(collection) = &f.collection {
        wh.push("i.collection=?".into());
        args.push(Value::Text(collection.clone()));
    }
    if f.with_issues {
        wh.push("EXISTS (SELECT 1 FROM issues x WHERE x.item_id = i.id)".into());
    }
    let where_sql = if wh.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", wh.join(" AND "))
    };
    let total: i64 = conn.query_row(
        &format!("SELECT COUNT(*) FROM items i JOIN sources s ON s.id = i.source_id{where_sql}"),
        params_from_iter(args.iter()),
        |r| r.get(0),
    )?;
    let order = match f.order.as_deref() {
        Some("textures") => "i.texture_count DESC",
        Some("name") => "COALESCE(i.label,i.slot_code) COLLATE NOCASE,i.drawable",
        Some("index") => "i.drawable",
        _ => "i.gender, i.kind, i.slot_index, i.collection, i.drawable",
    };
    let sql =
        format!("{}{where_sql} ORDER BY {order}, i.id LIMIT {limit} OFFSET {offset}", item_select(conn)?);
    let mut st = conn.prepare(&sql)?;
    let rows = st
        .query_map(params_from_iter(args.iter()), item_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Page {
        total,
        offset,
        rows,
    })
}

pub fn get_item(conn: &Connection, id: i64) -> Result<ItemDetail> {
    let item = conn
        .query_row(&format!("{} WHERE i.id = ?1",item_select(conn)?), [id], item_row)
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("item {id}")))?;
    let files: Vec<FileRow> = {
        let mut st = conn.prepare(&format!(
            "{FILE_SELECT} WHERE item_id = ?1 ORDER BY role, texture_letter, race, file_name"
        ))?;
        let r = st.query_map([id], file_row)?;
        r.collect::<Result<_, _>>()?
    };
    let mut tex_st = conn.prepare(
        "SELECT name, width, height, format, compressed, levels, data_size FROM ytd_textures WHERE file_id = ?1 ORDER BY idx",
    )?;
    let mut drawables = Vec::new();
    let mut physics = Vec::new();
    let mut variations = Vec::new();
    for f in files {
        match f.role.as_deref() {
            Some("drawable") => drawables.push(f),
            Some("physics") => physics.push(f),
            Some("texture") => {
                let textures = tex_st
                    .query_map([f.id], |r| {
                        Ok(InnerTexture {
                            name: r.get(0)?,
                            width: r.get(1)?,
                            height: r.get(2)?,
                            format: r.get(3)?,
                            compressed: r.get(4)?,
                            levels: r.get(5)?,
                            data_size: r.get(6)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                variations.push(TextureVariation { file: f, textures });
            }
            _ => {}
        }
    }
    let issues = crate::validate::issues_for_item(conn, id)?;
    Ok(ItemDetail {
        item,
        drawables,
        physics,
        variations,
        issues,
    })
}

/// Only the two indexed files needed by a thumbnail, without expanding the
/// item's texture dictionaries or validation issues.
pub(crate) fn thumbnail_files(
    conn: &Connection,
    item: i64,
    variant: Option<i64>,
) -> Result<(Option<FileRow>, Option<FileRow>)> {
    let first = |role: &str, file: Option<i64>| -> Result<Option<FileRow>> {
        Ok(conn
            .query_row(
                &format!(
                    "{FILE_SELECT} WHERE item_id = ?1 AND role = ?2 AND (?3 IS NULL OR id = ?3)
                ORDER BY texture_letter, race, file_name LIMIT 1"
                ),
                rusqlite::params![item, role, file],
                file_row,
            )
            .optional()?)
    };
    let model = first("drawable", None)?;
    let texture = first("texture", variant)?;
    if variant.is_some() && texture.is_none() {
        return Err(CoreError::NotFound(
            "Texturvariante des Kleidungsstücks".into(),
        ));
    }
    Ok((model, texture))
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TextureFilter {
    pub search: Option<String>,
    pub format: Option<String>,
    /// `oversized`, `uncompressed`, `nomips`, `npot`
    pub problem: Option<String>,
    pub max_size: Option<i64>,
    pub sort: TextureSort,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TextureSort {
    #[default]
    Name,
    ResolutionDesc,
    ResolutionAsc,
    MemoryDesc,
    MemoryAsc,
    FileSizeDesc,
    FileSizeAsc,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextureRow {
    pub texture_id: i64,
    pub file_id: i64,
    pub file_name: String,
    pub abs_path: String,
    pub item_id: Option<i64>,
    pub texture_letter: Option<String>,
    pub name: String,
    pub width: i64,
    pub height: i64,
    pub format: String,
    pub compressed: bool,
    pub levels: i64,
    pub data_size: Option<i64>,
    pub file_size: i64,
}

pub fn list_textures(
    conn: &Connection,
    f: &TextureFilter,
    offset: i64,
    limit: i64,
) -> Result<Page<TextureRow>> {
    let (offset, limit) = clamp_page(offset, limit);
    let mut wh: Vec<String> = Vec::new();
    let mut args: Vec<Value> = Vec::new();
    if let Some(s) = f.search.as_deref().filter(|s| !s.trim().is_empty()) {
        wh.push("(fl.file_name LIKE ? ESCAPE '\\' OR t.name LIKE ? ESCAPE '\\')".into());
        args.push(Value::Text(like_pattern(s)));
        args.push(Value::Text(like_pattern(s)));
    }
    if let Some(fm) = &f.format {
        wh.push("t.format = ?".into());
        args.push(Value::Text(fm.clone()));
    }
    match f.problem.as_deref() {
        Some("oversized") => {
            wh.push("MAX(t.width, t.height) > ?".into());
            args.push(Value::Integer(f.max_size.unwrap_or(2048)));
        }
        Some("uncompressed") => wh.push("t.compressed = 0".into()),
        Some("nomips") => wh.push("t.levels <= 1 AND MAX(t.width, t.height) > 4".into()),
        Some("npot") => {
            wh.push("((t.width & (t.width - 1)) != 0 OR (t.height & (t.height - 1)) != 0)".into())
        }
        _ => {}
    }
    let where_sql = if wh.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", wh.join(" AND "))
    };
    let from = "FROM ytd_textures t JOIN files fl ON fl.id = t.file_id";
    let total: i64 = conn.query_row(
        &format!("SELECT COUNT(*) {from}{where_sql}"),
        params_from_iter(args.iter()),
        |r| r.get(0),
    )?;
    let order = match f.sort {
        TextureSort::Name => "",
        TextureSort::ResolutionDesc => "MAX(t.width, t.height) DESC, t.width * t.height DESC, ",
        TextureSort::ResolutionAsc => "MAX(t.width, t.height), t.width * t.height, ",
        TextureSort::MemoryDesc => "t.data_size DESC NULLS LAST, ",
        TextureSort::MemoryAsc => "t.data_size ASC NULLS LAST, ",
        TextureSort::FileSizeDesc => "fl.size DESC, ",
        TextureSort::FileSizeAsc => "fl.size, ",
    };
    let sql = format!(
        "SELECT t.id, fl.id, fl.file_name, fl.abs_path, fl.item_id, fl.texture_letter, t.name, t.width, t.height, t.format,
                t.compressed, t.levels, t.data_size, fl.size
         {from}{where_sql} ORDER BY {order}fl.file_name, fl.id, t.idx LIMIT {limit} OFFSET {offset}"
    );
    let mut st = conn.prepare(&sql)?;
    let rows = st
        .query_map(params_from_iter(args.iter()), |r| {
            Ok(TextureRow {
                texture_id: r.get(0)?,
                file_id: r.get(1)?,
                file_name: r.get(2)?,
                abs_path: r.get(3)?,
                item_id: r.get(4)?,
                texture_letter: r.get(5)?,
                name: r.get(6)?,
                width: r.get(7)?,
                height: r.get(8)?,
                format: r.get(9)?,
                compressed: r.get(10)?,
                levels: r.get(11)?,
                data_size: r.get(12)?,
                file_size: r.get(13)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Page {
        total,
        offset,
        rows,
    })
}

pub fn texture_formats(conn: &Connection) -> Result<Vec<(String, i64)>> {
    let mut st =
        conn.prepare("SELECT format, COUNT(*) FROM ytd_textures GROUP BY format ORDER BY 2 DESC")?;
    let r = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(r.collect::<Result<_, _>>()?)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceRow {
    pub id: i64,
    pub root_path: String,
    pub resource_name: String,
    pub manifest_kind: String,
    pub manifest: Option<gta_formats::fxmanifest::FxManifest>,
    pub imported_at: String,
    pub files: i64,
    pub items: i64,
    pub bytes: i64,
}

pub fn list_sources(conn: &Connection) -> Result<Vec<SourceRow>> {
    let mut st = conn.prepare(
        "SELECT s.id, s.root_path, s.resource_name, s.manifest_kind, s.manifest_json, s.imported_at,
                (SELECT COUNT(*) FROM files f WHERE f.source_id = s.id),
                (SELECT COUNT(*) FROM items i WHERE i.source_id = s.id),
                (SELECT COALESCE(SUM(size), 0) FROM files f WHERE f.source_id = s.id)
         FROM sources s ORDER BY s.resource_name",
    )?;
    let rows = st.query_map([], |r| {
        let json: Option<String> = r.get(4)?;
        Ok(SourceRow {
            id: r.get(0)?,
            root_path: r.get(1)?,
            resource_name: r.get(2)?,
            manifest_kind: r.get(3)?,
            manifest: json.and_then(|j| serde_json::from_str(&j).ok()),
            imported_at: r.get(5)?,
            files: r.get(6)?,
            items: r.get(7)?,
            bytes: r.get(8)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get_file(conn: &Connection, id: i64) -> Result<FileRow> {
    conn.query_row(&format!("{FILE_SELECT} WHERE id = ?1"), [id], file_row)
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("file {id}")))
}

/// Set a user facing label for an item (index only, files are not renamed).
pub fn set_item_label(conn: &Connection, id: i64, label: Option<&str>) -> Result<()> {
    let label = label.map(str::trim).filter(|s| !s.is_empty());
    let n = conn.execute(
        "UPDATE items SET label = ?2 WHERE id = ?1",
        rusqlite::params![id, label],
    )?;
    if n == 0 {
        return Err(CoreError::NotFound(format!("item {id}")));
    }
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceGroup {
    pub collection: String,
    pub gender: String,
    pub kind: String,
    pub slot_code: String,
    pub items: i64,
    pub models: i64,
    pub dictionaries: i64,
    pub bytes: i64,
    pub flagged: i64,
}

/// Aggregate once per item before grouping to avoid multiplying sizes by issue count.
pub fn resource_groups(conn: &Connection, source: i64) -> Result<Vec<ResourceGroup>> {
    let mut query=conn.prepare(
        "WITH totals AS (
          SELECT i.id,i.collection,COALESCE(i.gender,'unknown') gender,i.kind,i.slot_code,
           SUM(CASE WHEN f.ext='ydd' THEN 1 ELSE 0 END) models,
           SUM(CASE WHEN f.ext='ytd' THEN 1 ELSE 0 END) dictionaries,
           COALESCE(SUM(f.size),0) bytes, EXISTS(SELECT 1 FROM issues x WHERE x.item_id=i.id) flagged
          FROM items i LEFT JOIN files f ON f.item_id=i.id WHERE i.source_id=? GROUP BY i.id
        ) SELECT collection,gender,kind,slot_code,COUNT(*),SUM(models),SUM(dictionaries),SUM(bytes),SUM(flagged)
          FROM totals GROUP BY collection,gender,kind,slot_code ORDER BY collection,gender,kind,slot_code")?;
    let rows = query.query_map([source], |r| {
        Ok(ResourceGroup {
            collection: r.get(0)?,
            gender: r.get(1)?,
            kind: r.get(2)?,
            slot_code: r.get(3)?,
            items: r.get(4)?,
            models: r.get(5)?,
            dictionaries: r.get(6)?,
            bytes: r.get(7)?,
            flagged: r.get(8)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}
