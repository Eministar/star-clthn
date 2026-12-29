//! Importing clothing resources into a project index.
//!
//! The import never modifies or copies source files. It
//! 1. discovers resources (folders with `fxmanifest.lua` / `__resource.lua`),
//! 2. hashes and parses relevant files in a bounded worker pool,
//! 3. writes results in chunked transactions (incremental: unchanged files,
//!    identified by size + mtime, are skipped),
//! 4. groups files into clothing items (drawable + texture variations).

use crate::db;
use crate::error::{CoreError, Result};
use crate::fsutil;
use crate::jobs::JobCtx;
use crate::project::Project;
use gta_formats::naming::{self, AssetRole, ItemKey};
use gta_formats::rsc7::{Resource, Rsc7Header};
use gta_formats::{fxmanifest, ytd};
use rayon::prelude::*;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

const RELEVANT_EXT: &[&str] = &["ydd", "ytd", "yld", "ymt", "meta"];
const RSC_EXT: &[&str] = &["ydd", "ytd", "yld", "ymt"];
const MAX_FILE_BYTES: u64 = 1 << 30;
const CHUNK: usize = 256;

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub sources: usize,
    pub files_seen: usize,
    pub files_processed: usize,
    pub files_unchanged: usize,
    pub files_removed: usize,
    pub items: usize,
    pub damaged_files: usize,
    pub duration_ms: u128,
}

struct DiscoveredSource {
    root: PathBuf,
    resource_name: String,
    manifest: Option<(PathBuf, bool)>,
    files: Vec<PathBuf>,
    /// The whole root was scanned, so missing rows may be deleted.
    full_scan: bool,
}

fn ext_of(p: &Path) -> Option<String> {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
}

fn is_relevant(p: &Path) -> bool {
    !crate::fsutil::is_apple_double(p)
        && ext_of(p)
            .map(|e| RELEVANT_EXT.contains(&e.as_str()))
            .unwrap_or(false)
}

fn manifest_in(dir: &Path) -> Option<(PathBuf, bool)> {
    let fx = dir.join("fxmanifest.lua");
    if fx.is_file() {
        return Some((fx, false));
    }
    let legacy = dir.join("__resource.lua");
    legacy.is_file().then_some((legacy, true))
}

fn dir_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| p.display().to_string())
}

fn discover(
    inputs: &[PathBuf],
    existing_roots: &[PathBuf],
    ctx: &JobCtx,
) -> Result<Vec<DiscoveredSource>> {
    let mut by_root: BTreeMap<PathBuf, DiscoveredSource> = BTreeMap::new();
    let mut scanned = 0u64;
    let existing_root_of = |p: &Path| {
        existing_roots
            .iter()
            .filter(|r| p.starts_with(r))
            .max_by_key(|r| r.as_os_str().len())
            .cloned()
    };
    for input in inputs {
        let input = std::path::absolute(input).map_err(|e| CoreError::io(input, e))?;
        let meta = std::fs::metadata(&input).map_err(|e| CoreError::io(&input, e))?;
        if meta.is_file() {
            if !is_relevant(&input) {
                continue;
            }
            // Attach to an already imported resource containing the file, else its folder.
            let root = existing_root_of(&input)
                .unwrap_or_else(|| input.parent().unwrap_or(&input).to_path_buf());
            let entry = by_root
                .entry(root.clone())
                .or_insert_with(|| DiscoveredSource {
                    resource_name: dir_name(&root),
                    manifest: manifest_in(&root),
                    root: root.clone(),
                    files: Vec::new(),
                    full_scan: false,
                });
            entry.files.push(input);
            continue;
        }
        // Directory: find resource roots and relevant files in one walk.
        // Resource roots: folders with a manifest, or loose folders with a `stream` sub folder.
        let mut roots: Vec<(PathBuf, Option<(PathBuf, bool)>)> = Vec::new();
        let mut files: Vec<PathBuf> = Vec::new();
        for e in walkdir::WalkDir::new(&input).follow_links(false) {
            let e = match e {
                Ok(e) => e,
                Err(err) => {
                    tracing::warn!(%err, "skipping unreadable entry");
                    continue;
                }
            };
            if e.file_type().is_dir() {
                if let Some(m) = manifest_in(e.path()) {
                    roots.push((e.path().to_path_buf(), Some(m)));
                } else if e.path().join("stream").is_dir() {
                    roots.push((e.path().to_path_buf(), None));
                }
            } else if e.file_type().is_file() && is_relevant(e.path()) {
                files.push(e.into_path());
                scanned += 1;
                if scanned.is_multiple_of(2000) {
                    ctx.check()?;
                    ctx.progress("discover", scanned, 0);
                }
            }
        }
        roots.sort_by_key(|(r, _)| std::cmp::Reverse(r.as_os_str().len()));
        for (r, m) in &roots {
            by_root
                .entry(r.clone())
                .or_insert_with(|| DiscoveredSource {
                    root: r.clone(),
                    resource_name: dir_name(r),
                    manifest: m.clone(),
                    files: Vec::new(),
                    full_scan: true,
                });
        }
        // A folder inside an imported resource (e.g. its stream/) belongs to that resource.
        let loose_root = existing_root_of(&input).unwrap_or_else(|| input.clone());
        for f in files {
            let root = roots
                .iter()
                .find(|(r, _)| f.starts_with(r))
                .map(|(r, _)| r.clone())
                .unwrap_or_else(|| loose_root.clone());
            let full_scan = root.starts_with(&input);
            let entry = by_root
                .entry(root.clone())
                .or_insert_with(|| DiscoveredSource {
                    root: root.clone(),
                    resource_name: dir_name(&root),
                    manifest: None,
                    files: Vec::new(),
                    // A plain folder that contains resources is only a container;
                    // its own loose files are still fully scanned.
                    full_scan,
                });
            entry.files.push(f);
        }
    }
    Ok(by_root.into_values().collect())
}

struct Processed {
    abs: String,
    rel: String,
    file_name: String,
    ext: String,
    size: i64,
    mtime: i64,
    in_stream: bool,
    hash: Option<String>,
    rsc_version: Option<u32>,
    parse_error: Option<String>,
    textures: Vec<ytd::YtdTexture>,
}

fn mtime_ms(m: &std::fs::Metadata) -> i64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn rel_path(root: &Path, file: &Path) -> String {
    file.strip_prefix(root)
        .unwrap_or(file)
        .to_string_lossy()
        .replace('\\', "/")
}

fn process_file(root: &Path, path: &Path, size: i64, mtime: i64) -> Processed {
    let ext = ext_of(path).unwrap_or_default();
    let rel = rel_path(root, path);
    let in_stream = rel
        .to_ascii_lowercase()
        .split('/')
        .rev()
        .skip(1)
        .any(|c| c == "stream");
    let mut p = Processed {
        abs: path.display().to_string(),
        file_name: path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default(),
        rel,
        ext: ext.clone(),
        size,
        mtime,
        in_stream,
        hash: None,
        rsc_version: None,
        parse_error: None,
        textures: Vec::new(),
    };
    let bytes = match fsutil::read_limited(path, MAX_FILE_BYTES) {
        Ok(b) => b,
        Err(e) => {
            p.parse_error = Some(format!("cannot read file: {e}"));
            return p;
        }
    };
    p.hash = Some(blake3::hash(&bytes).to_hex().to_string());
    if !RSC_EXT.contains(&ext.as_str()) {
        return p;
    }
    match Rsc7Header::parse(&bytes) {
        Ok(h) => p.rsc_version = Some(h.version),
        Err(e) => {
            p.parse_error = Some(e.to_string());
            return p;
        }
    }
    if ext == "ytd" {
        match ytd::parse(&bytes) {
            Ok(d) => p.textures = d.textures,
            Err(e) => p.parse_error = Some(e.to_string()),
        }
    } else if let Err(e) = Resource::from_bytes(&bytes) {
        // Full decompression verifies the integrity of the container.
        p.parse_error = Some(e.to_string());
    }
    p
}

fn upsert_source(conn: &Connection, s: &DiscoveredSource) -> Result<i64> {
    let mut manifest_hash = None;
    let (kind, json) = match &s.manifest {
        Some((path, legacy)) => {
            let text = std::fs::read(path)
                .map(|b| {
                    manifest_hash = Some(blake3::hash(&b).to_hex().to_string());
                    String::from_utf8_lossy(&b).into_owned()
                })
                .unwrap_or_default();
            let m = fxmanifest::parse(&text, *legacy);
            (
                if *legacy { "legacy" } else { "fxmanifest" },
                Some(serde_json::to_string(&m)?),
            )
        }
        None => ("none", None),
    };
    let id = conn.query_row(
        "INSERT INTO sources(root_path, resource_name, manifest_kind, manifest_json, imported_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(root_path) DO UPDATE SET resource_name = excluded.resource_name,
             manifest_kind = excluded.manifest_kind, manifest_json = excluded.manifest_json,
             imported_at = excluded.imported_at
         RETURNING id",
        params![
            s.root.display().to_string(),
            s.resource_name,
            kind,
            json,
            chrono::Utc::now().to_rfc3339()
        ],
        |r| r.get(0),
    )?;
    let key = format!("archive.manifest.{id}");
    if let Some(hash) = manifest_hash {
        conn.execute("INSERT OR REPLACE INTO meta(key,value) VALUES(?,?)",params![key,hash])?;
    } else {
        conn.execute("DELETE FROM meta WHERE key=?", [key])?;
    }
    Ok(id)
}

fn write_chunk(conn: &mut Connection, source_id: i64, chunk: &[Processed]) -> Result<()> {
    let tx = conn.transaction()?;
    {
        let mut up = tx.prepare_cached(
            "INSERT INTO files(source_id, abs_path, rel_path, file_name, ext, size, mtime, hash, in_stream,
                               rsc_version, parse_ok, parse_error)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(abs_path) DO UPDATE SET source_id = excluded.source_id, rel_path = excluded.rel_path,
                 file_name = excluded.file_name, ext = excluded.ext, size = excluded.size, mtime = excluded.mtime,
                 hash = excluded.hash, in_stream = excluded.in_stream, rsc_version = excluded.rsc_version,
                 parse_ok = excluded.parse_ok, parse_error = excluded.parse_error
             RETURNING id",
        )?;
        let mut del_tex = tx.prepare_cached("DELETE FROM ytd_textures WHERE file_id = ?1")?;
        let mut ins_tex = tx.prepare_cached(
            "INSERT INTO ytd_textures(file_id, idx, name, width, height, format, format_raw, compressed, levels, data_size)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        )?;
        for p in chunk {
            let id: i64 = up.query_row(
                params![
                    source_id,
                    p.abs,
                    p.rel,
                    p.file_name,
                    p.ext,
                    p.size,
                    p.mtime,
                    p.hash,
                    p.in_stream,
                    p.rsc_version,
                    p.parse_error.is_none(),
                    p.parse_error
                ],
                |r| r.get(0),
            )?;
            del_tex.execute([id])?;
            for (i, t) in p.textures.iter().enumerate() {
                ins_tex.execute(params![
                    id,
                    i as i64,
                    t.name,
                    t.width,
                    t.height,
                    t.format.name(),
                    t.format.to_raw(),
                    t.format.is_block_compressed(),
                    t.levels,
                    t.data_size.map(|v| v as i64)
                ])?;
            }
        }
    }
    tx.commit()?;
    Ok(())
}

#[derive(Default)]
struct ItemAgg {
    gender: Option<&'static str>,
    variant: Option<char>,
    has_model: bool,
    has_physics: bool,
    letters: BTreeSet<char>,
    files: Vec<i64>,
}

/// Rebuild clothing items of one source from its files' names.
pub fn regroup_source(conn: &mut Connection, source_id: i64) -> Result<usize> {
    let tx = conn.transaction()?;
    // User labels survive regrouping (keyed by the GTA identity of the item).
    let labels: HashMap<(String, String, i64, String, i64), String> = {
        let mut st = tx.prepare(
            "SELECT ped, kind, slot_index, collection, drawable, label FROM items WHERE source_id = ?1 AND label IS NOT NULL",
        )?;
        let r = st.query_map([source_id], |r| {
            Ok((
                (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?),
                r.get(5)?,
            ))
        })?;
        r.collect::<Result<_, _>>()?
    };
    tx.execute("DELETE FROM items WHERE source_id = ?1", [source_id])?;
    let rows: Vec<(i64, String, String, String)> = {
        let mut st =
            tx.prepare("SELECT id, rel_path, file_name, ext FROM files WHERE source_id = ?1")?;
        let r = st.query_map([source_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?;
        r.collect::<Result<_, _>>()?
    };
    let mut items: BTreeMap<ItemKey, ItemAgg> = BTreeMap::new();
    {
        let mut set_ok = tx.prepare_cached(
            "UPDATE files SET name_ok = 1, name_error = NULL, canonical_name = ?2, role = ?3, texture_letter = ?4, race = ?5, item_id = NULL WHERE id = ?1",
        )?;
        let mut set_err = tx.prepare_cached(
            "UPDATE files SET name_ok = 0, name_error = ?2, canonical_name = NULL, role = NULL, texture_letter = NULL, race = NULL, item_id = NULL WHERE id = ?1",
        )?;
        let mut set_role = tx.prepare_cached(
            "UPDATE files SET name_ok = 1, name_error = NULL, canonical_name = NULL, role = ?2, texture_letter = NULL, race = NULL, item_id = NULL WHERE id = ?1",
        )?;
        for (id, rel, file_name, ext) in &rows {
            match ext.as_str() {
                "ydd" | "ytd" | "yld" => {
                    let dir = rel.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
                    let ctx_ped = naming::ped_context_from_path(dir.split('/'));
                    match naming::parse_file_name(file_name, ctx_ped.as_deref()) {
                        Ok(n) => {
                            let (letter, race) = match &n.role {
                                AssetRole::Texture { letter, race } => {
                                    (Some(letter.to_string()), race.clone())
                                }
                                _ => (None, None),
                            };
                            set_ok.execute(params![
                                id,
                                n.canonical_file_name(),
                                n.role.as_str(),
                                letter,
                                race
                            ])?;
                            let agg = items.entry(n.item_key()).or_default();
                            agg.gender = n.gender.map(|g| g.as_str());
                            agg.files.push(*id);
                            match n.role {
                                AssetRole::Drawable { variant } => {
                                    agg.has_model = true;
                                    agg.variant = variant.or(agg.variant);
                                }
                                AssetRole::Physics { .. } => agg.has_physics = true,
                                AssetRole::Texture { letter, .. } => {
                                    agg.letters.insert(letter);
                                }
                            }
                        }
                        Err(e) => {
                            set_err.execute(params![id, e.to_string()])?;
                        }
                    }
                }
                "ymt" => {
                    set_role.execute(params![id, "ymt"])?;
                }
                _ => {
                    set_role.execute(params![id, ext])?;
                }
            }
        }
        let mut ins = tx.prepare_cached(
            "INSERT INTO items(source_id, ped, gender, kind, slot_index, slot_code, collection, drawable, variant,
                               has_model, has_physics, texture_count, label)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13) RETURNING id",
        )?;
        let mut link = tx.prepare_cached("UPDATE files SET item_id = ?2 WHERE id = ?1")?;
        for (k, a) in &items {
            let item_id: i64 = ins.query_row(
                params![
                    source_id,
                    k.ped,
                    a.gender,
                    k.slot.kind.as_str(),
                    k.slot.index,
                    k.slot.code(),
                    k.collection,
                    k.drawable,
                    a.variant.map(|c| c.to_string()),
                    a.has_model,
                    a.has_physics,
                    a.letters.len() as i64,
                    labels.get(&(
                        k.ped.clone(),
                        k.slot.kind.as_str().to_string(),
                        k.slot.index as i64,
                        k.collection.clone(),
                        k.drawable as i64
                    ))
                ],
                |r| r.get(0),
            )?;
            for f in &a.files {
                link.execute(params![f, item_id])?;
            }
        }
    }
    tx.commit()?;
    Ok(items.len())
}

/// Import files and folders. `workers` bounds parallel file processing.
pub fn import_paths(
    project: &Project,
    inputs: &[PathBuf],
    workers: usize,
    ctx: &JobCtx,
) -> Result<ImportReport> {
    let started = Instant::now();
    let mut conn = project.conn()?;
    let existing_roots: Vec<PathBuf> = {
        let mut st = conn.prepare("SELECT root_path FROM sources")?;
        let r = st.query_map([], |r| r.get::<_, String>(0))?;
        r.filter_map(|x| x.ok()).map(PathBuf::from).collect()
    };
    ctx.progress("discover", 0, 0);
    let sources = discover(inputs, &existing_roots, ctx)?;
    let total: usize = sources.iter().map(|s| s.files.len()).sum();
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(workers.max(1))
        .thread_name(|i| format!("import-worker-{i}"))
        .build()
        .map_err(|e| CoreError::Invalid(e.to_string()))?;

    let mut report = ImportReport {
        sources: sources.len(),
        files_seen: total,
        ..Default::default()
    };
    let mut done = 0u64;
    let mut touched = Vec::new();

    for src in &sources {
        ctx.check()?;
        let source_id = upsert_source(&conn, src)?;
        let changed_before = report.files_processed + report.files_removed;
        let known: HashMap<String, (i64, i64)> = {
            let mut st =
                conn.prepare("SELECT abs_path, size, mtime FROM files WHERE source_id = ?1")?;
            let r = st.query_map([source_id], |r| {
                Ok((r.get::<_, String>(0)?, (r.get(1)?, r.get(2)?)))
            })?;
            r.collect::<Result<_, _>>()?
        };
        let mut seen: HashSet<String> = HashSet::with_capacity(src.files.len());
        let mut todo: Vec<(PathBuf, i64, i64)> = Vec::new();
        for f in &src.files {
            let key = f.display().to_string();
            let Ok(m) = std::fs::metadata(f) else {
                continue;
            };
            let (size, mt) = (m.len() as i64, mtime_ms(&m));
            if known.get(&key) == Some(&(size, mt)) {
                report.files_unchanged += 1;
                done += 1;
            } else {
                todo.push((f.clone(), size, mt));
            }
            seen.insert(key);
        }
        for chunk in todo.chunks(CHUNK) {
            ctx.check()?;
            let processed: Vec<Processed> = pool.install(|| {
                chunk
                    .par_iter()
                    .map(|(p, s, m)| process_file(&src.root, p, *s, *m))
                    .collect()
            });
            report.damaged_files += processed.iter().filter(|p| p.parse_error.is_some()).count();
            write_chunk(&mut conn, source_id, &processed)?;
            report.files_processed += processed.len();
            done += processed.len() as u64;
            ctx.progress("process", done, total as u64);
        }
        if src.full_scan {
            let stale: Vec<&String> = known.keys().filter(|k| !seen.contains(*k)).collect();
            if !stale.is_empty() {
                let tx = conn.transaction()?;
                {
                    let mut del = tx.prepare_cached("DELETE FROM files WHERE abs_path = ?1")?;
                    for k in &stale {
                        del.execute([k])?;
                    }
                }
                tx.commit()?;
                report.files_removed += stale.len();
            }
        }
        let unchanged_source = report.files_processed + report.files_removed == changed_before;
        let has_items: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM items WHERE source_id = ?1)",
            [source_id],
            |r| r.get(0),
        )?;
        // Regroup only what changed (or was never grouped, e.g. after a cancelled import).
        if !unchanged_source || !has_items {
            touched.push(source_id);
        }
    }

    for (i, sid) in touched.iter().enumerate() {
        ctx.check()?;
        ctx.progress("group", i as u64, touched.len() as u64);
        regroup_source(&mut conn, *sid)?;
    }
    remove_orphaned_items(&mut conn)?;
    report.items =
        conn.query_row("SELECT COUNT(*) FROM items", [], |r| r.get::<_, i64>(0))? as usize;
    report.duration_ms = started.elapsed().as_millis();
    db::set_meta(&conn, "last_import", &chrono::Utc::now().to_rfc3339())?;
    ctx.progress("done", total as u64, total as u64);
    let _ = project.touch();
    tracing::info!(?report, "import finished");
    Ok(report)
}

/// Files belong to one source. When an overlapping import moved them to another one, the
/// previous source keeps items without files: hand over their labels, then drop them.
fn remove_orphaned_items(conn: &mut Connection) -> Result<()> {
    const ORPHANED: &str = "NOT EXISTS (SELECT 1 FROM files f WHERE f.item_id = o.id)";
    let tx = conn.transaction()?;
    let sources: Vec<i64> = {
        let mut st = tx.prepare(&format!(
            "SELECT DISTINCT o.source_id FROM items o WHERE {ORPHANED}"
        ))?;
        let r = st.query_map([], |r| r.get(0))?;
        r.collect::<Result<_, _>>()?
    };
    if sources.is_empty() {
        return Ok(());
    }
    let labelled: Vec<i64> = {
        let mut st = tx.prepare(&format!(
            "SELECT o.id FROM items o WHERE o.label IS NOT NULL AND {ORPHANED}"
        ))?;
        let r = st.query_map([], |r| r.get(0))?;
        r.collect::<Result<_, _>>()?
    };
    for id in labelled {
        tx.execute(
            "UPDATE items SET label = o.label FROM items o
             WHERE o.id = ?1 AND items.id <> o.id AND items.label IS NULL
               AND items.ped = o.ped AND items.kind = o.kind AND items.slot_index = o.slot_index
               AND items.collection = o.collection AND items.drawable = o.drawable",
            [id],
        )?;
    }
    tx.execute(
        &format!("DELETE FROM items WHERE id IN (SELECT o.id FROM items o WHERE {ORPHANED})"),
        [],
    )?;
    for id in sources {
        tx.execute(
            "DELETE FROM sources WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM files WHERE source_id = ?1)",
            [id],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// Remove an imported source (only the index entry; files on disk are untouched).
pub fn remove_source(project: &Project, source_id: i64) -> Result<()> {
    let conn = project.conn()?;
    let n = conn.execute("DELETE FROM sources WHERE id = ?1", [source_id])?;
    if n == 0 {
        return Err(CoreError::NotFound(format!("source {source_id}")));
    }
    conn.execute(
        "DELETE FROM issues WHERE item_id IS NOT NULL AND item_id NOT IN (SELECT id FROM items)",
        [],
    )?;
    Ok(())
}

pub fn source_id_for_root(conn: &Connection, root: &str) -> Result<Option<i64>> {
    Ok(conn
        .query_row("SELECT id FROM sources WHERE root_path = ?1", [root], |r| {
            r.get(0)
        })
        .optional()?)
}
