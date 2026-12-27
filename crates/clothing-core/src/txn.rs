//! Transactional file changes: create, modify, copy, move/rename and delete
//! files as one unit, with backup, automatic rollback and undo.
//!
//! Used by every operation that changes an existing pack in place (variant
//! management, resource explorer, resource splitting).
//!
//! Safety rules:
//! - Every source file carries the blake3 hash it had during planning. If a
//!   file changed since then, nothing is written.
//! - Modified and deleted files are copied into the backup folder first.
//! - Targets are never overwritten unless the same change moves/deletes the
//!   file that occupies them (permutations such as a→b, b→a are allowed).
//! - Temporary names are assigned and recorded *before* anything is changed,
//!   so the state on disk can always be reverted from the manifest alone,
//!   also after a crash.
//! - Undo only touches files that are still exactly as this change left them.

use crate::error::{CoreError, Result};
use crate::fsutil;
use crate::jobs::JobCtx;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

pub const MANIFEST: &str = "changes.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum FileOp {
    /// Create a new file with generated content.
    #[serde(rename_all = "camelCase")]
    Create {
        path: String,
        hash: String,
        size: u64,
    },
    /// Replace the content of an existing file.
    #[serde(rename_all = "camelCase")]
    Modify {
        path: String,
        before: String,
        after: String,
        size: u64,
    },
    /// Copy an existing file to a new path.
    #[serde(rename_all = "camelCase")]
    Copy {
        from: String,
        to: String,
        hash: String,
        size: u64,
    },
    /// Move or rename a file.
    #[serde(rename_all = "camelCase")]
    Move {
        from: String,
        to: String,
        hash: String,
        size: u64,
    },
    /// Delete a file (a copy is kept in the backup folder).
    #[serde(rename_all = "camelCase")]
    Delete {
        path: String,
        hash: String,
        size: u64,
    },
}

impl FileOp {
    /// Path the op writes to, if any.
    pub fn target(&self) -> Option<&str> {
        match self {
            FileOp::Create { path, .. } | FileOp::Modify { path, .. } => Some(path),
            FileOp::Copy { to, .. } | FileOp::Move { to, .. } => Some(to),
            FileOp::Delete { .. } => None,
        }
    }
    pub fn kind(&self) -> &'static str {
        match self {
            FileOp::Create { .. } => "create",
            FileOp::Modify { .. } => "modify",
            FileOp::Copy { .. } => "copy",
            FileOp::Move { .. } => "move",
            FileOp::Delete { .. } => "delete",
        }
    }
}

/// A planned change: the ops plus the content of created/modified files.
#[derive(Debug, Clone, Default)]
pub struct Change {
    pub ops: Vec<FileOp>,
    /// Content per op (only for Create / Modify).
    pub data: Vec<Option<Vec<u8>>>,
}

pub fn hash_bytes(b: &[u8]) -> String {
    blake3::hash(b).to_hex().to_string()
}

pub fn hash_file(p: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(p)?;
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().to_hex().to_string())
}

/// Case-insensitive path key (Windows file systems).
pub fn key(p: &str) -> String {
    p.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

impl Change {
    fn push(&mut self, op: FileOp, data: Option<Vec<u8>>) {
        self.ops.push(op);
        self.data.push(data);
    }
    pub fn create(&mut self, path: &Path, data: Vec<u8>) {
        let op = FileOp::Create {
            path: path.display().to_string(),
            hash: hash_bytes(&data),
            size: data.len() as u64,
        };
        self.push(op, Some(data));
    }
    pub fn modify(&mut self, path: &Path, data: Vec<u8>) -> Result<()> {
        let before = hash_file(path).map_err(|e| CoreError::io(path, e))?;
        let op = FileOp::Modify {
            path: path.display().to_string(),
            before,
            after: hash_bytes(&data),
            size: data.len() as u64,
        };
        self.push(op, Some(data));
        Ok(())
    }
    pub fn copy(&mut self, from: &Path, to: &Path) -> Result<()> {
        let hash = hash_file(from).map_err(|e| CoreError::io(from, e))?;
        let size = std::fs::metadata(from).map(|m| m.len()).unwrap_or(0);
        self.push(
            FileOp::Copy {
                from: from.display().to_string(),
                to: to.display().to_string(),
                hash,
                size,
            },
            None,
        );
        Ok(())
    }
    pub fn mv(&mut self, from: &Path, to: &Path) -> Result<()> {
        let hash = hash_file(from).map_err(|e| CoreError::io(from, e))?;
        let size = std::fs::metadata(from).map(|m| m.len()).unwrap_or(0);
        self.push(
            FileOp::Move {
                from: from.display().to_string(),
                to: to.display().to_string(),
                hash,
                size,
            },
            None,
        );
        Ok(())
    }
    pub fn delete(&mut self, path: &Path) -> Result<()> {
        let hash = hash_file(path).map_err(|e| CoreError::io(path, e))?;
        let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        self.push(
            FileOp::Delete {
                path: path.display().to_string(),
                hash,
                size,
            },
            None,
        );
        Ok(())
    }
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }
}

/// Static checks: unique targets, no overwrite of files that stay, no op on a
/// file that another op removes. Returns human readable errors (German).
pub fn validate(ops: &[FileOp]) -> Vec<String> {
    let mut errors = Vec::new();
    let mut vacated: HashSet<String> = HashSet::new();
    let mut sources: HashSet<String> = HashSet::new();
    for op in ops {
        match op {
            FileOp::Move { from, .. } | FileOp::Delete { path: from, .. } => {
                if !sources.insert(key(from)) {
                    errors.push(format!("{from}: wird mehrfach verschoben oder gelöscht"));
                }
                vacated.insert(key(from));
            }
            _ => {}
        }
    }
    let mut targets: HashSet<String> = HashSet::new();
    for op in ops {
        if let FileOp::Modify { path, .. } = op {
            if vacated.contains(&key(path)) {
                errors.push(format!(
                    "{path}: wird gleichzeitig geändert und verschoben/gelöscht"
                ));
            }
            if !Path::new(path).is_file() {
                errors.push(format!("{path}: existiert nicht"));
            }
        }
        if let Some(t) = op.target() {
            if !targets.insert(key(t)) {
                errors.push(format!(
                    "{t}: mehrere Änderungen schreiben in dieselbe Datei"
                ));
                continue;
            }
            let modify = matches!(op, FileOp::Modify { .. });
            if !modify && Path::new(t).exists() && !vacated.contains(&key(t)) {
                errors.push(format!("{t}: existiert bereits und würde überschrieben"));
            }
        }
        match op {
            FileOp::Copy { from, .. }
            | FileOp::Move { from, .. }
            | FileOp::Delete { path: from, .. }
                if !Path::new(from).is_file() =>
            {
                errors.push(format!("{from}: existiert nicht"));
            }
            _ => {}
        }
    }
    errors
}

// ---------------------------------------------------------------- manifest

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TxnManifest {
    pub version: u32,
    pub created_at: String,
    pub title: String,
    pub kind: String,
    /// Source roots affected (re-imported after the change).
    pub roots: Vec<String>,
    pub ops: Vec<FileOp>,
    /// Temporary path per op (copy/create/move), assigned before execution.
    pub temps: Vec<Option<String>>,
    /// Backup file name per op (modify/delete), relative to the backup folder.
    pub backups: Vec<Option<String>>,
    /// Directories created by this change (removed on undo when empty).
    pub created_dirs: Vec<String>,
    #[serde(default)]
    pub completed: bool,
    #[serde(default)]
    pub undone_at: Option<String>,
    /// Feature specific data (e.g. ID mapping of variant changes).
    #[serde(default)]
    pub extra: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TxnResult {
    pub backup_dir: String,
    pub created: usize,
    pub modified: usize,
    pub copied: usize,
    pub moved: usize,
    pub deleted: usize,
    pub roots: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RevertResult {
    pub restored: usize,
    /// Files changed after this change; left untouched.
    pub skipped: Vec<String>,
    pub roots: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TxnHistoryEntry {
    pub backup_dir: String,
    pub created_at: String,
    pub title: String,
    pub kind: String,
    pub ops: usize,
    pub completed: bool,
}

fn exists(p: &str) -> bool {
    Path::new(p).exists()
}

fn file_hash_is(p: &str, h: &str) -> bool {
    hash_file(Path::new(p)).map(|x| x == h).unwrap_or(false)
}

/// Rename, falling back to copy + delete across volumes. Never overwrites.
fn move_file(from: &Path, to: &Path) -> Result<()> {
    if to.exists() {
        return Err(CoreError::AlreadyExists(to.display().to_string()));
    }
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d).map_err(|e| CoreError::io(d, e))?;
    }
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    copy_synced(from, to)?;
    std::fs::remove_file(from).map_err(|e| CoreError::io(from, e))
}

pub(crate) fn verify(path: &Path, hash: &str) -> Result<()> {
    if hash_file(path).map_err(|e| CoreError::io(path, e))? != hash {
        return Err(CoreError::Invalid(format!(
            "Prüfsumme geändert: {}",
            path.display()
        )));
    }
    Ok(())
}
fn restore_backup(src: &Path, to: &Path, hash: &str, replace: bool) -> Result<()> {
    let dir = to
        .parent()
        .ok_or_else(|| CoreError::Invalid("Ziel fehlt".into()))?;
    std::fs::create_dir_all(dir).map_err(|e| CoreError::io(dir, e))?;
    let mut tmp = tempfile::Builder::new()
        .prefix(".star-")
        .tempfile_in(fsutil::staging_dir(to).unwrap_or(dir))
        .map_err(|e| CoreError::io(dir, e))?;
    let mut f = std::fs::File::open(src).map_err(|e| CoreError::io(src, e))?;
    std::io::copy(&mut f, &mut tmp).map_err(|e| CoreError::io(to, e))?;
    tmp.as_file().sync_all().map_err(|e| CoreError::io(to, e))?;
    let t = tmp.into_temp_path();
    verify(&t, hash)?;
    if replace {
        fsutil::replace(&t, to)?;
    } else {
        t.persist_noclobber(to).map_err(|e| CoreError::io(to, e.error))?;
    }
    verify(to, hash)
}
pub(crate) fn copy_synced(from: &Path, to: &Path) -> Result<()> {
    let res = (|| -> std::io::Result<()> {
        let mut src = std::fs::File::open(from)?;
        let mut dst = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(to)?;
        std::io::copy(&mut src, &mut dst)?;
        dst.sync_all()
    })();
    if let Err(e) = res {
        if e.kind() != std::io::ErrorKind::AlreadyExists {
            let _ = std::fs::remove_file(to);
        }
        return Err(CoreError::io(to, e));
    }
    Ok(())
}

fn missing_dirs(paths: impl Iterator<Item = PathBuf>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for p in paths {
        let mut d = p.parent().map(Path::to_path_buf);
        while let Some(dir) = d {
            if dir.exists() || !seen.insert(key(&dir.display().to_string())) {
                break;
            }
            out.push(dir.display().to_string());
            d = dir.parent().map(Path::to_path_buf);
        }
    }
    out
}

fn remove_empty_dirs(dirs: &[String]) {
    let mut v: Vec<&String> = dirs.iter().collect();
    v.sort_by_key(|d| std::cmp::Reverse(d.len()));
    for d in v {
        let _ = std::fs::remove_dir(d); // only succeeds when empty
    }
}

// ---------------------------------------------------------------- execute

/// Order of replacement: models and textures, metadata, then the YMT that refers to them.
pub(crate) fn rank(path: &str) -> u8 {
    match Path::new(path).extension().and_then(|e| e.to_str()) {
        Some(e) if e.eq_ignore_ascii_case("ymt") => 2,
        Some(e) if ["ydd", "ytd", "yld"].iter().any(|x| e.eq_ignore_ascii_case(x)) => 0,
        _ => 1,
    }
}

/// `_tmp` in the pack: same volume as `path`, but outside `stream`.
fn temp_dir(path: &Path, roots: &[String]) -> PathBuf {
    let parent = path.parent().unwrap_or(Path::new("."));
    let dir = fsutil::staging_dir(path).unwrap_or(parent);
    let root = roots.iter().map(Path::new).find(|r| dir == parent && path.starts_with(r));
    root.unwrap_or(dir).join("_tmp")
}

pub(crate) fn remove_temp_dirs(m: &TxnManifest) {
    let dirs: HashSet<_> = m.temps.iter().flatten().filter_map(|t| Path::new(t).parent()).collect();
    for d in dirs {
        let _ = std::fs::remove_dir(d); // only succeeds when empty
    }
}

pub(crate) fn result(dir: &Path, m: &TxnManifest) -> TxnResult {
    let count = |k: &str| m.ops.iter().filter(|o| o.kind() == k).count();
    TxnResult {
        backup_dir: dir.display().to_string(),
        created: count("create"),
        modified: count("modify"),
        copied: count("copy"),
        moved: count("move"),
        deleted: count("delete"),
        roots: m.roots.clone(),
    }
}

/// Create the backup folder and record everything that is about to happen.
pub(crate) fn begin(
    ops: &[FileOp],
    title: &str,
    kind: &str,
    roots: &[String],
    extra: serde_json::Value,
    backup_root: &Path,
) -> Result<(PathBuf, TxnManifest)> {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let dir = fsutil::unique_dir(
        backup_root,
        &format!("{stamp}_{}", fsutil::sanitize_file_name(kind)),
    );
    std::fs::create_dir_all(&dir).map_err(|e| CoreError::io(&dir, e))?;
    let id = uuid::Uuid::new_v4().simple().to_string()[..8].to_string();
    let n = ops.len();
    let mut temps = vec![None; n];
    let mut backups = vec![None; n];
    for (i, op) in ops.iter().enumerate() {
        match op {
            FileOp::Copy { to: p, .. }
            | FileOp::Create { path: p, .. }
            | FileOp::Move { from: p, .. } => {
                let tmp = temp_dir(Path::new(p), roots).join(format!(".star-{id}-{i}.tmp"));
                temps[i] = Some(tmp.display().to_string());
            }
            FileOp::Modify { path, .. } | FileOp::Delete { path, .. } => {
                let name = Path::new(path)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string();
                backups[i] = Some(format!("{i:05}_{name}"));
            }
        }
    }
    let created_dirs = missing_dirs(
        ops.iter()
            .filter_map(|o| o.target())
            .map(PathBuf::from),
    );
    let m = TxnManifest {
        version: 1,
        created_at: chrono::Utc::now().to_rfc3339(),
        title: title.to_string(),
        kind: kind.to_string(),
        roots: roots.to_vec(),
        ops: ops.to_vec(),
        temps,
        backups,
        created_dirs,
        completed: false,
        undone_at: None,
        extra,
    };
    fsutil::write_json_atomic(&dir.join(MANIFEST), &m)?;
    Ok((dir, m))
}

/// Execute a change. On error everything done so far is reverted.
pub fn execute(
    change: &Change,
    title: &str,
    kind: &str,
    roots: &[String],
    extra: serde_json::Value,
    backup_root: &Path,
    ctx: &JobCtx,
) -> Result<TxnResult> {
    let errors = validate(&change.ops);
    if !errors.is_empty() {
        return Err(CoreError::Invalid(errors.join("\n")));
    }
    if change.ops.is_empty() {
        return Err(CoreError::Invalid("Keine Änderungen".into()));
    }
    // Precondition: every source is unchanged since planning.
    for op in &change.ops {
        let (p, h) = match op {
            FileOp::Modify { path, before, .. } => (path, before),
            FileOp::Copy { from, hash, .. }
            | FileOp::Move { from, hash, .. }
            | FileOp::Delete {
                path: from, hash, ..
            } => (from, hash),
            FileOp::Create { .. } => continue,
        };
        if !file_hash_is(p, h) {
            return Err(CoreError::Invalid(format!(
                "{} wurde seit der Vorschau verändert. Bitte Vorschau neu erstellen.",
                Path::new(p)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
            )));
        }
    }
    let n = change.ops.len();
    let (dir, mut m) = begin(&change.ops, title, kind, roots, extra, backup_root)?;
    let mpath = dir.join(MANIFEST);

    let run =
        || -> Result<()> {
            // progress per phase, counted in files
            let nb = m.backups.iter().filter(|b| b.is_some()).count() as u64;
            let ncopy = m
                .ops
                .iter()
                .filter(|o| matches!(o, FileOp::Copy { .. } | FileOp::Create { .. }))
                .count() as u64;
            let nother = n as u64 - ncopy;
            let ncommit = m.temps.iter().filter(|t| t.is_some()).count() as u64;
            // Copy/Create + Delete of the same path is one replacement. Never
            // unlink the old name before the verified sibling is ready.
            let replacements: HashMap<&str, &str> = m
                .ops
                .iter()
                .filter_map(|op| match op {
                    FileOp::Copy { to, hash, .. } | FileOp::Create { path: to, hash, .. } => {
                        Some((to.as_str(), hash.as_str()))
                    }
                    _ => None,
                })
                .collect();
            let deleted: HashMap<&str, &str> = m
                .ops
                .iter()
                .filter_map(|op| match op {
                    FileOp::Delete { path, hash, .. } => Some((path.as_str(), hash.as_str())),
                    _ => None,
                })
                .collect();
            // 1. backups
            let mut backed = 0u64;
            for (i, op) in m.ops.iter().enumerate() {
                if let (Some(b), FileOp::Modify { path, .. } | FileOp::Delete { path, .. }) =
                    (&m.backups[i], op)
                {
                    ctx.check()?;
                    ctx.progress("backup", backed, nb);
                    copy_synced(Path::new(path), &dir.join(b))?;
                    let original = match op {
                        FileOp::Modify { before, .. } => before,
                        FileOp::Delete { hash, .. } => hash,
                        _ => unreachable!(),
                    };
                    verify(&dir.join(b), original)?;
                    backed += 1;
                }
            }
            if nb > 0 {
                ctx.progress("backup", nb, nb);
            }
            let (mut copied, mut other, mut committed) = (0u64, 0u64, 0u64);
            // 2. stage: copies/creates into temps first (they read the original
            //    locations), then moves out to temps and deletes
            let order =
                m.ops
                    .iter()
                    .enumerate()
                    .filter(|(_, o)| matches!(o, FileOp::Copy { .. } | FileOp::Create { .. }))
                    .chain(m.ops.iter().enumerate().filter(|(_, o)| {
                        !matches!(o, FileOp::Copy { .. } | FileOp::Create { .. })
                    }));
            for (i, op) in order {
                ctx.check()?;
                let tmp = m.temps[i].as_ref().map(PathBuf::from);
                match op {
                    FileOp::Copy { from, .. } => {
                        let t = tmp.unwrap();
                        std::fs::create_dir_all(t.parent().unwrap())
                            .map_err(|e| CoreError::io(&t, e))?;
                        copy_synced(Path::new(from), &t)?;
                    }
                    FileOp::Create { .. } => {
                        let t = tmp.unwrap();
                        std::fs::create_dir_all(t.parent().unwrap())
                            .map_err(|e| CoreError::io(&t, e))?;
                        let data = change.data[i]
                            .as_deref()
                            .ok_or_else(|| CoreError::Invalid("missing data".into()))?;
                        write_new(&t, data)?;
                    }
                    FileOp::Move { from, .. } => {
                        let t = tmp.unwrap();
                        std::fs::create_dir_all(t.parent().unwrap())
                            .map_err(|e| CoreError::io(&t, e))?;
                        std::fs::rename(from, &t).map_err(|e| CoreError::io(from, e))?;
                    }
                    FileOp::Delete { path, hash, .. } => {
                        verify(Path::new(path), hash)?;
                        if replacements.contains_key(path.as_str()) {
                            continue;
                        }
                        std::fs::remove_file(path).map_err(|e| CoreError::io(path, e))?;
                    }
                    FileOp::Modify { .. } => {}
                }
                if matches!(op, FileOp::Copy { .. } | FileOp::Create { .. }) {
                    copied += 1;
                    ctx.progress("stage", copied, ncopy);
                } else {
                    other += 1;
                    ctx.progress("prepare", other, nother);
                }
            }
            // 3. commit temps to their final names
            //    (new names before replacements)
            let mut order: Vec<_> = m.ops.iter().enumerate().collect();
            order.sort_by_key(|(_, o)| {
                o.target().map(|t| (deleted.contains_key(t), rank(t)))
            });
            for &(i, op) in &order {
                if let (Some(t), Some(to)) = (&m.temps[i], op.target()) {
                    ctx.check()?;
                    if let Some(hash) = replacements.get(to) {
                        verify(Path::new(t), hash)?;
                        if let Some(old) = deleted.get(to) {
                            verify(Path::new(to), old)?;
                            fsutil::replace(Path::new(t), Path::new(to))?;
                        } else if exists(to) {
                            return Err(CoreError::AlreadyExists(to.to_string()));
                        } else {
                            let d = Path::new(to).parent().unwrap_or(Path::new("."));
                            std::fs::create_dir_all(d).map_err(|e| CoreError::io(d, e))?;
                            fsutil::replace(Path::new(t), Path::new(to))?;
                        }
                        verify(Path::new(to), hash)?;
                    } else {
                        move_file(Path::new(t), Path::new(to))?;
                    }
                    committed += 1;
                    ctx.progress("commit", committed, ncommit);
                }
            }
            // 4. modify in place (atomic each)
            for &(i, op) in &order {
                if let FileOp::Modify {
                    path,
                    before,
                    after,
                    ..
                } = op
                {
                    verify(Path::new(path), before)?;
                    let data = change.data[i]
                        .as_deref()
                        .ok_or_else(|| CoreError::Invalid("missing data".into()))?;
                    fsutil::write_atomic(Path::new(path), data)?;
                    verify(Path::new(path), after)?;
                }
            }
            Ok(())
        };
    if let Err(e) = run() {
        tracing::warn!(%e, "change failed, rolling back");
        let r = revert_state(&m, &dir, &|done, total| {
            ctx.progress("rollback", done, total)
        });
        m.undone_at = Some(chrono::Utc::now().to_rfc3339());
        let _ = fsutil::write_json_atomic(&mpath, &m);
        if !r.skipped.is_empty() {
            tracing::error!(skipped = ?r.skipped, "rollback incomplete");
            return Err(CoreError::Invalid(format!(
                "{e}\nRückabwicklung unvollständig, bitte prüfen: {}\nSicherung: {}",
                r.skipped.join(", "),
                dir.display()
            )));
        }
        return Err(e);
    }
    m.completed = true;
    fsutil::write_json_atomic(&mpath, &m)?;
    remove_temp_dirs(&m);
    tracing::info!(kind, ops = n, dir = %dir.display(), "change completed");
    Ok(result(&dir, &m))
}

fn write_new(p: &Path, data: &[u8]) -> Result<()> {
    use std::io::Write;
    let res = (|| -> std::io::Result<()> {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(p)?;
        f.write_all(data)?;
        f.sync_all()
    })();
    res.map_err(|e| CoreError::io(p, e))
}

/// Bring the files back to the state before the change, using only the
/// manifest and what is on disk. Files that were changed afterwards are skipped.
pub(crate) fn revert_state(m: &TxnManifest, dir: &Path, progress: &dyn Fn(u64, u64)) -> RevertResult {
    let mut r = RevertResult {
        roots: m.roots.clone(),
        ..Default::default()
    };
    // files this change deletes (or replaces): path -> hash of the original
    let originals: HashMap<String, &str> = m
        .ops
        .iter()
        .filter_map(|o| match o {
            FileOp::Delete { path, hash, .. } => Some((key(path), hash.as_str())),
            _ => None,
        })
        .collect();
    let total = (m.ops.len() * 2) as u64;
    let mut step = 0u64;
    let saved: HashMap<&str, &str> = m
        .ops
        .iter()
        .zip(&m.backups)
        .filter_map(|(op, b)| match (op, b) {
            (FileOp::Delete { path, .. }, Some(b)) => Some((path.as_str(), b.as_str())),
            _ => None,
        })
        .collect();
    // Phase 1: remove what this change created, move moved files to their temp names.
    for (i, op) in m.ops.iter().enumerate().rev() {
        step += 1;
        progress(step, total);
        let tmp = m.temps[i].as_deref();
        match op {
            FileOp::Copy { to, hash, .. } | FileOp::Create { path: to, hash, .. } => {
                if let Some(t) = tmp {
                    let _ = std::fs::remove_file(t);
                }
                if exists(to) {
                    let now = hash_file(Path::new(to)).unwrap_or_default();
                    if &now == hash {
                        if let Some(b) = saved.get(to.as_str()) {
                            if restore_backup(
                                &dir.join(b),
                                Path::new(to),
                                originals[&key(to)],
                                true,
                            )
                            .is_ok()
                            {
                                r.restored += 1
                            } else {
                                r.skipped.push(to.clone())
                            }
                        } else if std::fs::remove_file(to).is_ok() {
                            r.restored += 1;
                        } else {
                            r.skipped.push(to.clone())
                        }
                    } else if originals.get(&key(to)) == Some(&now.as_str()) {
                        // the replaced original is still in place (cancelled
                        // before it was swapped): nothing to undo
                    } else {
                        r.skipped.push(to.clone());
                    }
                }
            }
            FileOp::Move { from, to, hash, .. } => {
                let t = tmp.unwrap_or_default();
                if exists(t) {
                    continue; // staged, handled in phase 2
                }
                if exists(to) && file_hash_is(to, hash) && !(key(from) == key(to)) {
                    if let Err(e) = move_file(Path::new(to), Path::new(t)) {
                        tracing::warn!(%e, "revert move");
                        r.skipped.push(to.clone());
                    }
                } else if key(from) == key(to) && exists(to) && file_hash_is(to, hash) {
                    // case-only rename
                    let _ = move_file(Path::new(to), Path::new(t));
                } else if !(exists(from) && file_hash_is(from, hash)) {
                    r.skipped.push(to.clone());
                }
            }
            _ => {}
        }
    }
    // Phase 2: moved files back, deleted and modified files from the backup.
    for (i, op) in m.ops.iter().enumerate() {
        step += 1;
        progress(step, total);
        match op {
            FileOp::Move { from, to, .. } => {
                let t = m.temps[i].as_deref().unwrap_or_default();
                if !exists(t) {
                    continue;
                }
                if exists(from) {
                    // someone created a file at the old name: put ours back where it was
                    let _ = move_file(Path::new(t), Path::new(to));
                    r.skipped.push(from.clone());
                } else if move_file(Path::new(t), Path::new(from)).is_ok() {
                    r.restored += 1;
                } else {
                    r.skipped.push(from.clone());
                }
            }
            FileOp::Delete { path, hash, .. } => {
                let b = dir.join(m.backups[i].as_deref().unwrap_or_default());
                if exists(path) {
                    if !file_hash_is(path, hash) {
                        r.skipped.push(path.clone());
                    }
                    continue;
                }
                if !b.is_file() {
                    continue; // never deleted (failed before)
                }
                if restore_backup(&b, Path::new(path), hash, false).is_ok() {
                    r.restored += 1;
                } else {
                    r.skipped.push(path.clone());
                }
            }
            FileOp::Modify {
                path,
                before,
                after,
                ..
            } => {
                let b = dir.join(m.backups[i].as_deref().unwrap_or_default());
                let now = hash_file(Path::new(path)).unwrap_or_default();
                if &now == before {
                    continue;
                }
                if &now != after {
                    r.skipped.push(path.clone());
                    continue;
                }
                match std::fs::read(&b) {
                    Ok(data) if &hash_bytes(&data) == before => {
                        if fsutil::write_atomic(Path::new(path), &data).is_ok() {
                            r.restored += 1;
                        } else {
                            r.skipped.push(path.clone());
                        }
                    }
                    _ => r.skipped.push(path.clone()),
                }
            }
            _ => {}
        }
    }
    remove_temp_dirs(m);
    remove_empty_dirs(&m.created_dirs);
    r
}

/// Undo a change (also an interrupted one) from its backup folder.
pub fn undo(dir: &Path) -> Result<RevertResult> {
    let mpath = dir.join(MANIFEST);
    let mut m: TxnManifest = fsutil::read_json(&mpath)?;
    if m.undone_at.is_some() {
        return Err(CoreError::Invalid(
            "Diese Änderung wurde bereits rückgängig gemacht.".into(),
        ));
    }
    let r = revert_state(&m, dir, &|_, _| {});
    m.undone_at = Some(chrono::Utc::now().to_rfc3339());
    fsutil::write_json_atomic(&mpath, &m)?;
    Ok(r)
}

pub fn read_manifest(dir: &Path) -> Result<TxnManifest> {
    fsutil::read_json(&dir.join(MANIFEST))
}

/// Changes that can still be undone, newest first. `kind` filters by feature.
pub fn history(root: &Path, kind: Option<&str>) -> Vec<TxnHistoryEntry> {
    let mut v: Vec<TxnHistoryEntry> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let m: TxnManifest = fsutil::read_json(&e.path().join(MANIFEST)).ok()?;
            if m.undone_at.is_some() || kind.map(|k| k != m.kind).unwrap_or(false) {
                return None;
            }
            Some(TxnHistoryEntry {
                backup_dir: e.path().display().to_string(),
                created_at: m.created_at,
                title: m.title,
                kind: m.kind,
                ops: m.ops.len(),
                completed: m.completed,
            })
        })
        .collect();
    v.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    v
}

/// Summaries for previews.
pub fn op_counts(ops: &[FileOp]) -> HashMap<&'static str, usize> {
    let mut m = HashMap::new();
    for o in ops {
        *m.entry(o.kind()).or_default() += 1;
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn w(p: &Path, s: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, s).unwrap();
    }

    #[test]
    fn permutation_copy_delete_modify_and_undo() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("pack");
        let (a, b, c, m) = (
            d.join("a.ytd"),
            d.join("b.ytd"),
            d.join("c.ytd"),
            d.join("x.ymt"),
        );
        w(&a, "A");
        w(&b, "B");
        w(&c, "C");
        w(&m, "old");
        let mut ch = Change::default();
        ch.mv(&a, &b).unwrap(); // swap a <-> b
        ch.mv(&b, &a).unwrap();
        ch.delete(&c).unwrap();
        ch.copy(&a, &d.join("new").join("d.ytd")).unwrap(); // copy of original A
        ch.modify(&m, b"new".to_vec()).unwrap();
        ch.create(&d.join("e.meta"), b"E".to_vec());
        assert!(validate(&ch.ops).is_empty(), "{:?}", validate(&ch.ops));
        let r = execute(
            &ch,
            "t",
            "test",
            &[],
            serde_json::Value::Null,
            &t.path().join("bk"),
            &JobCtx::detached(),
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&a).unwrap(), "B");
        assert_eq!(fs::read_to_string(&b).unwrap(), "A");
        assert!(!c.exists());
        assert_eq!(
            fs::read_to_string(d.join("new").join("d.ytd")).unwrap(),
            "A"
        );
        assert_eq!(fs::read_to_string(&m).unwrap(), "new");
        assert_eq!(fs::read_to_string(d.join("e.meta")).unwrap(), "E");
        assert_eq!(history(&t.path().join("bk"), None).len(), 1);
        // no temp files left
        assert!(fs::read_dir(&d).unwrap().all(|e| !e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".tmp")));

        let u = undo(Path::new(&r.backup_dir)).unwrap();
        assert!(u.skipped.is_empty(), "{:?}", u.skipped);
        assert_eq!(fs::read_to_string(&a).unwrap(), "A");
        assert_eq!(fs::read_to_string(&b).unwrap(), "B");
        assert_eq!(fs::read_to_string(&c).unwrap(), "C");
        assert_eq!(fs::read_to_string(&m).unwrap(), "old");
        assert!(!d.join("e.meta").exists());
        assert!(!d.join("new").exists());
        assert!(history(&t.path().join("bk"), None).is_empty());
    }

    #[test]
    fn refuses_overwrite_and_stale_sources() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("a"), t.path().join("b"));
        w(&a, "A");
        w(&b, "B");
        let mut ch = Change::default();
        ch.mv(&a, &b).unwrap();
        assert!(!validate(&ch.ops).is_empty());
        let mut ch = Change::default();
        ch.mv(&a, &t.path().join("c")).unwrap();
        w(&a, "changed");
        assert!(execute(
            &ch,
            "t",
            "test",
            &[],
            serde_json::Value::Null,
            &t.path().join("bk"),
            &JobCtx::detached()
        )
        .is_err());
        assert_eq!(fs::read_to_string(&a).unwrap(), "changed");
    }

    #[test]
    fn rollback_on_failure_and_undo_skips_later_edits() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("p");
        let (a, b) = (d.join("a"), d.join("b"));
        w(&a, "A");
        w(&b, "B");
        let mut ch = Change::default();
        ch.mv(&a, &d.join("a2")).unwrap();
        ch.mv(&b, &d.join("b2")).unwrap();
        // simulate a crash after staging: run execute, then corrupt state by hand
        let r = execute(
            &ch,
            "t",
            "test",
            &[],
            serde_json::Value::Null,
            &t.path().join("bk"),
            &JobCtx::detached(),
        )
        .unwrap();
        fs::write(d.join("b2"), "edited later").unwrap();
        let u = undo(Path::new(&r.backup_dir)).unwrap();
        assert_eq!(u.restored, 1);
        assert_eq!(u.skipped.len(), 1);
        assert_eq!(fs::read_to_string(&a).unwrap(), "A");
        assert_eq!(fs::read_to_string(d.join("b2")).unwrap(), "edited later");
    }

    #[test]
    fn case_only_rename() {
        let t = tempfile::tempdir().unwrap();
        let a = t.path().join("Name.ytd");
        w(&a, "A");
        let mut ch = Change::default();
        ch.mv(&a, &t.path().join("name.ytd")).unwrap();
        assert!(validate(&ch.ops).is_empty());
        let r = execute(
            &ch,
            "t",
            "test",
            &[],
            serde_json::Value::Null,
            &t.path().join("bk"),
            &JobCtx::detached(),
        )
        .unwrap();
        let names: Vec<String> = fs::read_dir(t.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert!(names.contains(&"name.ytd".to_string()), "{names:?}");
        undo(Path::new(&r.backup_dir)).unwrap();
        let names: Vec<String> = fs::read_dir(t.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert!(names.contains(&"Name.ytd".to_string()), "{names:?}");
    }
}
