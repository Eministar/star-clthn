//! Static streaming estimates. Never treat file sizes as runtime measurements.
use crate::{jobs::JobCtx, preview, project::Project, CoreError, Engine, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Default, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Lod {
    vertices: u64,
    triangles: u64,
    geometry_bytes: u64,
}
#[derive(Default, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Model {
    lods: BTreeMap<String, Lod>,
    embedded_bytes: u64,
    missing_buffers: u64,
}
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    id: i64,
    label: String,
    disk_bytes: u64,
    texture_bytes: u64,
    geometry_bytes: u64,
    unknown_textures: u64,
    duplicates: u64,
    models: Vec<(String, Model)>,
    warnings: Vec<String>,
    tips: Vec<&'static str>,
}
impl Item {
    fn memory(&self) -> u64 {
        self.texture_bytes + self.geometry_bytes
    }
    fn advise(&mut self) {
        if self.texture_bytes >= 32 * 1024 * 1024 {
            self.tips.push("textureBudget")
        }
        if self
            .models
            .iter()
            .any(|(_, m)| m.lods.values().any(|l| l.triangles >= 30000))
        {
            self.tips.push("denseMesh")
        }
        if self.models.iter().any(|(_, m)| m.lods.len() == 1) {
            self.tips.push("singleLod")
        }
        if self.duplicates > 0 {
            self.tips.push("duplicates")
        }
        if self.unknown_textures > 0
            || !self.warnings.is_empty()
            || self.models.iter().any(|(_, m)| m.missing_buffers > 0)
        {
            self.tips.push("incomplete")
        }
    }
}
fn inspect(path: &Path, hash: &str) -> Result<Model> {
    let mut model = Model::default();
    let data =
        crate::fsutil::read_limited(path, 128 * 1024 * 1024).map_err(|e| CoreError::io(path, e))?;
    if blake3::hash(&data).to_hex().as_str() != hash {
        return Err(CoreError::Invalid("Reimport required".into()));
    }
    for entry in preview::indexed_model(data)? {
        let d = entry.drawable;
        if let Some(group) = d.shader_group {
            model.embedded_bytes += group
                .textures
                .iter()
                .map(|t| t.pixel_data.len() as u64)
                .sum::<u64>();
        }
        for lod in d.lods {
            let stats = model.lods.entry(lod.level.as_str().into()).or_default();
            for geo in lod.models.iter().flat_map(|m| &m.geometries) {
                if geo.vertex_buffer.is_none() || geo.index_buffer.is_none() {
                    model.missing_buffers += 1
                }
                stats.vertices += geo.vertices_count as u64;
                stats.triangles += (geo.indices_count / 3) as u64;
                stats.geometry_bytes += geo.vertices_count as u64 * geo.vertex_stride as u64
                    + geo.indices_count as u64 * 2;
            }
        }
    }
    Ok(model)
}

fn scan(p: &Project, source: i64, ctx: &JobCtx, out: Option<PathBuf>) -> Result<Value> {
    let mut conn = p.conn()?;
    let tx = conn.transaction()?;
    let resource: String = tx.query_row(
        "SELECT resource_name FROM sources WHERE id=?",
        [source],
        |r| r.get(0),
    )?;
    let (disk, count): (i64, i64) = tx.query_row(
        "SELECT coalesce(sum(size),0),count(*) FROM files WHERE source_id=?",
        [source],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let count = count.max(0) as u64;
    let mut items = BTreeMap::<i64, Item>::new();
    let mut duplicates = BTreeMap::<String, Vec<i64>>::new();
    let mut stmt=tx.prepare("SELECT i.id, i.ped,i.collection,i.slot_code,i.drawable, f.id,f.rel_path,f.abs_path,f.size,f.hash,f.ext,
      (SELECT sum(data_size) FROM ytd_textures WHERE file_id=f.id),
      (SELECT count(*) FROM ytd_textures WHERE file_id=f.id AND data_size IS NULL),
      (SELECT count(*) FROM ytd_textures WHERE file_id=f.id AND (width>2048 OR height>2048)),
      (SELECT count(*) FROM ytd_textures WHERE file_id=f.id AND levels<2 AND max(width,height)>=512)
      FROM files f JOIN items i ON i.id=f.item_id WHERE f.source_id=? ORDER BY f.id")?;
    let mut rows = stmt.query([source])?;
    let mut done = 0;
    while let Some(r) = rows.next()? {
        ctx.check()?;
        let id = r.get(0)?;
        let item = items.entry(id).or_default();
        item.id = id;
        if item.label.is_empty() {
            item.label = format!(
                "{} {} {}_{:03}",
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?
            );
        }
        item.disk_bytes += r.get::<_, i64>(8)?.max(0) as u64;
        let hash = r.get::<_, Option<String>>(9)?.unwrap_or_default();
        if !hash.is_empty() {
            duplicates.entry(hash.clone()).or_default().push(r.get(5)?);
        }
        match r.get::<_, String>(10)?.as_str() {
            "ydd" => {
                let file = r.get::<_, String>(6)?;
                match inspect(Path::new(&r.get::<_, String>(7)?), &hash) {
                    Ok(m) => {
                        item.geometry_bytes +=
                            m.lods.values().map(|l| l.geometry_bytes).sum::<u64>();
                        item.texture_bytes += m.embedded_bytes;
                        item.models.push((file, m));
                    }
                    Err(e) => item.warnings.push(format!("{file}: {e}")),
                }
            }
            "ytd" => {
                let bytes = r.get::<_, Option<i64>>(11)?.map(|x| x.max(0) as u64);
                item.texture_bytes += bytes.unwrap_or_default();
                item.unknown_textures +=
                    (r.get::<_, i64>(12)? as u64).max(u64::from(bytes.is_none()));
                for (column, tip) in [(13, "largeTexture"), (14, "mipmaps")] {
                    if r.get::<_, i64>(column)? > 0 && !item.tips.contains(&tip) {
                        item.tips.push(tip)
                    }
                }
            }
            _ => {}
        }
        done += 1;
        if done % 32 == 0 {
            ctx.progress("Streaming", done, count);
        }
    }
    drop(rows);
    drop(stmt);
    duplicates.retain(|_, ids| ids.len() > 1);
    let mut query = tx.prepare_cached("SELECT item_id FROM files WHERE id=?")?;
    for id in duplicates.values().flatten() {
        let key: i64 = query.query_row([id], |r| r.get(0))?;
        if let Some(i) = items.get_mut(&key) {
            i.duplicates += 1;
        }
    }
    drop(query);
    tx.commit()?;
    let mut items: Vec<_> = items.into_values().collect();
    for i in &mut items {
        i.advise();
    }
    items.sort_by_key(|i| std::cmp::Reverse(i.memory()));
    let mut summary = json!({"resource":resource,"sourceId":source,"items":items.len(),"diskBytes":disk,"files":count,
        "analyzedFiles":done,"duplicateGroups":duplicates.len(),"incomplete":items.iter().filter(|i|i.tips.contains(&"incomplete")).count(),
        "estimatedTextureBytes":items.iter().map(|i|i.texture_bytes).sum::<u64>(),
        "estimatedGeometryBytes":items.iter().map(|i|i.geometry_bytes).sum::<u64>(),
        "method":"Static index snapshot, all linked variants and LODs, 16-bit indices. No runtime measurements or deduplication."});
    ctx.check()?;
    if let Some(path) = out {
        let parent = path
            .parent()
            .ok_or_else(|| CoreError::Invalid("Output".into()))?;
        let mut file =
            tempfile::NamedTempFile::new_in(parent).map_err(|e| CoreError::io(parent, e))?;
        #[derive(Serialize)]
        struct Export<'a> {
            summary: &'a Value,
            items: &'a [Item],
            duplicates: &'a BTreeMap<String, Vec<i64>>,
        }
        let mut buf = std::io::BufWriter::new(&mut file);
        serde_json::to_writer(
            &mut buf,
            &Export {
                summary: &summary,
                items: &items,
                duplicates: &duplicates,
            },
        )?;
        buf.flush().map_err(|e| CoreError::io(&path, e))?;
        drop(buf);
        ctx.check()?;
        file.persist_noclobber(&path)
            .map_err(|e| CoreError::io(&path, e.error))?;
        summary["outputPath"] = json!(path);
    }
    summary["top"] = json!(items.iter().take(15).collect::<Vec<_>>());
    ctx.progress("Streaming", count, count);
    Ok(summary)
}
impl Engine {
    pub fn start_streaming(
        self: &Arc<Self>,
        project: &str,
        source: i64,
        out: Option<PathBuf>,
    ) -> Result<u64> {
        let p = self.current()?;
        if p.manifest().id != project
            || out.as_ref().is_some_and(|p| {
                !p.is_absolute()
                    || p.extension()
                        .is_none_or(|x| !x.eq_ignore_ascii_case("json"))
                    || p.exists()
            })
        {
            return Err(CoreError::Invalid(
                "Check project and choose a new JSON path".into(),
            ));
        }
        Ok(self.jobs.spawn("streaming", "Streaming", move |ctx| {
            scan(&p, source, ctx, out)
        }))
    }
}
