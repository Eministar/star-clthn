//! Folder sync between a local working copy of a clothing pack and a folder on
//! a network drive (mapped drive or `\\server\share`).
//!
//! Model (like a minimal version control without history):
//! - Every link remembers a *baseline*: the hash of each file at the last
//!   successful sync. Comparing both sides against it tells who changed what.
//! - Changed only on the drive   → offered as **pull**.
//! - Changed only locally        → offered as **push**.
//! - Changed on both sides       → **conflict**; never resolved automatically,
//!   the user picks a side per file.
//! - Nothing is ever applied without an explicit request. Pull and push run as
//!   transactional changes (`txn`): overwritten and deleted files are backed up
//!   locally first, the change is rolled back on error and can be undone.
//! - Push holds a lock file on the drive so two people cannot write at once.
//!
//! Configuration lives in `<project>/sync.json`.

use crate::error::{CoreError, Result};
use crate::fsutil;
use crate::jobs::JobCtx;
use crate::txn::{self, Change};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const CONFIG_FILE: &str = "sync.json";
pub const LOCK_FILE: &str = ".star-sync.lock";
/// A drive lock older than this is considered abandoned (crashed client).
const LOCK_STALE: Duration = Duration::from_secs(15 * 60);

// ------------------------------------------------------------------ config

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Stamp {
    pub size: u64,
    /// Modification time, milliseconds since the Unix epoch.
    pub mtime: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaseEntry {
    /// Relative path as found on disk (original case).
    pub path: String,
    /// Content hash; empty when the file was matched by size and date only.
    pub hash: String,
    pub local: Stamp,
    pub remote: Stamp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncLink {
    pub id: String,
    pub name: String,
    pub local: String,
    pub remote: String,
    #[serde(default)]
    pub last_sync: Option<String>,
    /// Keyed by `rel_key` (lower case, backslashes).
    #[serde(default)]
    pub baseline: BTreeMap<String, BaseEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SyncConfig {
    #[serde(default)]
    pub links: Vec<SyncLink>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncLinkInfo {
    pub id: String,
    pub name: String,
    pub local: String,
    pub remote: String,
    pub last_sync: Option<String>,
    pub tracked_files: usize,
}

impl From<&SyncLink> for SyncLinkInfo {
    fn from(l: &SyncLink) -> Self {
        SyncLinkInfo {
            id: l.id.clone(),
            name: l.name.clone(),
            local: l.local.clone(),
            remote: l.remote.clone(),
            last_sync: l.last_sync.clone(),
            tracked_files: l.baseline.len(),
        }
    }
}

/// Serialises read-modify-write of sync.json within this process.
fn config_lock() -> &'static Mutex<()> {
    static L: OnceLock<Mutex<()>> = OnceLock::new();
    L.get_or_init(|| Mutex::new(()))
}

pub fn load(project_root: &Path) -> Result<SyncConfig> {
    let p = project_root.join(CONFIG_FILE);
    if !p.exists() {
        return Ok(SyncConfig::default());
    }
    fsutil::read_json(&p)
}

fn save(project_root: &Path, cfg: &SyncConfig) -> Result<()> {
    fsutil::write_json_atomic(&project_root.join(CONFIG_FILE), cfg)
}

fn update<T>(project_root: &Path, f: impl FnOnce(&mut SyncConfig) -> Result<T>) -> Result<T> {
    let _g = config_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut cfg = load(project_root)?;
    let out = f(&mut cfg)?;
    save(project_root, &cfg)?;
    Ok(out)
}

/// One comparison per link at a time (UI and background check share it).
pub fn check_lock(id: &str) -> std::sync::Arc<Mutex<()>> {
    static M: OnceLock<Mutex<HashMap<String, std::sync::Arc<Mutex<()>>>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(id.to_string())
        .or_default()
        .clone()
}

pub fn find(project_root: &Path, id: &str) -> Result<SyncLink> {
    load(project_root)?
        .links
        .into_iter()
        .find(|l| l.id == id)
        .ok_or_else(|| CoreError::NotFound(format!("Sync-Verknüpfung {id}")))
}

fn norm(p: &str) -> String {
    txn::key(p)
}

fn is_within(a: &str, b: &str) -> bool {
    let (a, b) = (norm(a), norm(b));
    a == b || a.starts_with(&format!("{b}\\"))
}

pub fn add_link(project_root: &Path, name: &str, local: &str, remote: &str) -> Result<SyncLinkInfo> {
    let (local, remote) = (local.trim(), remote.trim());
    if !Path::new(local).is_dir() {
        return Err(CoreError::Invalid(format!("Lokaler Ordner nicht gefunden: {local}")));
    }
    if !Path::new(remote).is_dir() {
        return Err(CoreError::Invalid(format!(
            "Ordner auf dem Netzlaufwerk nicht erreichbar: {remote}"
        )));
    }
    if is_within(local, remote) || is_within(remote, local) {
        return Err(CoreError::Invalid(
            "Lokaler Ordner und Netzlaufwerk-Ordner dürfen nicht ineinander liegen.".into(),
        ));
    }
    if is_within(local, &project_root.display().to_string())
        || is_within(remote, &project_root.display().to_string())
    {
        return Err(CoreError::Invalid(
            "Der Projektordner selbst kann nicht synchronisiert werden – bitte den Pack-Ordner wählen.".into(),
        ));
    }
    let name = if name.trim().is_empty() {
        Path::new(local)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "Pack".into())
    } else {
        name.trim().to_string()
    };
    update(project_root, |cfg| {
        if cfg
            .links
            .iter()
            .any(|l| is_within(local, &l.local) || is_within(&l.local, local))
        {
            return Err(CoreError::Invalid(format!(
                "{local} wird bereits synchronisiert (oder liegt in einem synchronisierten Ordner)."
            )));
        }
        let link = SyncLink {
            id: uuid::Uuid::new_v4().simple().to_string()[..12].to_string(),
            name,
            local: local.to_string(),
            remote: remote.to_string(),
            last_sync: None,
            baseline: BTreeMap::new(),
        };
        let info = SyncLinkInfo::from(&link);
        cfg.links.push(link);
        Ok(info)
    })
}

/// Removes only the link; no file on either side is touched.
pub fn remove_link(project_root: &Path, id: &str) -> Result<()> {
    update(project_root, |cfg| {
        let before = cfg.links.len();
        cfg.links.retain(|l| l.id != id);
        if cfg.links.len() == before {
            return Err(CoreError::NotFound(format!("Sync-Verknüpfung {id}")));
        }
        Ok(())
    })
}

/// Forget the baseline of some files (after undoing a sync), so the next
/// status reports differences as conflicts instead of guessing a direction.
pub fn forget(project_root: &Path, id: &str, rels: &[String]) -> Result<()> {
    update(project_root, |cfg| {
        if let Some(l) = cfg.links.iter_mut().find(|l| l.id == id) {
            for r in rels {
                l.baseline.remove(&rel_key(r));
            }
        }
        Ok(())
    })
}

// ------------------------------------------------------------------ scanning

pub fn rel_key(rel: &str) -> String {
    rel.replace('/', "\\").to_lowercase()
}

pub(crate) fn ignored(name: &str) -> bool {
    let n = name.to_lowercase();
    n.starts_with(".star-")
        || n.starts_with("._")
        || n.starts_with("~$")
        || n == "desktop.ini"
        || n == "thumbs.db"
        || n == ".ds_store"
}

fn stamp_of(md: &std::fs::Metadata) -> Stamp {
    let mtime = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    Stamp {
        size: md.len(),
        mtime,
    }
}

#[derive(Debug, Clone)]
struct Found {
    rel: String,
    stamp: Stamp,
}

// ------------------------------------------------------------------ progress

/// Progress of a comparison, for the UI ("wie weit ist er?").
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SyncProgress {
    /// `scanLocal`, `scanRemote`, `hash` (reading changed files), `compare`
    pub phase: &'static str,
    pub local_files: u64,
    pub remote_files: u64,
    /// Files compared (or read, in phase `hash`) so far / in total.
    pub done: u64,
    pub total: u64,
    /// Bytes read for hashing (changed or new files only).
    pub bytes_read: u64,
    /// File currently being read, if any.
    pub current: Option<String>,
}

/// Collects progress and forwards it at most ~6 times per second.
pub struct Reporter<'a> {
    sink: Option<&'a (dyn Fn(&SyncProgress) + Sync)>,
    state: Mutex<(SyncProgress, std::time::Instant)>,
}

impl<'a> Reporter<'a> {
    pub fn none() -> Self {
        Self::make(None)
    }
    pub fn new(sink: &'a (dyn Fn(&SyncProgress) + Sync)) -> Self {
        Self::make(Some(sink))
    }
    fn make(sink: Option<&'a (dyn Fn(&SyncProgress) + Sync)>) -> Self {
        Reporter {
            sink,
            state: Mutex::new((
                SyncProgress::default(),
                std::time::Instant::now() - Duration::from_secs(1),
            )),
        }
    }
    fn update(&self, force: bool, f: impl FnOnce(&mut SyncProgress)) {
        let Some(sink) = self.sink else { return };
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let phase = st.0.phase;
        f(&mut st.0);
        if force || phase != st.0.phase || st.1.elapsed() >= Duration::from_millis(150) {
            st.1 = std::time::Instant::now();
            let snap = st.0.clone();
            drop(st);
            sink(&snap);
        }
    }
}

fn scan(
    root: &Path,
    ctx: &JobCtx,
    rep: &Reporter,
    remote: bool,
) -> Result<HashMap<String, Found>> {
    rep.update(true, |p| p.phase = if remote { "scanRemote" } else { "scanLocal" });
    let mut out = HashMap::new();
    let walker = walkdir::WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !ignored(&e.file_name().to_string_lossy()));
    for e in walker {
        let e = e.map_err(|e| {
            let p = e.path().map(Path::to_path_buf).unwrap_or_else(|| root.to_path_buf());
            CoreError::io(&p, std::io::Error::other(e.to_string()))
        })?;
        if !e.file_type().is_file() {
            continue;
        }
        ctx.check()?;
        rep.update(false, |p| {
            if remote {
                p.remote_files += 1
            } else {
                p.local_files += 1
            }
        });
        let rel = e
            .path()
            .strip_prefix(root)
            .unwrap_or(e.path())
            .display()
            .to_string();
        let md = e.metadata().map_err(|err| {
            CoreError::io(e.path(), std::io::Error::other(err.to_string()))
        })?;
        out.insert(
            rel_key(&rel),
            Found {
                rel,
                stamp: stamp_of(&md),
            },
        );
    }
    Ok(out)
}

/// Hashes are cached per absolute path + size + mtime, so periodic checks do
/// not re-read unchanged files over the network.
fn hash_cached(path: &Path, st: Stamp, rel: &str, ctx: &JobCtx, rep: &Reporter) -> Result<String> {
    type Cache = Mutex<HashMap<String, (Stamp, String)>>;
    static C: OnceLock<Cache> = OnceLock::new();
    let cache = C.get_or_init(|| Mutex::new(HashMap::new()));
    let k = norm(&path.display().to_string());
    if let Some((s, h)) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&k) {
        if *s == st {
            return Ok(h.clone());
        }
    }
    let h = hash_with_progress(path, rel, ctx, rep)?;
    cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(k, (st, h.clone()));
    Ok(h)
}

fn hash_with_progress(path: &Path, rel: &str, ctx: &JobCtx, rep: &Reporter) -> Result<String> {
    use std::io::Read;
    let io = |e| CoreError::io(path, e);
    let mut f = std::fs::File::open(path).map_err(io)?;
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    rep.update(false, |p| p.current = Some(rel.to_string()));
    loop {
        ctx.check()?;
        let n = f.read(&mut buf).map_err(io)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        rep.update(false, |p| p.bytes_read += n as u64);
    }
    Ok(h.finalize().to_hex().to_string())
}

// ------------------------------------------------------------------ status

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SyncAction {
    /// Same on both sides.
    InSync,
    /// Changed or new on the drive → copy to local.
    Download,
    /// Deleted on the drive → delete locally.
    DeleteLocal,
    /// Changed or new locally → copy to the drive.
    Upload,
    /// Deleted locally → delete on the drive.
    DeleteRemote,
    /// Changed differently on both sides.
    Conflict,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SideInfo {
    pub size: u64,
    pub mtime: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncEntry {
    pub path: String,
    pub action: SyncAction,
    pub local: Option<SideInfo>,
    pub remote: Option<SideInfo>,
    /// File existed at the last sync.
    pub tracked: bool,
    #[serde(skip)]
    hash: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub link: SyncLinkInfo,
    pub checked_at: String,
    /// Identifies exactly this state; a sync request must quote it.
    pub fingerprint: String,
    pub in_sync: usize,
    pub pull: usize,
    pub push: usize,
    pub conflicts: usize,
    pub pull_bytes: u64,
    pub push_bytes: u64,
    /// Someone else is currently pushing to the drive.
    pub remote_locked_by: Option<String>,
    /// Entries that are not in sync.
    pub entries: Vec<SyncEntry>,
}

struct Side<'a> {
    path: &'a Path,
    rel: &'a str,
    ctx: &'a JobCtx,
    rep: &'a Reporter<'a>,
}

fn side_changed(
    side: Side,
    found: Option<&Found>,
    base: Option<&BaseEntry>,
    base_stamp: impl Fn(&BaseEntry) -> Stamp,
) -> Result<(bool, Option<String>)> {
    match (found, base) {
        (None, None) => Ok((false, None)),
        (Some(_), None) => Ok((true, None)),
        (None, Some(_)) => Ok((true, None)),
        (Some(f), Some(b)) => {
            if f.stamp == base_stamp(b) {
                return Ok((false, (!b.hash.is_empty()).then(|| b.hash.clone())));
            }
            if f.stamp.size != base_stamp(b).size || b.hash.is_empty() {
                // different size than the synced file (or nothing to compare
                // the content with): treat as changed
                return Ok((true, None));
            }
            let h = hash_cached(side.path, f.stamp, side.rel, side.ctx, side.rep)?;
            Ok((h != b.hash, Some(h)))
        }
    }
}

/// Tolerance for modification times (FAT/SMB round to 2 seconds).
const MTIME_TOLERANCE_MS: i64 = 2_000;

fn same_quick(a: Stamp, b: Stamp) -> bool {
    a.size == b.size && (a.mtime - b.mtime).abs() <= MTIME_TOLERANCE_MS
}

/// Parallel reads (override with `STAR_SYNC_READ_THREADS`, e.g. for slow NAS).
fn read_threads() -> usize {
    std::env::var("STAR_SYNC_READ_THREADS")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|n: &usize| (1..=32).contains(n))
        .unwrap_or(8)
}

/// Read every file whose content has to be compared in parallel up front
/// (network drives are latency bound: several reads at once are much faster).
/// The compare loop then finds the hashes in the cache.
fn prefetch_hashes(
    keys: &BTreeSet<&String>,
    local: &HashMap<String, Found>,
    remote: &HashMap<String, Found>,
    link: &SyncLink,
    roots: (&Path, &Path),
    ctx: &JobCtx,
    rep: &Reporter,
) -> Result<()> {
    use rayon::prelude::*;
    let mut todo: Vec<(PathBuf, Stamp, String)> = Vec::new();
    for k in keys {
        let (l, r, b) = (local.get(*k), remote.get(*k), link.baseline.get(*k));
        // a side differs from the last sync in date only: content decides
        let side = |f: Option<&Found>, bs: Option<Stamp>| match (f, b, bs) {
            (Some(f), Some(b), Some(bs)) => {
                f.stamp != bs && f.stamp.size == bs.size && !b.hash.is_empty()
            }
            _ => false,
        };
        let (mut hl, mut hr) = (
            side(l, b.map(|b| b.local)),
            side(r, b.map(|b| b.remote)),
        );
        // both present, same size, different date and not known from the
        // last sync: compare the contents
        if let (Some(lf), Some(rf)) = (l, r) {
            let unchanged_l = b.map(|b| b.local == lf.stamp).unwrap_or(false);
            let unchanged_r = b.map(|b| b.remote == rf.stamp).unwrap_or(false);
            if lf.stamp.size == rf.stamp.size
                && !same_quick(lf.stamp, rf.stamp)
                && !unchanged_l
                && !unchanged_r
            {
                hl = true;
                hr = true;
            }
        }
        if hl {
            let f = l.unwrap();
            todo.push((roots.0.join(&f.rel), f.stamp, f.rel.clone()));
        }
        if hr {
            let f = r.unwrap();
            todo.push((roots.1.join(&f.rel), f.stamp, f.rel.clone()));
        }
    }
    if todo.is_empty() {
        return Ok(());
    }
    let total = todo.len() as u64;
    rep.update(true, |p| {
        p.phase = "hash";
        p.done = 0;
        p.total = total;
    });
    let done = std::sync::atomic::AtomicU64::new(0);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(read_threads())
        .build()
        .map_err(|e| CoreError::Invalid(e.to_string()))?;
    pool.install(|| {
        todo.par_iter().try_for_each(|(path, st, rel)| {
            hash_cached(path, *st, rel, ctx, rep)?;
            let n = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            rep.update(false, |p| p.done = n);
            Ok::<(), CoreError>(())
        })
    })
}

pub fn status(link: &SyncLink, ctx: &JobCtx) -> Result<SyncStatus> {
    status_with(link, ctx, &Reporter::none())
}

/// Like [`status`], reporting progress.
pub fn status_with(link: &SyncLink, ctx: &JobCtx, rep: &Reporter) -> Result<SyncStatus> {
    let (lroot, rroot) = (PathBuf::from(&link.local), PathBuf::from(&link.remote));
    if !rroot.is_dir() {
        return Err(CoreError::Invalid(format!(
            "Netzlaufwerk nicht erreichbar: {} – ist das Laufwerk verbunden?",
            link.remote
        )));
    }
    if !lroot.is_dir() {
        return Err(CoreError::Invalid(format!(
            "Lokaler Ordner nicht gefunden: {}",
            link.local
        )));
    }
    let remote_locked_by = read_lock(&rroot).map(|l| l.describe());
    let local = scan(&lroot, ctx, rep, false)?;
    let remote = scan(&rroot, ctx, rep, true)?;
    let mut keys: BTreeSet<&String> = local.keys().collect();
    keys.extend(remote.keys());
    keys.extend(link.baseline.keys());

    prefetch_hashes(&keys, &local, &remote, link, (&lroot, &rroot), ctx, rep)?;

    let mut entries = Vec::new();
    let (mut in_sync, mut pull, mut push, mut conflicts) = (0, 0, 0, 0);
    let (mut pull_bytes, mut push_bytes) = (0u64, 0u64);
    let mut fp = blake3::Hasher::new();
    let total = keys.len() as u64;
    for (i, k) in keys.into_iter().enumerate() {
        ctx.check()?;
        rep.update(i == 0, |p| {
            p.phase = "compare";
            p.done = i as u64;
            p.total = total;
        });
        let (l, r, b) = (local.get(k), remote.get(k), link.baseline.get(k));
        let rel = l
            .map(|f| f.rel.clone())
            .or_else(|| r.map(|f| f.rel.clone()))
            .or_else(|| b.map(|b| b.path.clone()))
            .unwrap_or_else(|| k.clone());
        let (lp, rp) = (lroot.join(&rel), rroot.join(&rel));
        let lside = || Side { path: &lp, rel: &rel, ctx, rep };
        let rside = || Side { path: &rp, rel: &rel, ctx, rep };
        let (lc, lh) = side_changed(lside(), l, b, |b| b.local)?;
        let (rc, rh) = side_changed(rside(), r, b, |b| b.remote)?;
        let action = match (lc, rc) {
            (false, false) => SyncAction::InSync,
            (true, false) => {
                if l.is_some() {
                    SyncAction::Upload
                } else {
                    SyncAction::DeleteRemote
                }
            }
            (false, true) => {
                if r.is_some() {
                    SyncAction::Download
                } else {
                    SyncAction::DeleteLocal
                }
            }
            (true, true) => match (l, r) {
                (None, None) => SyncAction::InSync,
                // same size and modification time: identical (like rsync/robocopy)
                (Some(lf), Some(rf)) if same_quick(lf.stamp, rf.stamp) => SyncAction::InSync,
                (Some(lf), Some(rf)) if lf.stamp.size == rf.stamp.size => {
                    let lh = match lh.clone() {
                        Some(h) => h,
                        None => hash_cached(&lp, lf.stamp, &rel, ctx, rep)?,
                    };
                    let rh = match rh.clone() {
                        Some(h) => h,
                        None => hash_cached(&rp, rf.stamp, &rel, ctx, rep)?,
                    };
                    if lh == rh {
                        SyncAction::InSync
                    } else {
                        SyncAction::Conflict
                    }
                }
                _ => SyncAction::Conflict,
            },
        };
        let hash = if action == SyncAction::InSync {
            // known hash of an identical file on both sides (for the baseline);
            // empty = matched by size and date only
            match (l, r) {
                (Some(_), Some(_)) => Some(lh.or(rh).unwrap_or_default()),
                _ => None,
            }
        } else {
            None
        };
        fp.update(k.as_bytes());
        for f in [l, r] {
            match f {
                Some(f) => fp.update(format!("|{}:{}", f.stamp.size, f.stamp.mtime).as_bytes()),
                None => fp.update(b"|-"),
            };
        }
        fp.update(format!("|{action:?}\n").as_bytes());
        match action {
            SyncAction::InSync => in_sync += 1,
            SyncAction::Download | SyncAction::DeleteLocal => {
                pull += 1;
                pull_bytes += r.map(|f| f.stamp.size).unwrap_or(0);
            }
            SyncAction::Upload | SyncAction::DeleteRemote => {
                push += 1;
                push_bytes += l.map(|f| f.stamp.size).unwrap_or(0);
            }
            SyncAction::Conflict => conflicts += 1,
        }
        let side = |f: Option<&Found>| {
            f.map(|f| SideInfo {
                size: f.stamp.size,
                mtime: f.stamp.mtime,
            })
        };
        entries.push(SyncEntry {
            path: rel,
            action,
            local: side(l),
            remote: side(r),
            tracked: b.is_some(),
            hash,
        });
    }
    rep.update(true, |p| {
        p.done = total;
        p.current = None;
    });
    Ok(SyncStatus {
        link: SyncLinkInfo::from(link),
        checked_at: chrono::Utc::now().to_rfc3339(),
        fingerprint: fp.finalize().to_hex()[..16].to_string(),
        in_sync,
        pull,
        push,
        conflicts,
        pull_bytes,
        push_bytes,
        remote_locked_by,
        entries,
    })
}

impl SyncStatus {
    /// Entries for the UI (everything not in sync).
    pub fn pending(mut self) -> Self {
        self.entries.retain(|e| e.action != SyncAction::InSync);
        self
    }
}

// ------------------------------------------------------------------ drive lock

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LockInfo {
    host: String,
    user: String,
    since: String,
}

impl LockInfo {
    fn describe(&self) -> String {
        format!("{} ({}) seit {}", self.user, self.host, self.since)
    }
}

fn me() -> (String, String) {
    (
        std::env::var("COMPUTERNAME").unwrap_or_else(|_| "?".into()),
        std::env::var("USERNAME").unwrap_or_else(|_| "?".into()),
    )
}

/// A fresh lock held by someone else (own locks and stale locks are ignored).
fn read_lock(remote: &Path) -> Option<LockInfo> {
    let p = remote.join(LOCK_FILE);
    let md = std::fs::metadata(&p).ok()?;
    let age = md
        .modified()
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .unwrap_or_default();
    if age > LOCK_STALE {
        return None;
    }
    let info: LockInfo = fsutil::read_json(&p).unwrap_or(LockInfo {
        host: "?".into(),
        user: "?".into(),
        since: "?".into(),
    });
    let (host, user) = me();
    if info.host == host && info.user == user {
        return None;
    }
    Some(info)
}

pub(crate) struct DriveLock(PathBuf);

impl Drop for DriveLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub(crate) fn lock_drive(remote: &Path) -> Result<DriveLock> {
    if let Some(other) = read_lock(remote) {
        return Err(CoreError::Invalid(format!(
            "Das Netzlaufwerk wird gerade von {} aktualisiert. Bitte gleich erneut versuchen.",
            other.describe()
        )));
    }
    let p = remote.join(LOCK_FILE);
    let _ = std::fs::remove_file(&p); // own or stale lock
    let (host, user) = me();
    let info = LockInfo {
        host,
        user,
        since: chrono::Local::now().format("%H:%M").to_string(),
    };
    let data = serde_json::to_vec(&info).unwrap_or_default();
    let res = (|| -> std::io::Result<()> {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&p)?;
        f.write_all(&data)?;
        f.sync_all()
    })();
    res.map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            CoreError::Invalid(
                "Das Netzlaufwerk wird gerade von jemand anderem aktualisiert. Bitte gleich erneut versuchen.".into(),
            )
        } else {
            CoreError::io(&p, e)
        }
    })?;
    Ok(DriveLock(p))
}

// ------------------------------------------------------------------ apply

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Direction {
    Pull,
    Push,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncRequest {
    pub link_id: String,
    pub direction: Direction,
    /// Fingerprint of the status the user confirmed.
    pub fingerprint: String,
    /// Conflicts resolved in favour of the side this direction copies from
    /// (pull: drive version wins, push: local version wins).
    #[serde(default)]
    pub resolve: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncOutcome {
    pub direction: Direction,
    pub files: Vec<String>,
    pub change: txn::TxnResult,
}

/// Execute a pull or push. Re-checks the state first: if anything changed
/// since the user looked at it, nothing is written.
pub fn apply(
    project_root: &Path,
    req: &SyncRequest,
    backup_root: &Path,
    ctx: &JobCtx,
) -> Result<SyncOutcome> {
    let link = find(project_root, &req.link_id)?;
    let (lroot, rroot) = (PathBuf::from(&link.local), PathBuf::from(&link.remote));
    let _safe = crate::deploy::check_busy(&rroot).map_err(CoreError::Invalid)?;
    let _drive_lock = match req.direction {
        Direction::Push => Some(lock_drive(&rroot)?),
        Direction::Pull => {
            if let Some(other) = read_lock(&rroot) {
                return Err(CoreError::Invalid(format!(
                    "Das Netzlaufwerk wird gerade von {} aktualisiert. Bitte gleich erneut versuchen.",
                    other.describe()
                )));
            }
            None
        }
    };
    let report = |p: &SyncProgress| {
        let phase = match p.phase {
            "hash" => "syncRead",
            "compare" => "syncCompare",
            _ => "syncScan",
        };
        let (done, total) = match p.phase {
            "scanLocal" => (p.local_files, 0),
            "scanRemote" => (p.remote_files, 0),
            _ => (p.done, p.total),
        };
        ctx.progress(phase, done, total);
    };
    let st = status_with(&link, ctx, &Reporter::new(&report))?;
    if st.fingerprint != req.fingerprint {
        return Err(CoreError::Invalid(
            "Der Stand hat sich seit der Anzeige geändert. Bitte die Liste aktualisieren und erneut prüfen.".into(),
        ));
    }
    let resolve: BTreeSet<String> = req.resolve.iter().map(|r| rel_key(r)).collect();
    let (from_root, to_root) = match req.direction {
        Direction::Pull => (&rroot, &lroot),
        Direction::Push => (&lroot, &rroot),
    };
    let mut change = Change::default();
    let mut files = Vec::new();
    let n_wanted = st
        .entries
        .iter()
        .filter(|e| match (req.direction, e.action) {
            (Direction::Pull, SyncAction::Download | SyncAction::DeleteLocal) => true,
            (Direction::Push, SyncAction::Upload | SyncAction::DeleteRemote) => true,
            (_, SyncAction::Conflict) => resolve.contains(&rel_key(&e.path)),
            _ => false,
        })
        .count() as u64;
    ctx.progress("syncPrepare", 0, n_wanted);
    for e in &st.entries {
        let wanted = match (req.direction, e.action) {
            (Direction::Pull, SyncAction::Download | SyncAction::DeleteLocal) => true,
            (Direction::Push, SyncAction::Upload | SyncAction::DeleteRemote) => true,
            (_, SyncAction::Conflict) => resolve.contains(&rel_key(&e.path)),
            _ => false,
        };
        if !wanted {
            continue;
        }
        let (src, dst) = (from_root.join(&e.path), to_root.join(&e.path));
        let src_exists = match req.direction {
            Direction::Pull => e.remote.is_some(),
            Direction::Push => e.local.is_some(),
        };
        let dst_exists = match req.direction {
            Direction::Pull => e.local.is_some(),
            Direction::Push => e.remote.is_some(),
        };
        if dst_exists {
            change.delete(&dst)?; // backed up by txn before anything changes
        }
        if src_exists {
            change.copy(&src, &dst)?;
        }
        files.push(e.path.clone());
        ctx.check()?;
        ctx.progress("syncPrepare", files.len() as u64, n_wanted);
    }
    if change.is_empty() {
        return Err(CoreError::Invalid("Nichts zu synchronisieren.".into()));
    }
    let (kind, title) = match req.direction {
        Direction::Pull => ("sync-pull", format!("Pull vom Netzlaufwerk: {}", link.name)),
        Direction::Push => ("sync-push", format!("Push zum Netzlaufwerk: {}", link.name)),
    };
    let result = txn::execute(
        &change,
        &title,
        kind,
        &[to_root.display().to_string()],
        serde_json::json!({
            "sync": { "projectRoot": project_root, "linkId": link.id, "files": files }
        }),
        backup_root,
        ctx,
    )?;

    // New baseline: every applied file plus everything that is identical.
    let applied: BTreeSet<String> = files.iter().map(|f| rel_key(f)).collect();
    let n_applied = applied.len() as u64;
    let mut baselined = 0u64;
    ctx.progress("syncBaseline", 0, n_applied);
    update(project_root, |cfg| {
        let Some(l) = cfg.links.iter_mut().find(|l| l.id == link.id) else {
            return Ok(());
        };
        for e in &st.entries {
            let k = rel_key(&e.path);
            let (lp, rp) = (lroot.join(&e.path), rroot.join(&e.path));
            let hash = if applied.contains(&k) {
                baselined += 1;
                ctx.progress("syncBaseline", baselined, n_applied);
                let src = if req.direction == Direction::Pull { &rp } else { &lp };
                match std::fs::metadata(src) {
                    Ok(md) => Some(hash_cached(src, stamp_of(&md), &e.path, ctx, &Reporter::none())?),
                    Err(_) => None,
                }
            } else if e.action == SyncAction::InSync {
                e.hash.clone()
            } else {
                continue; // still pending: keep the old baseline
            };
            match (hash, std::fs::metadata(&lp), std::fs::metadata(&rp)) {
                // identical by size and date only: remember the dates, no hash
                (Some(hash), Ok(lm), Ok(rm)) => {
                    l.baseline.insert(
                        k,
                        BaseEntry {
                            path: e.path.clone(),
                            hash,
                            local: stamp_of(&lm),
                            remote: stamp_of(&rm),
                        },
                    );
                }
                _ => {
                    l.baseline.remove(&k);
                }
            }
        }
        l.last_sync = Some(chrono::Utc::now().to_rfc3339());
        Ok(())
    })?;
    Ok(SyncOutcome {
        direction: req.direction,
        files,
        change: result,
    })
}

// ------------------------------------------------------------------ tests

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Env {
        _tmp: tempfile::TempDir,
        project: PathBuf,
        local: PathBuf,
        remote: PathBuf,
        backups: PathBuf,
        id: String,
    }

    fn env() -> Env {
        let tmp = tempfile::tempdir().unwrap();
        let (project, local, remote, backups) = (
            tmp.path().join("project"),
            tmp.path().join("local"),
            tmp.path().join("share"),
            tmp.path().join("changes"),
        );
        for d in [&project, &local, &remote, &backups] {
            fs::create_dir_all(d).unwrap();
        }
        let id = add_link(
            &project,
            "Pack",
            &local.display().to_string(),
            &remote.display().to_string(),
        )
        .unwrap()
        .id;
        Env {
            _tmp: tmp,
            project,
            local,
            remote,
            backups,
            id,
        }
    }

    fn write(p: &Path, s: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, s).unwrap();
    }

    fn st(e: &Env) -> SyncStatus {
        status(&find(&e.project, &e.id).unwrap(), &JobCtx::detached()).unwrap()
    }

    fn run(e: &Env, dir: Direction, resolve: &[&str]) -> Result<SyncOutcome> {
        let s = st(e);
        apply(
            &e.project,
            &SyncRequest {
                link_id: e.id.clone(),
                direction: dir,
                fingerprint: s.fingerprint,
                resolve: resolve.iter().map(|s| s.to_string()).collect(),
            },
            &e.backups,
            &JobCtx::detached(),
        )
    }

    fn action(s: &SyncStatus, rel: &str) -> SyncAction {
        s.entries
            .iter()
            .find(|e| rel_key(&e.path) == rel_key(rel))
            .map(|e| e.action)
            .unwrap()
    }

    #[test]
    fn first_sync_then_both_directions() {
        let e = env();
        write(&e.remote.join("stream/a.ydd"), "A1");
        write(&e.remote.join("stream/same.ytd"), "S");
        write(&e.local.join("stream/same.ytd"), "S");
        write(&e.local.join("fxmanifest.lua"), "local only");
        let s = st(&e);
        assert_eq!((s.pull, s.push, s.conflicts, s.in_sync), (1, 1, 0, 1));

        run(&e, Direction::Pull, &[]).unwrap();
        assert_eq!(fs::read_to_string(e.local.join("stream/a.ydd")).unwrap(), "A1");
        let s = st(&e);
        assert_eq!((s.pull, s.push, s.conflicts), (0, 1, 0), "push stays pending");

        run(&e, Direction::Push, &[]).unwrap();
        assert!(e.remote.join("fxmanifest.lua").is_file());
        assert!(!e.remote.join(LOCK_FILE).exists(), "drive lock released");
        let s = st(&e);
        assert_eq!((s.pull, s.push, s.conflicts, s.in_sync), (0, 0, 0, 3));

        // a later change on the drive is offered as pull, with a backup
        std::thread::sleep(Duration::from_millis(20));
        write(&e.remote.join("stream/a.ydd"), "A2-longer");
        let s = st(&e);
        assert_eq!(action(&s, "stream/a.ydd"), SyncAction::Download);
        let out = run(&e, Direction::Pull, &[]).unwrap();
        assert_eq!(fs::read_to_string(e.local.join("stream/a.ydd")).unwrap(), "A2-longer");
        let backup = PathBuf::from(&out.change.backup_dir);
        let saved: Vec<_> = fs::read_dir(&backup).unwrap().flatten().collect();
        assert!(saved
            .iter()
            .any(|f| fs::read_to_string(f.path()).map(|s| s == "A1").unwrap_or(false)));

        // deletion locally → offered as push delete
        fs::remove_file(e.local.join("fxmanifest.lua")).unwrap();
        assert_eq!(action(&st(&e), "fxmanifest.lua"), SyncAction::DeleteRemote);
        run(&e, Direction::Push, &[]).unwrap();
        assert!(!e.remote.join("fxmanifest.lua").exists());
    }

    #[test]
    fn push_and_undo_preserve_both_stream_cache_links() {
        let e = env();
        let live = e.remote.join("feet.ytd");
        let source = e.local.join("feet.ytd");
        write(&source, "old");
        run(&e, Direction::Push, &[]).unwrap();
        let old = e.project.join("cache-old");
        fs::hard_link(&live, &old).unwrap();
        write(&source, "new texture");
        let result=run(&e, Direction::Push, &[]).unwrap();
        assert_eq!(fs::read(&old).unwrap(), b"old");
        let new = e.project.join("cache-new");
        fs::hard_link(&live, &new).unwrap();
        assert!(txn::undo(Path::new(&result.change.backup_dir)).unwrap().skipped.is_empty());
        assert_eq!(fs::read(&new).unwrap(), b"new texture");
        assert_eq!(fs::read(&live).unwrap(), b"old");
    }

    #[test]
    fn conflicts_are_never_applied_without_choice() {
        let e = env();
        write(&e.local.join("a.ytd"), "base");
        write(&e.remote.join("a.ytd"), "base");
        run(&e, Direction::Pull, &[]).unwrap_err(); // nothing to do
        // establish baseline by syncing an extra file
        write(&e.remote.join("b.ytd"), "b");
        run(&e, Direction::Pull, &[]).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        write(&e.local.join("a.ytd"), "local edit");
        write(&e.remote.join("a.ytd"), "drive edit!");
        let s = st(&e);
        assert_eq!(action(&s, "a.ytd"), SyncAction::Conflict);
        assert!(run(&e, Direction::Pull, &[]).is_err());
        assert_eq!(fs::read_to_string(e.local.join("a.ytd")).unwrap(), "local edit");
        run(&e, Direction::Push, &["a.ytd"]).unwrap();
        assert_eq!(fs::read_to_string(e.remote.join("a.ytd")).unwrap(), "local edit");
        assert_eq!(st(&e).conflicts, 0);
    }

    #[test]
    fn stale_view_and_foreign_lock_block_writes() {
        let e = env();
        write(&e.remote.join("a.ytd"), "1");
        let s = st(&e);
        write(&e.remote.join("c.ytd"), "new after view");
        let err = apply(
            &e.project,
            &SyncRequest {
                link_id: e.id.clone(),
                direction: Direction::Pull,
                fingerprint: s.fingerprint,
                resolve: vec![],
            },
            &e.backups,
            &JobCtx::detached(),
        )
        .unwrap_err();
        assert!(err.to_string().contains("geändert"));
        assert!(!e.local.join("a.ytd").exists());

        let foreign = LockInfo {
            host: "OTHER-PC".into(),
            user: "kollege".into(),
            since: "12:00".into(),
        };
        fs::write(e.remote.join(LOCK_FILE), serde_json::to_vec(&foreign).unwrap()).unwrap();
        assert!(st(&e).remote_locked_by.is_some());
        assert!(run(&e, Direction::Pull, &[]).unwrap_err().to_string().contains("kollege"));
        write(&e.local.join("x.ytd"), "x");
        assert!(run(&e, Direction::Push, &[]).is_err());
        assert!(!e.remote.join("x.ytd").exists());
        // the lock file itself is never synced
        assert!(st(&e).entries.iter().all(|x| !x.path.contains(LOCK_FILE)));
    }

    fn set_mtime(p: &Path, ago: Duration) {
        let f = fs::OpenOptions::new().write(true).open(p).unwrap();
        f.set_modified(SystemTime::now() - ago).unwrap();
    }

    fn collect(link: &SyncLink) -> (SyncStatus, Vec<SyncProgress>) {
        let seen = Mutex::new(Vec::<SyncProgress>::new());
        let sink = |p: &SyncProgress| seen.lock().unwrap().push(p.clone());
        let st = status_with(link, &JobCtx::detached(), &Reporter::new(&sink)).unwrap();
        (st, seen.into_inner().unwrap())
    }

    #[test]
    fn progress_is_reported_and_check_can_be_cancelled() {
        let e = env();
        write(&e.remote.join("a.ytd"), &"x".repeat(3 << 20));
        write(&e.local.join("a.ytd"), &"y".repeat(3 << 20));
        set_mtime(&e.remote.join("a.ytd"), Duration::from_secs(3600));
        write(&e.local.join("b.ydd"), "b");
        let link = find(&e.project, &e.id).unwrap();
        let (st, seen) = collect(&link);
        assert_eq!(st.conflicts, 1, "same size, different date and content");
        let phases: Vec<&str> = seen.iter().map(|p| p.phase).collect();
        for ph in ["scanLocal", "scanRemote", "hash", "compare"] {
            assert!(phases.contains(&ph), "{ph} missing in {phases:?}");
        }
        let last = seen.last().unwrap();
        assert_eq!((last.done, last.total, last.local_files, last.remote_files), (2, 2, 2, 1));
        assert_eq!(last.bytes_read, 6 << 20, "both 3 MiB files read once");

        let err = status_with(&link, &JobCtx::cancelled(), &Reporter::none()).unwrap_err();
        assert!(matches!(err, CoreError::Cancelled));
    }

    #[test]
    fn quick_check_skips_reading_identical_copies() {
        let e = env();
        for i in 0..20 {
            let rel = format!("stream/f{i}.ydd");
            write(&e.local.join(&rel), &"z".repeat(1 << 16));
            write(&e.remote.join(&rel), &"z".repeat(1 << 16));
        }
        // a copy that kept its date but is the same file
        let link = find(&e.project, &e.id).unwrap();
        let (st, seen) = collect(&link);
        assert_eq!((st.in_sync, st.pull, st.push, st.conflicts), (20, 0, 0, 0));
        assert_eq!(seen.last().unwrap().bytes_read, 0, "nothing read");

        // after a sync the baseline knows the dates; a later date-only change
        // on one side counts as changed (no hash to compare with)
        write(&e.local.join("extra.lua"), "x");
        run(&e, Direction::Push, &[]).unwrap();
        let s = st_now(&e);
        assert_eq!((s.in_sync, s.pull, s.push, s.conflicts), (21, 0, 0, 0));
        set_mtime(&e.remote.join("stream/f3.ydd"), Duration::from_secs(7200));
        let s = st_now(&e);
        assert_eq!(action(&s, "stream/f3.ydd"), SyncAction::Download);
    }

    fn st_now(e: &Env) -> SyncStatus {
        st(e)
    }

    #[test]
    fn push_reports_progress_in_files() {
        use crate::jobs::{JobInfo, JobManager};
        let e = env();
        for i in 0..5 {
            write(&e.remote.join(format!("f{i}.ydd")), "old");
        }
        run(&e, Direction::Pull, &[]).unwrap();
        for i in 0..5 {
            write(&e.local.join(format!("f{i}.ydd")), "new content");
        }
        let s = st(&e);
        assert_eq!(s.push, 5);
        let seen = std::sync::Arc::new(Mutex::new(Vec::<(String, u64, u64)>::new()));
        let mgr = JobManager::new();
        let sink = seen.clone();
        mgr.set_sink(std::sync::Arc::new(move |j: &JobInfo| {
            sink.lock().unwrap().push((j.phase.clone(), j.done, j.total))
        }));
        let (project, backups, id) = (e.project.clone(), e.backups.clone(), e.id.clone());
        let job = mgr.spawn("sync", "push", move |ctx| {
            apply(
                &project,
                &SyncRequest { link_id: id, direction: Direction::Push, fingerprint: s.fingerprint, resolve: vec![] },
                &backups,
                ctx,
            )?;
            Ok(serde_json::Value::Null)
        });
        assert_eq!(mgr.wait(job).unwrap().status, crate::jobs::JobStatus::Completed);
        let seen = seen.lock().unwrap();
        let last = |ph: &str| seen.iter().rev().find(|(p, _, _)| p == ph).cloned();
        assert_eq!(last("backup"), Some(("backup".into(), 5, 5)), "{seen:?}");
        assert_eq!(last("stage"), Some(("stage".into(), 5, 5)), "five files copied");
        assert_eq!(last("commit"), Some(("commit".into(), 5, 5)));
        assert_eq!(last("syncBaseline"), Some(("syncBaseline".into(), 5, 5)));
        assert!(last("syncCompare").is_some());
        assert_eq!(last("syncPrepare"), Some(("syncPrepare".into(), 5, 5)));
    }

    #[test]
    fn cancelled_push_rolls_back_cleanly() {
        use crate::jobs::{JobInfo, JobManager, JobStatus};
        let e = env();
        for i in 0..6 {
            write(&e.remote.join(format!("f{i}.ydd")), "old");
        }
        run(&e, Direction::Pull, &[]).unwrap();
        for i in 0..6 {
            write(&e.local.join(format!("f{i}.ydd")), "new content");
        }
        let s = st(&e);
        let mgr = JobManager::new();
        let m2 = mgr.clone();
        let phases = std::sync::Arc::new(Mutex::new(Vec::<String>::new()));
        let ph = phases.clone();
        mgr.set_sink(std::sync::Arc::new(move |j: &JobInfo| {
            ph.lock().unwrap().push(j.phase.clone());
            if j.phase == "stage" {
                m2.cancel(j.id);
            }
        }));
        let (project, backups, id) = (e.project.clone(), e.backups.clone(), e.id.clone());
        let job = mgr.spawn("sync", "push", move |ctx| {
            apply(
                &project,
                &SyncRequest { link_id: id, direction: Direction::Push, fingerprint: s.fingerprint, resolve: vec![] },
                &backups,
                ctx,
            )?;
            Ok(serde_json::Value::Null)
        });
        let j = mgr.wait(job).unwrap();
        assert_eq!(j.status, JobStatus::Cancelled, "{:?}", j.error);
        assert!(phases.lock().unwrap().iter().any(|p| p == "rollback"));
        for i in 0..6 {
            assert_eq!(fs::read_to_string(e.remote.join(format!("f{i}.ydd"))).unwrap(), "old");
        }
        let leftovers: Vec<_> = fs::read_dir(&e.remote)
            .unwrap()
            .flatten()
            .filter(|d| d.file_name().to_string_lossy().starts_with(".star-"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
        assert_eq!(st(&e).push, 6, "still pending after the cancelled push");
    }

    #[test]
    fn link_validation() {
        let e = env();
        let l = e.local.display().to_string();
        assert!(add_link(&e.project, "", &l, &e.local.join("sub").display().to_string()).is_err());
        assert!(add_link(&e.project, "", &l, &e.remote.display().to_string()).is_err(), "duplicate");
        assert!(add_link(&e.project, "", &l, "Z:\\does\\not\\exist").is_err());
        remove_link(&e.project, &e.id).unwrap();
        assert!(load(&e.project).unwrap().links.is_empty());
    }

    /// Same cycle against a real SMB path. Run manually:
    /// `STAR_SYNC_TEST_UNC=\\127.0.0.1\C$\...\empty-dir cargo test -p clothing-core sync -- --ignored`
    #[test]
    #[ignore]
    fn unc_share_roundtrip() {
        let Ok(share) = std::env::var("STAR_SYNC_TEST_UNC") else {
            return;
        };
        let remote = PathBuf::from(&share).join(format!("sync-{}", std::process::id()));
        fs::create_dir_all(&remote).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let (project, local, backups) = (tmp.path().join("p"), tmp.path().join("l"), tmp.path().join("b"));
        for d in [&project, &local, &backups] {
            fs::create_dir_all(d).unwrap();
        }
        let id = add_link(&project, "", &local.display().to_string(), &remote.display().to_string())
            .unwrap()
            .id;
        let e = Env { _tmp: tmp, project, local, remote: remote.clone(), backups, id };
        write(&e.remote.join("stream/jbib_000_u.ydd"), "drive");
        write(&e.local.join("stream/jbib_000_diff_000_a_uni.ytd"), "local");
        run(&e, Direction::Pull, &[]).unwrap();
        run(&e, Direction::Push, &[]).unwrap();
        let s = st(&e);
        assert_eq!((s.pull, s.push, s.conflicts, s.in_sync), (0, 0, 0, 2));
        std::thread::sleep(Duration::from_millis(50));
        write(&e.remote.join("stream/jbib_000_u.ydd"), "drive v2");
        write(&e.local.join("stream/jbib_000_u.ydd"), "local v2!");
        assert_eq!(st(&e).conflicts, 1);
        run(&e, Direction::Pull, &["stream/jbib_000_u.ydd"]).unwrap();
        assert_eq!(fs::read_to_string(e.local.join("stream/jbib_000_u.ydd")).unwrap(), "drive v2");
        assert!(!e.remote.join(LOCK_FILE).exists());
        fs::remove_dir_all(&remote).unwrap();
    }

    /// Timing over a real share. Run manually with `--ignored --nocapture`,
    /// `STAR_SYNC_TEST_UNC` set (see above) and optionally `STAR_SYNC_READ_THREADS`.
    #[test]
    #[ignore]
    fn unc_timing() {
        let Ok(share) = std::env::var("STAR_SYNC_TEST_UNC") else {
            return;
        };
        let remote = PathBuf::from(&share).join(format!("timing-{}", std::process::id()));
        let tmp = tempfile::tempdir().unwrap();
        let (project, local) = (tmp.path().join("p"), tmp.path().join("l"));
        for d in [&project, &local, &remote] {
            fs::create_dir_all(d).unwrap();
        }
        let blk: Vec<u8> = (0..(4u32 << 20)).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
        for i in 0..200 {
            let rel = format!("f{i:03}.ydd");
            fs::write(local.join(&rel), &blk).unwrap();
            fs::write(remote.join(&rel), &blk).unwrap();
        }
        let id = add_link(&project, "", &local.display().to_string(), &remote.display().to_string())
            .unwrap()
            .id;
        let link = find(&project, &id).unwrap();
        let t = std::time::Instant::now();
        let s = status(&link, &JobCtx::detached()).unwrap();
        println!("quick check (same dates): {:?}, in sync {}", t.elapsed(), s.in_sync);
        for i in 0..200 {
            set_mtime(&remote.join(format!("f{i:03}.ydd")), Duration::from_secs(3600));
        }
        let t = std::time::Instant::now();
        let s = status(&link, &JobCtx::detached()).unwrap();
        println!("content compare 2x800 MB: {:?}, in sync {}", t.elapsed(), s.in_sync);
        fs::remove_dir_all(&remote).unwrap();
    }
}
