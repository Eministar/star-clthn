//! Open packs in a disposable index. Never run pack scripts or write to originals.
use crate::{import, jobs::JobCtx, CoreError, Engine, Result};
use gta_formats::naming;
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

fn bad(e: impl std::fmt::Display) -> CoreError {
    CoreError::Invalid(e.to_string())
}
fn ext(p: &Path) -> String {
    p.extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}
pub fn supported(p: &Path) -> bool {
    p.is_dir() || (p.is_file() && asset(p)) || archive_source(p).is_some()
}

// Explorer may expose a virtual ZIP folder with or without the .zip suffix.
// Never guess past an existing directory, or widen a subfolder to the whole ZIP.
fn archive_source(path: &Path) -> Option<(PathBuf, PathBuf)> {
    if path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return None;
    }
    for parent in path.ancestors() {
        if parent.is_dir() {
            break;
        }
        let archive = if ext(parent) == "zip" {
            parent.to_owned()
        } else {
            if parent.exists() {
                break;
            }
            let mut name = parent.file_name()?.to_owned();
            name.push(".zip");
            parent.with_file_name(name)
        };
        if archive.is_file() {
            return Some((archive, path.strip_prefix(parent).ok()?.to_owned()));
        }
    }
    None
}
fn asset(p: &Path) -> bool {
    matches!(ext(p).as_str(), "ydd" | "ytd" | "yld")
}
pub(crate) fn safe_path(s: &str) -> Result<PathBuf> {
    let s = s.replace('\\', "/");
    if s.len() > 512
        || s.split('/').any(|p| {
            let stem = p
                .split('.')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_uppercase();
            p.is_empty()
                || p.ends_with(['.', ' '])
                || p.chars().any(|c| c.is_control() || "<>:\"|?*".contains(c))
                || matches!(
                    stem.as_str(),
                    "CON" | "PRN" | "NUL" | "AUX" | "CONIN$" | "CONOUT$"
                )
                || ((stem.starts_with("COM") || stem.starts_with("LPT"))
                    && stem.chars().count() == 4)
        })
    {
        return Err(bad("Unsafe ZIP path"));
    }
    Ok(s.into())
}
/// `wanted` picks the entries by name; everything else in the ZIP is ignored.
pub(crate) fn unpack(
    path: &Path,
    scope: &Path,
    root: &Path,
    wanted: &dyn Fn(&Path) -> bool,
    ctx: &JobCtx,
) -> Result<Vec<PathBuf>> {
    let file = fs::File::open(path).map_err(|e| CoreError::io(path, e))?;
    let mut zip = zip::ZipArchive::new(file).map_err(bad)?;
    let total = zip.len();
    if total > 350_000 {
        return Err(bad("ZIP entry limit"));
    }
    let mut budget = 8u64 << 30;
    let mut seen = HashSet::new();
    let mut paths = Vec::new();
    for i in 0..total {
        ctx.check()?;
        if i % 64 == 0 {
            ctx.progress("ZIP", i as u64, total as u64)
        }
        let entry = zip.by_index(i).map_err(bad)?;
        let name = entry.name().map_err(bad)?;
        if entry.is_dir() || !wanted(Path::new(name.as_ref())) {
            continue;
        }
        let relative = safe_path(&name)?;
        if !relative.starts_with(scope) {
            continue;
        }
        if !entry.is_file()
            || entry.is_symlink()
            || entry.encrypted()
            || !seen.insert(relative.to_string_lossy().to_lowercase())
        {
            return Err(bad("ZIP contains an unsafe, encrypted or duplicate path"));
        }
        let size = entry.size();
        if size > 128 << 20 && asset(&relative) {
            return Err(bad("ZIP entry exceeds 128 MiB"));
        }
        budget = budget
            .checked_sub(size)
            .ok_or_else(|| bad("ZIP exceeds 8 GiB"))?;
        let dest = root.join(relative);
        let write = || -> std::io::Result<()> {
            fs::create_dir_all(dest.parent().unwrap())?;
            let mut out = fs::File::create_new(&dest)?;
            let n = std::io::copy(&mut entry.take(size + 1), &mut out)?;
            if n != size {
                return Err(std::io::ErrorKind::InvalidData.into());
            }
            out.flush()
        };
        write().map_err(|e| CoreError::io(&dest, e))?;
        paths.push(dest);
    }
    if paths.is_empty() {
        return Err(bad("No YDD/YTD assets in ZIP"));
    }
    Ok(paths)
}

// Permanent ZIP imports are isolated working copies. Keep each parent separate
// to avoid collisions between unrelated loose packs sharing the same slot/id.
pub(crate) fn inputs(
    paths: &[PathBuf],
    dd: &Path,
    ctx: &JobCtx,
) -> Result<(Vec<PathBuf>, Vec<tempfile::TempDir>)> {
    let mut result = vec![];
    let mut dirs = vec![];
    for path in paths {
        let Some((archive, scope)) = archive_source(path) else {
            result.push(path.clone());
            continue;
        };
        let base = dd.join("imports");
        fs::create_dir_all(&base).map_err(|e| CoreError::io(&base, e))?;
        let name = crate::fsutil::sanitize_file_name(
            path.file_stem().and_then(|s| s.to_str()).unwrap_or("zip"),
        );
        let dir = tempfile::Builder::new()
            .prefix(&format!("{}-", name.chars().take(40).collect::<String>()))
            .tempdir_in(&base)
            .map_err(|e| CoreError::io(&base, e))?;
        result.extend(unpack(&archive, &scope, dir.path(), &asset, ctx)?);
        dirs.push(dir);
    }
    Ok((result, dirs))
}

fn loose(path: &Path) -> Result<Vec<PathBuf>> {
    if path.is_dir() {
        let mut files = Vec::new();
        for entry in walkdir::WalkDir::new(path).follow_links(false) {
            let entry = entry.map_err(bad)?;
            if entry.file_type().is_file() && asset(entry.path()) {
                files.push(entry.into_path());
            }
        }
        return Ok(files);
    }
    let mut files = vec![path.to_owned()];
    let Some(parent) = path.parent() else {
        return Ok(files);
    };
    let parse = |p: &Path| {
        naming::parse_file_name(p.file_name()?.to_str()?, None)
            .ok()
            .map(|x| x.item_key())
    };
    if let Some(key) = parse(path) {
        for e in fs::read_dir(parent)
            .map_err(|e| CoreError::io(parent, e))?
            .flatten()
        {
            if e.file_type().is_ok_and(|t| t.is_file())
                && e.path() != path
                && parse(&e.path()).as_ref() == Some(&key)
            {
                files.push(e.path())
            }
        }
    }
    Ok(files)
}
pub fn quick(engine: &Engine, path: &Path) -> Result<Value> {
    if !supported(path) || !path.is_absolute() {
        return Err(bad("ZIP / YDD / YTD / YLD"));
    }
    let ctx = JobCtx::detached();
    let root = &engine.paths().data_dir;
    let files = if let Some((archive, scope)) = archive_source(path) {
        unpack(&archive, &scope, &root.join("files"), &asset, &ctx)?
    } else {
        loose(path)?
    };
    if files.is_empty() {
        return Err(bad("No clothing files"));
    }
    engine.create_project(Some(root.to_str().ok_or_else(|| bad("path"))?), "Quick")?;
    let p = engine.current()?;
    import::import_paths(&p, &files, engine.settings().effective_workers(), &ctx)?;
    let mut c = p.conn()?;
    let tx = c.transaction()?;
    // Only suppress a texture-only item when every texture has a byte-identical
    // counterpart of the same basename next to an actual model in this preview.
    let copies=tx.execute("DELETE FROM items AS i WHERE i.has_model=0 AND i.texture_count>0 AND NOT EXISTS (
      SELECT 1 FROM files f WHERE f.item_id=i.id AND (f.role!='texture' OR NOT EXISTS(
        SELECT 1 FROM files g JOIN items j ON j.id=g.item_id WHERE g.hash=f.hash AND f.hash IS NOT NULL AND j.has_model=1 AND g.role='texture' AND j.slot_code=i.slot_code AND j.drawable=i.drawable
        AND lower(substr(f.file_name,instr(f.file_name,'^')+1))=lower(substr(g.file_name,instr(g.file_name,'^')+1))
      )))",[])?;
    let mut stmt=tx.prepare("SELECT id,source_id,ext,file_name FROM files WHERE item_id IS NULL AND name_ok=0 AND ext IN ('ytd','ydd')")?;
    let unknown = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    drop(stmt);
    for (id, source, kind, label) in &unknown {
        let model = kind == "ydd";
        tx.execute("INSERT INTO items(source_id,kind,slot_index,slot_code,drawable,label,has_model,texture_count) VALUES(?,'unknown',-1,'file',?,?,?,?)",rusqlite::params![source,id,label,model,!model])?;
        tx.execute(
            "UPDATE files SET item_id=?,role=? WHERE id=?",
            rusqlite::params![
                tx.last_insert_rowid(),
                if model { "drawable" } else { "texture" },
                id
            ],
        )?;
    }
    tx.commit()?;
    let mut item = None;
    let mut variant = None;
    if path.is_file() && ext(path) != "zip" {
        let (i, v): (Option<i64>, Option<i64>) = c.query_row(
            "SELECT item_id,CASE WHEN ext='ytd' THEN id END FROM files WHERE abs_path=?",
            [path.to_string_lossy().as_ref()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        item = i;
        variant = v;
    }
    Ok(
        json!({"project":p.info()?,"selected":item,"variant":variant,"copies":copies,"unknown":unknown.len(),"files":files.len()}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explorer_zip_folders() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("Goldstein_Shirt_FiveM");
        let archive = base.with_extension("zip");
        fs::File::create(&archive).unwrap();
        for path in [&base, &archive] {
            let folder = path.join("goldstein_shirt");
            assert!(supported(&folder));
            assert_eq!(
                archive_source(&folder),
                Some((archive.clone(), "goldstein_shirt".into()))
            );
            assert!(!supported(&folder.join("../outside")));
        }
        fs::create_dir(&base).unwrap();
        assert_eq!(archive_source(&base), None);
        assert_eq!(archive_source(&base.join("missing")), None);
    }

    #[test]
    fn archive_paths() {
        for x in [
            "../bad.ytd",
            "C:/bad.ydd",
            "con.ytd",
            r"..\bad.ytd",
            "safe:stream.ytd",
            "//x/a.ytd",
            "x./f.ytd",
        ] {
            assert!(safe_path(x).is_err(), "{x}")
        }
        assert!(safe_path("outfit/stream/mp_m_freemode_01^feet_000_u.ydd").is_ok())
    }
}
