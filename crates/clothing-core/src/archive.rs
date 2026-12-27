//! Lossless export of complete indexed clothing resources only.
use crate::{project::Project, CoreError, Result};
use rusqlite::OptionalExtension;
use std::{
    collections::{BTreeMap, HashSet},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};
fn invalid(e: impl std::fmt::Display) -> CoreError {
    CoreError::Invalid(e.to_string())
}
fn safe_name(n: &str) -> bool {
    !n.is_empty()
        && !n.ends_with(['.', ' '])
        && !n
            .chars()
            .any(|c| c.is_control() || "/\\:*?\"<>|".contains(c))
}
fn real(p: &Path) -> Result<PathBuf> {
    p.canonicalize().map_err(|e| CoreError::io(p, e))
}
pub fn export(p: &Project, sources: &[i64], out: &Path) -> Result<usize> {
    if sources.is_empty()
        || sources.len() > 256
        || !out.is_absolute()
        || !out
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
    {
        return Err(invalid("Expected 1–256 resources and an absolute ZIP path"));
    }
    if out.exists() {
        return Err(CoreError::AlreadyExists(out.display().to_string()));
    }
    let parent = real(out.parent().ok_or_else(|| invalid("ZIP path"))?)?;
    let c = p.conn()?;
    let tx = c.unchecked_transaction()?;
    let mut folders = HashSet::new();
    let mut files = BTreeMap::new();
    for &id in sources {
        let (root, name, kind): (String, String, String) = tx.query_row(
            "SELECT root_path,resource_name,manifest_kind FROM sources WHERE id=?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        if !safe_name(&name) || !folders.insert(name.to_lowercase()) {
            return Err(invalid(format!("Duplicate or unsafe resource: {name}")));
        }
        let root = real(Path::new(&root))?;
        if parent.starts_with(&root) {
            return Err(invalid("Choose an output folder outside the resource"));
        }
        let manifest = match kind.as_str() {
            "fxmanifest" => "fxmanifest.lua",
            "legacy" => "__resource.lua",
            _ => return Err(invalid(format!("{name}: missing manifest"))),
        };
        let hash: String = tx
            .query_row(
                "SELECT value FROM meta WHERE key=?",
                [format!("archive.manifest.{id}")],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| invalid(format!("{name}: reimport to index manifest")))?;
        let issue:Option<String>=tx.query_row("SELECT code FROM issues x WHERE x.severity<=1 AND (x.item_id IN (SELECT id FROM items WHERE source_id=?1) OR EXISTS(SELECT 1 FROM json_each(x.file_ids) j JOIN files f ON f.id=j.value WHERE f.source_id=?1) OR (x.item_id IS NULL AND json_array_length(x.file_ids)=0)) LIMIT 1",[id],|r|r.get(0)).optional()?;
        if let Some(code) = issue {
            return Err(invalid(format!("{name}: {code}")));
        }
        let mut expected = BTreeMap::from([(manifest.to_owned(), hash)]);
        let mut q = tx.prepare("SELECT rel_path,hash,parse_ok FROM files WHERE source_id=?")?;
        let mut rows = q.query([id])?;
        while let Some(r) = rows.next()? {
            let rel: String = r.get(0)?;
            let hash: Option<String> = r.get(1)?;
            if !r.get::<_, bool>(2)?
                || hash.is_none()
                || !matches!(
                    Path::new(&rel)
                        .extension()
                        .and_then(|s| s.to_str())
                        .unwrap_or_default()
                        .to_ascii_lowercase()
                        .as_str(),
                    "ydd" | "ytd" | "ymt" | "yld" | "meta"
                )
            {
                return Err(invalid(format!("{name}/{rel}: invalid index entry")));
            }
            expected.insert(rel, hash.unwrap());
        }
        if expected.len() == 1 {
            return Err(invalid(format!("{name}: empty")));
        }
        let mut names = HashSet::new();
        for entry in walkdir::WalkDir::new(&root)
            .min_depth(1)
            .follow_links(false)
        {
            let entry = entry.map_err(invalid)?;
            let file = entry.path();
            if entry.file_type().is_symlink() || !real(file)?.starts_with(&root) {
                return Err(invalid(file.display()));
            }
            if entry.file_type().is_dir() {
                continue;
            }
            let rel = file
                .strip_prefix(&root)
                .map_err(invalid)?
                .to_str()
                .ok_or_else(|| invalid(file.display()))?
                .replace('\\', "/");
            if !entry.file_type().is_file()
                || !rel.split('/').all(safe_name)
                || !names.insert(rel.to_lowercase())
            {
                return Err(invalid(file.display()));
            }
            let hash = expected
                .remove(&rel)
                .ok_or_else(|| invalid(format!("Unindexed file: {name}/{rel}")))?;
            files.insert(format!("{name}/{rel}"), (file.to_owned(), hash));
        }
        if let Some(rel) = expected.keys().next() {
            return Err(invalid(format!("Missing: {name}/{rel}")));
        }
    }
    let tmp = tempfile::NamedTempFile::new_in(&parent).map_err(|e| CoreError::io(out, e))?;
    let mut writer = ZipWriter::new(tmp);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let mut buf = vec![0; 256 * 1024];
    for (name, (file, hash)) in &files {
        let mut input = std::fs::File::open(file).map_err(|e| CoreError::io(file, e))?;
        writer.start_file(name, opts).map_err(invalid)?;
        let mut hasher = blake3::Hasher::new();
        loop {
            let n = input.read(&mut buf).map_err(|e| CoreError::io(file, e))?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            writer
                .write_all(&buf[..n])
                .map_err(|e| CoreError::io(out, e))?;
        }
        if hasher.finalize().to_hex().as_str() != hash {
            return Err(invalid(format!("Content changed: {name}")));
        }
    }
    let tmp = writer.finish().map_err(invalid)?;
    tmp.as_file()
        .sync_all()
        .map_err(|e| CoreError::io(out, e))?;
    tx.commit()?;
    tmp.persist_noclobber(out)
        .map_err(|e| CoreError::io(out, e.error))?;
    Ok(files.len())
}
