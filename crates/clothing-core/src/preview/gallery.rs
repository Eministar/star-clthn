use super::*;
use crate::{organization, project::Project};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::json;
use std::io::Write;

pub(super) fn custom(c: &Connection, id: i64) -> Result<Option<Thumbnail>> {
    if !c.table_exists(None, "star_covers")? {
        return Ok(None);
    }
    let key = organization::identity(c, id)?;
    Ok(c.query_row(
        "SELECT png FROM star_covers WHERE identity=? AND length(png)<=1048576",
        [key],
        |r| {
            Ok(Thumbnail {
                kind: "custom",
                png: r.get(0)?,
            })
        },
    )
    .optional()?)
}
pub fn cover(project: &Project, id: i64, revision: &str, file: Option<&Path>) -> Result<()> {
    let png = if let Some(file) = file {
        let bytes =
            fsutil::read_limited(file, 16 * 1024 * 1024).map_err(|e| CoreError::io(file, e))?;
        let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .map_err(invalid)?;
        if !matches!(
            reader.format(),
            Some(image::ImageFormat::Png | image::ImageFormat::Jpeg)
        ) {
            return Err(invalid("PNG/JPEG"));
        }
        let mut limit = image::Limits::default();
        limit.max_image_width = Some(8192);
        limit.max_image_height = Some(8192);
        limit.max_alloc = Some(96 * 1024 * 1024);
        reader.limits(limit);
        let img = reader
            .decode()
            .map_err(invalid)?
            .thumbnail(384, 384)
            .to_rgba8();
        Some(texture_tools::png_bytes(&img).map_err(invalid)?)
    } else {
        None
    };
    let mut c = project.conn()?;
    let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    if organization::get(&tx, id)?.revision != revision {
        return Err(invalid("Item changed"));
    }
    let key = organization::identity(&tx, id)?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS star_covers(identity TEXT PRIMARY KEY,png BLOB NOT NULL,digest TEXT NOT NULL)",
    )?;
    if let Some(data) = png {
        tx.execute(
            "INSERT OR REPLACE INTO star_covers VALUES(?,?,?)",
            params![key, data, blake3::hash(&data).to_hex().to_string()],
        )?;
    } else {
        tx.execute("DELETE FROM star_covers WHERE identity=?", [key])?;
    }
    tx.commit()?;
    Ok(())
}
impl Engine {
    pub fn start_thumbnails(
        self: &Arc<Self>,
        project: &str,
        ids: Vec<i64>,
        mode: String,
        variants: bool,
        out: Option<PathBuf>,
    ) -> Result<u64> {
        if ids.is_empty()
            || ids.len() > 500
            || !matches!(mode.as_str(), "model" | "auto" | "texture")
        {
            return Err(invalid("1–500 items, model/auto/texture"));
        }
        if out
            .as_ref()
            .is_some_and(|p| !p.is_absolute() || !p.is_dir())
        {
            return Err(invalid("Select an existing folder"));
        }
        let p = self.current()?;
        if p.manifest().id != project {
            return Err(invalid("Project changed"));
        }
        let e = self.clone();
        let limit = self.settings().thumbnail_cache_mib;
        let mut active = self.thumbnail_job.lock().unwrap_or_else(|e| e.into_inner());
        if *active {
            return Err(invalid("Thumbnail job already running"));
        }
        *active = true;
        let run = move |ctx: &crate::jobs::JobCtx| {
            struct Guard(Arc<Engine>);
            impl Drop for Guard {
                fn drop(&mut self) {
                    *self
                        .0
                        .thumbnail_job
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) = false;
                }
            }
            let _guard = Guard(e.clone());
            let c = p.conn()?;
            let mut list = Vec::new();
            for id in ids {
                ctx.check()?;
                let key = organization::identity(&c, id)?;
                if variants {
                    let mut q=c.prepare_cached("SELECT id FROM files WHERE item_id=? AND role='texture' ORDER BY texture_letter,race,id")?;
                    for row in q.query_map([id], |r| r.get::<_, i64>(0))? {
                        list.push((id, Some(row?), key.clone()));
                        if list.len() > 20000 {
                            return Err(invalid("Max 20000 variants"));
                        }
                    }
                } else {
                    list.push((id, None, key))
                }
            }
            let total = list.len();
            if total == 0 {
                return Err(invalid("No variants"));
            }
            let mut errors = vec![];
            let mut existing = 0;
            let mut done = 0;
            for (i, (item, variant, key)) in list.into_iter().enumerate() {
                ctx.check()?;
                if !Arc::ptr_eq(&p, &e.current()?) || organization::identity(&c, item)? != key {
                    return Err(invalid("Project or item changed"));
                }
                let result = (|| -> Result<bool> {
                    let image = e.clothing_thumbnail(item, variant, &mode, false, limit)?;
                    if !Arc::ptr_eq(&p, &e.current()?) || organization::identity(&c, item)? != key {
                        return Err(invalid("Project or item changed"));
                    }
                    if let Some(dir) = &out {
                        let target = dir.join(format!(
                            "item-{item}-{}-{mode}.png",
                            variant.map_or_else(|| "default".into(), |v| v.to_string())
                        ));
                        let mut tmp = tempfile::NamedTempFile::new_in(dir)
                            .map_err(|x| CoreError::io(dir, x))?;
                        tmp.write_all(&image.png)
                            .map_err(|x| CoreError::io(&target, x))?;
                        if let Err(x) = tmp.persist_noclobber(&target) {
                            if x.error.kind() == std::io::ErrorKind::AlreadyExists {
                                existing += 1;
                                return Ok(false);
                            }
                            return Err(CoreError::io(&target, x.error));
                        }
                    }
                    Ok(true)
                })();
                match result {
                    Ok(true) => done += 1,
                    Ok(false) => (),
                    Err(x) if errors.len() < 10 => errors.push(format!("{item}: {x}")),
                    Err(_) => {}
                }
                ctx.progress("PNG", (i + 1) as u64, total as u64);
                std::thread::yield_now();
            }
            if existing > 0 {
                errors.insert(0, format!("{existing} PNG already exist"));
            }
            if done != total {
                return Err(invalid(format!(
                    "{done}/{total} PNG · {}",
                    errors.join(" · ")
                )));
            }
            Ok(json!({"images":done,"directory":out}))
        };
        Ok(self.jobs.spawn("thumbnails", "PNG", run))
    }
}
