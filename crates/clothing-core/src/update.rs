//! Update a pack in place while its server keeps running.
//!
//! FXServer hardlinks every stream file into its cache at startup. Writing into
//! an existing file would change the cached copy as well, so new content is
//! prepared in `<pack>/_tmp` and only ever renamed over the old name. Backup,
//! manifest and undo are those of [`crate::txn`].

use crate::deploy;
use crate::error::{CoreError, Result};
use crate::fsutil;
use crate::jobs::JobCtx;
use crate::sync;
use crate::txn::{self, FileOp, TxnManifest, TxnResult};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const KIND: &str = "server-update";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatePlan {
    /// Identifies the state the user confirmed.
    pub digest: String,
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub unchanged: usize,
    /// Only on the server. Shown, never deleted.
    pub server_only: Vec<String>,
    pub bytes: u64,
}

fn invalid(e: impl Into<String>) -> CoreError {
    CoreError::Invalid(e.into())
}

fn compare(source: &Path, target: &Path, ctx: &JobCtx) -> Result<(UpdatePlan, Vec<FileOp>)> {
    for (dir, name) in [(source, "Pack"), (target, "Zielordner")] {
        if !["fxmanifest.lua", "__resource.lua"]
            .iter()
            .any(|m| dir.join(m).is_file())
        {
            return Err(invalid(format!(
                "{name} ohne fxmanifest.lua: {}. Bitte den Resource-Ordner wählen.",
                dir.display()
            )));
        }
    }
    let real = |p: &Path| p.canonicalize().map_err(|e| CoreError::io(p, e));
    let (a, b) = (real(source)?, real(target)?);
    if a.starts_with(&b) || b.starts_with(&a) {
        return Err(invalid("Pack und Zielordner überlappen sich."));
    }
    let tree = |root: &Path| -> Result<Vec<(String, String)>> {
        let mut files: Vec<_> = deploy::tree(root, ctx)
            .map_err(|e| {
                ctx.check()
                    .err()
                    .unwrap_or(invalid(format!("{}: {e}", root.display())))
            })?
            .into_iter()
            .filter(|(rel, _)| !rel.split('/').any(sync::ignored))
            .collect();
        files.sort_by_cached_key(|(rel, _)| (txn::rank(rel), rel.to_lowercase()));
        Ok(files)
    };
    let (new, old) = (tree(source)?, tree(target)?);
    let mut on_server: HashMap<String, &(String, String)> =
        old.iter().map(|f| (f.0.to_lowercase(), f)).collect();
    let mut plan = UpdatePlan {
        digest: String::new(),
        added: Vec::new(),
        changed: Vec::new(),
        unchanged: 0,
        server_only: Vec::new(),
        bytes: 0,
    };
    let (mut additions, mut replacements) = (Vec::new(), Vec::new());
    for (rel, hash) in &new {
        let from = source.join(rel);
        let size = std::fs::metadata(&from)
            .map_err(|e| CoreError::io(&from, e))?
            .len();
        // Keep the spelling the server already uses.
        let known = on_server.remove(&rel.to_lowercase());
        let to = target
            .join(known.map_or(rel, |k| &k.0))
            .display()
            .to_string();
        let ops = match known {
            Some((_, before)) if before == hash => {
                plan.unchanged += 1;
                continue;
            }
            Some((_, before)) => {
                plan.changed.push(rel.clone());
                replacements.push(FileOp::Delete {
                    path: to.clone(),
                    hash: before.clone(),
                    size,
                });
                &mut replacements
            }
            None => {
                plan.added.push(rel.clone());
                &mut additions
            }
        };
        ops.push(FileOp::Copy {
            from: from.display().to_string(),
            to,
            hash: hash.clone(),
            size,
        });
        plan.bytes += size;
    }
    plan.server_only = on_server.values().map(|f| f.0.clone()).collect();
    plan.server_only.sort();
    additions.append(&mut replacements);
    plan.digest = txn::hash_bytes(&serde_json::to_vec(&additions)?);
    Ok((plan, additions))
}

pub fn plan(source: &Path, target: &Path, ctx: &JobCtx) -> Result<UpdatePlan> {
    if let Some(e) = deploy::check_busy(target).err() {
        return Err(invalid(e));
    }
    Ok(compare(source, target, ctx)?.0)
}

pub fn start(
    source: &Path,
    target: &Path,
    digest: &str,
    backup_root: &Path,
    ctx: &JobCtx,
) -> Result<TxnResult> {
    let _safe = deploy::check_busy(target).map_err(invalid)?;
    let same = |p: &str| txn::key(p) == txn::key(&target.display().to_string());
    if open_updates(backup_root)
        .iter()
        .any(|(_, m)| m.roots.iter().any(|r| same(r)))
    {
        return Err(invalid(
            "Ein früheres Update dieses Packs ist unvollständig. Bitte zuerst fortsetzen oder zurücksetzen.",
        ));
    }
    if backup_root.starts_with(target) {
        return Err(invalid("Der Sicherungsordner liegt im Pack."));
    }
    let (plan, ops) = compare(source, target, ctx)?;
    if plan.digest != digest {
        return Err(invalid(
            "Der Stand hat sich seit der Vorschau geändert. Bitte erneut vergleichen.",
        ));
    }
    if ops.is_empty() {
        return Err(invalid("Das Pack ist bereits aktuell."));
    }
    let _drive = sync::lock_drive(target)?;
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let (dir, m) = txn::begin(
        &ops,
        &format!("Server-Update: {name}"),
        KIND,
        &[target.display().to_string()],
        serde_json::json!({ "source": source }),
        backup_root,
    )?;
    run(&dir, m, ctx)
}

/// Finish an interrupted update.
pub fn resume(dir: &Path, ctx: &JobCtx) -> Result<TxnResult> {
    let m = open_manifest(dir)?;
    let target = root(&m)?;
    let _safe = deploy::check_busy(&target).map_err(invalid)?;
    let _drive = sync::lock_drive(&target)?;
    run(dir, m, ctx)
}

/// Bring the pack back to the state before an interrupted update.
pub fn reset(dir: &Path, ctx: &JobCtx) -> Result<TxnResult> {
    let m = open_manifest(dir)?;
    let target = root(&m)?;
    let _safe = deploy::check_busy(&target).map_err(invalid)?;
    let _drive = sync::lock_drive(&target)?;
    restore(dir, m, ctx)
}

fn run(dir: &Path, mut m: TxnManifest, ctx: &JobCtx) -> Result<TxnResult> {
    match transfer(dir, &m, ctx) {
        Ok(()) => {
            m.completed = true;
            fsutil::write_json_atomic(&dir.join(txn::MANIFEST), &m)?;
            txn::remove_temp_dirs(&m);
            Ok(txn::result(dir, &m))
        }
        Err(e) => match restore(dir, m, ctx) {
            Ok(_) if matches!(e, CoreError::Cancelled) => Err(e),
            Ok(_) => Err(invalid(format!(
                "{e}\nDas Pack ist wieder auf dem alten Stand."
            ))),
            Err(r) => Err(invalid(format!("{e}\n{r}"))),
        },
    }
}

struct Item<'a> {
    from: &'a Path,
    to: &'a Path,
    tmp: &'a Path,
    before: Option<&'a str>,
    after: &'a str,
    backup: Option<PathBuf>,
}

fn items<'a>(dir: &Path, m: &'a TxnManifest) -> Vec<Item<'a>> {
    let mut old = None;
    let mut out = Vec::new();
    for (i, op) in m.ops.iter().enumerate() {
        match op {
            // `compare` puts the old file right before its replacement.
            FileOp::Delete { hash, .. } => {
                old = Some((
                    hash.as_str(),
                    dir.join(m.backups[i].as_deref().unwrap_or_default()),
                ))
            }
            FileOp::Copy { from, to, hash, .. } => {
                let (before, backup) = old.take().unzip();
                out.push(Item {
                    from: Path::new(from),
                    to: Path::new(to),
                    tmp: Path::new(m.temps[i].as_deref().unwrap_or_default()),
                    before,
                    after: hash,
                    backup,
                });
            }
            _ => {}
        }
    }
    out
}

fn current(p: &Path) -> Result<Option<String>> {
    match txn::hash_file(p) {
        Ok(h) => Ok(Some(h)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(CoreError::io(p, e)),
    }
}

/// Copy unless a complete copy is already there (resumed update).
fn copy_checked(from: &Path, to: &Path, hash: &str) -> Result<()> {
    if current(to)?.as_deref() == Some(hash) {
        return Ok(());
    }
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d).map_err(|e| CoreError::io(d, e))?;
    }
    let _ = std::fs::remove_file(to);
    txn::copy_synced(from, to)?;
    txn::verify(to, hash)
}

fn transfer(dir: &Path, m: &TxnManifest, ctx: &JobCtx) -> Result<()> {
    let changed = |i: &Item| {
        invalid(format!(
            "Datei wurde auf dem Server geändert: {}",
            i.to.display()
        ))
    };
    let items = items(dir, m);
    let mut open = Vec::new();
    for i in &items {
        let now = current(i.to)?;
        if now.as_deref() == Some(i.after) {
            continue; // swapped before the interruption
        }
        if now.as_deref() != i.before {
            return Err(changed(i));
        }
        open.push(i);
    }
    let n = open.len() as u64;
    for (k, i) in open.iter().enumerate() {
        ctx.check()?;
        ctx.progress("backup", k as u64, n);
        if let (Some(b), Some(h)) = (&i.backup, i.before) {
            copy_checked(i.to, b, h)?;
        }
    }
    for (k, i) in open.iter().enumerate() {
        ctx.check()?;
        ctx.progress("stage", k as u64, n);
        copy_checked(i.from, i.tmp, i.after)?;
    }
    for i in &open {
        ctx.check()?;
        if current(i.to)?.as_deref() != i.before {
            return Err(changed(i));
        }
    }
    // From here on the pack is mixed: be quick and do not stop on cancel.
    for (k, i) in open.iter().enumerate() {
        ctx.progress("commit", k as u64, n);
        if i.before.is_none() {
            if i.to.exists() {
                return Err(changed(i));
            }
            if let Some(d) = i.to.parent() {
                std::fs::create_dir_all(d).map_err(|e| CoreError::io(d, e))?;
            }
        }
        fsutil::replace(i.tmp, i.to)?;
    }
    items.iter().try_for_each(|i| txn::verify(i.to, i.after))
}

fn restore(dir: &Path, mut m: TxnManifest, ctx: &JobCtx) -> Result<TxnResult> {
    let r = txn::revert_state(&m, dir, &|done, total| {
        ctx.progress("rollback", done, total)
    });
    // The report alone does not notice a lost connection, so look again.
    let stuck: Vec<String> = items(dir, &m)
        .iter()
        .filter(|i| match current(i.to) {
            Ok(now) => {
                now.as_deref() != i.before && (now.is_none() || now.as_deref() == Some(i.after))
            }
            Err(_) => true,
        })
        .map(|i| i.to.display().to_string())
        .collect();
    if !stuck.is_empty() || root(&m).is_err() {
        return Err(invalid(format!(
            "Das Pack ist in einem gemischten Stand. Vor dem nächsten Serverneustart fortsetzen oder zurücksetzen.\nNicht zurückgesetzt: {}\nSicherung: {}",
            stuck.join(", "),
            dir.display()
        )));
    }
    m.undone_at = Some(chrono::Utc::now().to_rfc3339());
    fsutil::write_json_atomic(&dir.join(txn::MANIFEST), &m)?;
    txn::remove_temp_dirs(&m);
    if !r.skipped.is_empty() {
        return Err(invalid(format!(
            "Zurückgesetzt. Von jemand anderem geänderte Dateien blieben unverändert: {}",
            r.skipped.join(", ")
        )));
    }
    Ok(txn::result(dir, &m))
}

// ------------------------------------------------------------- interruption

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Interrupted {
    pub backup_dir: String,
    pub target: String,
    pub created_at: String,
    /// "old", "new", "mixed" or "unreachable".
    pub state: &'static str,
    pub done: usize,
    pub total: usize,
}

fn root(m: &TxnManifest) -> Result<PathBuf> {
    let p = PathBuf::from(m.roots.first().map(String::as_str).unwrap_or_default());
    if !p.is_dir() {
        return Err(invalid(format!(
            "Zielordner nicht erreichbar: {}",
            p.display()
        )));
    }
    Ok(p)
}

fn open_manifest(dir: &Path) -> Result<TxnManifest> {
    let m = txn::read_manifest(dir)?;
    if m.kind != KIND || m.completed || m.undone_at.is_some() {
        return Err(invalid("Kein unterbrochenes Update."));
    }
    Ok(m)
}

fn open_updates(backup_root: &Path) -> Vec<(PathBuf, TxnManifest)> {
    txn::history(backup_root, Some(KIND))
        .into_iter()
        .filter(|h| !h.completed)
        .map(|h| PathBuf::from(h.backup_dir))
        .filter_map(|d| open_manifest(&d).ok().map(|m| (d, m)))
        .collect()
}

/// Updates that stopped half way (crash, lost connection), judged by the files on the server.
pub fn interrupted(backup_root: &Path) -> Vec<Interrupted> {
    open_updates(backup_root)
        .into_iter()
        .map(|(dir, m)| {
            let items = items(&dir, &m);
            let states: Result<Vec<bool>> = root(&m).and_then(|_| {
                items
                    .iter()
                    .map(|i| Ok(current(i.to)?.as_deref() == Some(i.after)))
                    .collect()
            });
            let done = states
                .as_ref()
                .map_or(0, |s| s.iter().filter(|d| **d).count());
            Interrupted {
                backup_dir: dir.display().to_string(),
                target: m.roots.concat(),
                created_at: m.created_at.clone(),
                state: match (&states, done) {
                    (Err(_), _) => "unreachable",
                    (_, 0) => "old",
                    (_, d) if d == items.len() => "new",
                    _ => "mixed",
                },
                done,
                total: items.len(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Env {
        _tmp: tempfile::TempDir,
        source: PathBuf,
        target: PathBuf,
        backups: PathBuf,
    }

    fn write(p: &Path, s: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, s).unwrap();
    }

    /// `STAR_UPDATE_UNC` maps the temp folder to a share, e.g. `\\\\localhost\\C$`.
    fn env() -> Env {
        let tmp = tempfile::tempdir().unwrap();
        let (source, mut target) = (tmp.path().join("build"), tmp.path().join("server/pack"));
        for d in [&source, &target] {
            write(&d.join("fxmanifest.lua"), "fx_version 'cerulean'");
            write(&d.join("stream/same.ytd"), "same");
        }
        for f in ["stream/a.ydd", "stream/b.ytd", "shop.meta", "stream/z.ymt"] {
            write(&source.join(f), &format!("new {f}"));
            write(&target.join(f), &format!("old {f}"));
        }
        write(&source.join("stream/sub/added.ytd"), "added");
        write(&target.join("stream/server.ytd"), "server only");
        if let Ok(share) = std::env::var("STAR_UPDATE_UNC") {
            let rest = target.display().to_string();
            target = PathBuf::from(format!("{share}{}", &rest[2..]));
            assert!(target.is_dir(), "{}", target.display());
        }
        Env {
            source,
            target,
            backups: tmp.path().join("changes"),
            _tmp: tmp,
        }
    }

    fn snapshot(root: &Path) -> deploy::Tree {
        deploy::tree(root, &JobCtx::detached()).unwrap()
    }

    impl Env {
        fn plan(&self) -> UpdatePlan {
            plan(&self.source, &self.target, &JobCtx::detached()).unwrap()
        }
        fn start(&self, digest: &str) -> Result<TxnResult> {
            start(
                &self.source,
                &self.target,
                digest,
                &self.backups,
                &JobCtx::detached(),
            )
        }
        fn read(&self, f: &str) -> String {
            fs::read_to_string(self.target.join(f)).unwrap()
        }
        /// State right after a crash: everything prepared, `swapped` files already replaced.
        fn crash(&self, swapped: usize) -> PathBuf {
            let (_, ops) = compare(&self.source, &self.target, &JobCtx::detached()).unwrap();
            let roots = [self.target.display().to_string()];
            let extra = serde_json::Value::Null;
            let (dir, m) = txn::begin(&ops, "t", KIND, &roots, extra, &self.backups).unwrap();
            for (n, i) in items(&dir, &m).iter().enumerate() {
                if let (Some(b), Some(h)) = (&i.backup, i.before) {
                    copy_checked(i.to, b, h).unwrap();
                }
                copy_checked(i.from, i.tmp, i.after).unwrap();
                if n < swapped {
                    fs::create_dir_all(i.to.parent().unwrap()).unwrap();
                    fsutil::replace(i.tmp, i.to).unwrap();
                }
            }
            dir
        }
    }

    #[test]
    fn hardlinks_keep_the_old_content() {
        let e = env();
        let cache = e.target.parent().unwrap().join("cache");
        fs::create_dir_all(&cache).unwrap();
        let files = ["stream/a.ydd", "stream/b.ytd", "shop.meta", "stream/z.ymt"];
        for (i, f) in files.iter().enumerate() {
            fs::hard_link(e.target.join(f), cache.join(i.to_string())).unwrap();
        }
        let p = e.plan();
        assert_eq!(p.added, ["stream/sub/added.ytd"]);
        assert_eq!(p.changed, files, "metadata after textures, YMT last");
        assert_eq!(
            (p.unchanged, p.server_only.as_slice()),
            (2, &["stream/server.ytd".to_string()][..])
        );
        let r = e.start(&p.digest).unwrap();
        for (i, f) in files.iter().enumerate() {
            assert_eq!(
                fs::read_to_string(cache.join(i.to_string())).unwrap(),
                format!("old {f}")
            );
            assert_eq!(e.read(f), format!("new {f}"));
        }
        assert_eq!(e.read("stream/sub/added.ytd"), "added");
        assert_eq!(e.read("stream/server.ytd"), "server only");
        assert!(!e.target.join("_tmp").exists());
        assert!(e.start(&e.plan().digest).is_err(), "nothing left to do");
        assert!(interrupted(&e.backups).is_empty());
        // also undone without writing into existing files
        let cache2 = cache.join("new");
        fs::hard_link(e.target.join("stream/z.ymt"), &cache2).unwrap();
        assert!(txn::undo(Path::new(&r.backup_dir))
            .unwrap()
            .skipped
            .is_empty());
        assert_eq!(e.read("stream/z.ymt"), "old stream/z.ymt");
        assert_eq!(fs::read_to_string(cache2).unwrap(), "new stream/z.ymt");
        assert!(!e.target.join("stream/sub").exists());
    }

    #[test]
    fn readers_never_see_half_a_file() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let e = env();
        let file = e.target.join("stream/b.ytd");
        let contents: Vec<Vec<u8>> = (0..2u8).map(|i| vec![i; 300_000]).collect();
        fs::write(&file, &contents[0]).unwrap();
        let stop = AtomicBool::new(false);
        std::thread::scope(|s| {
            let reader = s.spawn(|| {
                let mut n = 0;
                while !stop.load(Ordering::Relaxed) {
                    let b = fs::read(&file).unwrap();
                    assert!(contents.contains(&b), "{} bytes", b.len());
                    n += 1;
                    if std::env::var_os("STAR_UPDATE_UNC").is_some() {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                }
                n
            });
            let written =
                (1..=200).try_for_each(|i| fsutil::write_atomic(&file, &contents[i % 2]));
            stop.store(true, Ordering::Relaxed);
            written.unwrap();
            assert!(reader.join().unwrap() > 0);
        });
    }

    #[test]
    fn cancel_while_copying_changes_nothing() {
        use crate::jobs::{JobInfo, JobManager, JobStatus};
        let e = env();
        let (before, digest) = (snapshot(&e.target), e.plan().digest);
        let mgr = JobManager::new();
        let m2 = mgr.clone();
        mgr.set_sink(std::sync::Arc::new(move |j: &JobInfo| {
            if j.phase == "stage" {
                m2.cancel(j.id);
            }
        }));
        let (a, b, c) = (e.source.clone(), e.target.clone(), e.backups.clone());
        let id = mgr.spawn("t", "t", move |ctx| {
            start(&a, &b, &digest, &c, ctx)?;
            Ok(serde_json::Value::Null)
        });
        let j = mgr.wait(id).unwrap();
        assert_eq!(j.status, JobStatus::Cancelled, "{:?}", j.error);
        assert_eq!(snapshot(&e.target), before);
        assert!(!e.target.join("_tmp").exists());
        assert!(interrupted(&e.backups).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn failure_while_swapping_rolls_back() {
        use std::os::windows::fs::OpenOptionsExt;
        let e = env();
        let (before, p) = (snapshot(&e.target), e.plan());
        // readable, but neither writable nor replaceable
        let ymt = e.target.join("stream/z.ymt");
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&ymt)
            .unwrap();
        let err = e.start(&p.digest).unwrap_err().to_string();
        assert!(
            err.contains("z.ymt") && err.contains("alten Stand"),
            "{err}"
        );
        drop(held);
        assert_eq!(snapshot(&e.target), before);
        assert!(interrupted(&e.backups).is_empty());
        e.start(&e.plan().digest).unwrap();
    }

    #[test]
    fn changed_on_the_server_after_the_preview() {
        let e = env();
        let p = e.plan();
        write(&e.target.join("stream/b.ytd"), "edited");
        let before = snapshot(&e.target);
        assert!(e.start(&p.digest).is_err());
        assert_eq!(snapshot(&e.target), before);

        // changed after the manifest was written: nothing is replaced either
        let dir = e.crash(0);
        write(&e.target.join("stream/z.ymt"), "edited");
        let err = resume(&dir, &JobCtx::detached()).unwrap_err().to_string();
        assert!(err.contains("Datei wurde auf dem Server geändert"), "{err}");
        assert_eq!(e.read("stream/z.ymt"), "edited");
        assert_eq!(e.read("stream/a.ydd"), "old stream/a.ydd");
        assert!(!e.target.join("stream/sub").exists());

        // a new name that appeared meanwhile is never overwritten
        let dir = e.crash(0);
        write(&e.target.join("stream/sub/added.ytd"), "theirs");
        assert!(resume(&dir, &JobCtx::detached()).is_err());
        assert_eq!(e.read("stream/sub/added.ytd"), "theirs");
        assert_eq!(e.read("stream/a.ydd"), "old stream/a.ydd");
    }

    #[test]
    fn interrupted_update_can_be_finished_or_taken_back() {
        let ctx = JobCtx::detached();
        let e = env();
        let before = snapshot(&e.target);
        let dir = e.crash(3);
        let i = &interrupted(&e.backups)[0];
        assert_eq!((i.state, i.done, i.total), ("mixed", 3, 5));
        assert!(e
            .start("")
            .unwrap_err()
            .to_string()
            .contains("unvollständig"));
        reset(&dir, &ctx).unwrap();
        assert_eq!(snapshot(&e.target), before);
        assert!(!e.target.join("_tmp").exists());

        let dir = e.crash(3);
        // a half written copy is made again
        let m = txn::read_manifest(&dir).unwrap();
        fs::write(items(&dir, &m)[4].tmp, "ha").unwrap();
        resume(&dir, &ctx).unwrap();
        assert_eq!(e.read("stream/z.ymt"), "new stream/z.ymt");
        assert!(!e.target.join("_tmp").exists());
        assert!(interrupted(&e.backups).is_empty());
        assert!(e.plan().changed.is_empty());
        for (n, state) in [(0, "old"), (5, "new")] {
            let e = env();
            e.crash(n);
            assert_eq!(interrupted(&e.backups)[0].state, state);
            fs::rename(&e.target, e.target.with_extension("gone")).unwrap();
            assert_eq!(interrupted(&e.backups)[0].state, "unreachable");
            assert!(reset(Path::new(&interrupted(&e.backups)[0].backup_dir), &ctx).is_err());
            assert_eq!(interrupted(&e.backups).len(), 1, "still offered");
        }
    }
}
