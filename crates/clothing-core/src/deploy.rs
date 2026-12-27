//! Safe Sync: the upload never writes inside the served resource.
//! Only the pre-start executable publishes, with FXServer stopped.
use crate::{
    fsutil,
    jobs::JobCtx,
    sync::{self, SyncAction, SyncLink},
    txn,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};
pub(crate) type Tree = BTreeMap<String, String>;
pub(crate) type R<T> = Result<T, String>;
fn err(e: impl ToString) -> String {
    e.to_string()
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Plan {
    resource: String,
    before: Tree,
    after: Tree,
}
#[derive(Serialize, Deserialize, Debug)]
pub struct Report {
    pub digest: String,
    pub added: Vec<String>,
    pub replaced: Vec<String>,
    pub removed: Vec<String>,
    pub phase: String,
    pub hardlinks: Option<bool>,
    pub history: Vec<String>,
}
fn diff<'a>(a: &'a Tree, b: &'a Tree) -> impl Iterator<Item = &'a String> {
    a.keys()
        .filter(|k| a.get(*k) != b.get(*k))
        .chain(b.keys().filter(|k| !a.contains_key(*k)))
}
fn digest(p: &Plan) -> String {
    txn::hash_bytes(&serde_json::to_vec(p).unwrap())
}
fn checked(p: &Path) -> R<()> {
    let m = fs::symlink_metadata(p).map_err(err)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(format!("Reparse point: {}", p.display()));
        }
    }
    if m.is_symlink() || !(m.is_dir() || m.is_file()) {
        return Err(format!("Link: {}", p.display()));
    }
    Ok(())
}
pub(crate) fn tree(root: &Path, ctx: &JobCtx) -> R<Tree> {
    checked(root)?;
    let mut out = Tree::new();
    let mut names = std::collections::HashSet::new();
    for e in walkdir::WalkDir::new(root).follow_links(false) {
        ctx.check().map_err(err)?;
        let e = e.map_err(err)?;
        let p = e.path();
        checked(p)?;
        if !e.file_type().is_file() {
            continue;
        }
        let rel = p
            .strip_prefix(root)
            .map_err(err)?
            .to_str()
            .ok_or("UTF-8")?
            .replace(std::path::MAIN_SEPARATOR, "/");
        if rel == sync::LOCK_FILE {
            return Err("Sync gesperrt".into());
        }
        if rel.split('/').any(|s| s.starts_with(".star-")) {
            return Err(format!("Temporäre Datei: {rel}"));
        }
        valid(&rel)?;
        if !names.insert(rel.to_lowercase()) {
            return Err(format!("Doppelter Pfad: {rel}"));
        }
        ctx.progress("syncPrepare", out.len() as u64, 0);
        out.insert(rel, txn::hash_file(p).map_err(err)?);
    }
    Ok(out)
}
fn valid(s: &str) -> R<()> {
    if s.split('/')
        .any(|x| x.is_empty() || x.ends_with(['.', ' ']) || x.contains(['\\', ':', '\0']))
    {
        return Err(format!("Pfad: {s}"));
    }
    Ok(())
}
fn resource(r: &Path) -> R<String> {
    r.file_name()
        .and_then(|n| n.to_str())
        .map(str::to_owned)
        .ok_or("Resource-Ordner fehlt".into())
}
fn queue(r: &Path) -> R<PathBuf> {
    let q = r.with_file_name(format!(".star-deploy-{}", resource(r)?));
    if q.try_exists().map_err(err)? {
        checked(&q)?
    }
    Ok(q)
}
fn lock(q: &Path) -> R<File> {
    fs::create_dir_all(q).map_err(err)?;
    checked(q)?;
    let path = q.join("lock");
    if path.try_exists().map_err(err)? {
        checked(&path)?
    }
    let f = File::options()
        .write(true)
        .read(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(err)?;
    f.try_lock()
        .map_err(|e| format!("Safe Sync gesperrt: {e}"))?;
    Ok(f)
}
fn probe(q: &Path) -> R<bool> {
    let t = tempfile::tempdir_in(q).map_err(err)?;
    let a = t.path().join("a");
    let b = t.path().join("b");
    fsutil::write_atomic(&a, b"old").map_err(err)?;
    let linked = fs::hard_link(&a, &b).is_ok();
    fsutil::write_atomic(&a, b"new").map_err(err)?;
    if fs::read(&a).map_err(err)? != b"new" || linked && fs::read(&b).map_err(err)? != b"old" {
        return Err("Dateiaustausch fehlgeschlagen".into());
    }
    Ok(linked)
}
#[derive(Serialize, Deserialize, Default)]
struct Journal {
    phase: String,
    id: String,
    history: Vec<String>,
    hardlinks: Option<bool>,
}
fn journal(q: &Path) -> R<Journal> {
    let f = q.join("state.json");
    if !f.try_exists().map_err(err)? {
        return Ok(Journal::default());
    }
    checked(&f)?;
    fsutil::read_json(&f).map_err(err)
}
fn save(q: &Path, j: &mut Journal, phase: &str) -> R<()> {
    j.phase = phase.into();
    j.history.insert(
        0,
        format!(
            "{} · {} · {}",
            chrono::Utc::now().format("%F %T UTC"),
            phase,
            &j.id[..8]
        ),
    );
    j.history.truncate(20);
    fsutil::write_json_atomic(&q.join("state.json"), j).map_err(err)
}
fn load(q: &Path, j: &Journal, r: &Path) -> R<Plan> {
    if j.id.len() != 64 || !j.id.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("Journal-ID".into());
    }
    let d = q.join(&j.id);
    checked(&d)?;
    let p: Plan = fsutil::read_json(&d.join("plan.json")).map_err(err)?;
    if digest(&p) != j.id || resource(r)? != p.resource {
        return Err("Journal beschädigt".into());
    }
    for k in p.before.keys().chain(p.after.keys()) {
        valid(k)?
    }
    Ok(p)
}
fn prepare(l: &SyncLink, resolve: &[String], ctx: &JobCtx) -> R<Plan> {
    let r = Path::new(&l.remote);
    let local = Path::new(&l.local);
    let a = local.canonicalize().map_err(err)?;
    let b = r.canonicalize().map_err(err)?;
    if a.starts_with(&b) || b.starts_with(&a) {
        return Err("Überlappende Ordner".into());
    }
    let st = sync::status(l, ctx).map_err(err)?;
    let before = tree(r, ctx)?;
    let after = tree(local, ctx)?;
    if !after
        .keys()
        .any(|k| matches!(k.as_str(), "fxmanifest.lua" | "__resource.lua"))
    {
        return Err("Lokales Resource-Manifest fehlt".into());
    }
    let allowed: std::collections::HashSet<_> = st
        .entries
        .iter()
        .filter(|e| {
            matches!(e.action, SyncAction::Upload | SyncAction::DeleteRemote)
                || e.action == SyncAction::Conflict && resolve.contains(&e.path)
        })
        .map(|e| e.path.replace('\\', "/"))
        .collect();
    for k in diff(&before, &after) {
        if !allowed.contains(k) {
            return Err(format!("Zuerst Pull oder Konflikt klären: {k}"));
        }
    }
    Ok(Plan {
        resource: resource(r)?,
        before,
        after,
    })
}
fn report(p: &Plan, j: Journal) -> Report {
    let mut v = Report {
        digest: digest(p),
        phase: j.phase,
        hardlinks: j.hardlinks,
        history: j.history,
        added: vec![],
        removed: vec![],
        replaced: vec![],
    };
    for k in diff(&p.before, &p.after) {
        if !p.before.contains_key(k) {
            v.added.push(k.clone())
        } else if !p.after.contains_key(k) {
            v.removed.push(k.clone())
        } else {
            v.replaced.push(k.clone())
        }
    }
    v
}
pub fn plan(l: &SyncLink, resolve: &[String], ctx: &JobCtx) -> R<Report> {
    let r = Path::new(&l.remote);
    let q = queue(r)?;
    let j = journal(&q)?;
    if matches!(j.phase.as_str(), "pending" | "applying" | "rollingBack") {
        let p = load(&q, &j, r)?;
        if j.phase == "pending" {
            verify(&q.join(&j.id), &p)?;
            if tree(r, ctx)? != p.before {
                return Err("Ziel nach Upload geändert".into());
            }
        }
        return Ok(report(&p, j));
    }
    Ok(report(&prepare(l, resolve, ctx)?, j))
}
fn copy(src: &Path, to: &Path, h: &str, replace: bool, staging: Option<&Path>) -> R<()> {
    let parent = to.parent().ok_or("Ziel")?;
    fs::create_dir_all(parent).map_err(err)?;
    let mut temp = tempfile::Builder::new()
        .prefix(".star-")
        .tempfile_in(staging.unwrap_or(parent))
        .map_err(err)?;
    io::copy(&mut File::open(src).map_err(err)?, &mut temp).map_err(err)?;
    temp.flush().map_err(err)?;
    temp.as_file().sync_all().map_err(err)?;
    let t = temp.into_temp_path();
    if txn::hash_file(&t).map_err(err)? != h {
        return Err(format!("Prüfsumme: {}", src.display()));
    }
    if replace {
        t.persist(to).map_err(err)?
    } else {
        t.persist_noclobber(to).map_err(err)?
    }
    if txn::hash_file(to).map_err(err)? != h {
        return Err("Integritätsfehler".into());
    }
    Ok(())
}
fn verify(d: &Path, p: &Plan) -> R<()> {
    for k in diff(&p.before, &p.after) {
        for h in [p.before.get(k), p.after.get(k)].into_iter().flatten() {
            let f = d.join(h);
            checked(&f)?;
            if txn::hash_file(&f).map_err(err)? != *h {
                return Err(format!("Beschädigt: {k}"));
            }
        }
    }
    Ok(())
}
pub fn stage(l: &SyncLink, resolve: &[String], expected: &str, ctx: &JobCtx) -> R<Report> {
    let r = Path::new(&l.remote);
    let q = queue(r)?;
    let _guard = lock(&q)?;
    let mut j = journal(&q)?;
    if matches!(j.phase.as_str(), "pending" | "applying" | "rollingBack") {
        return Err("Aktivierung ausstehend".into());
    }
    let p = prepare(l, resolve, ctx)?;
    if digest(&p) != expected || p.before == p.after {
        return Err("Plan veraltet oder leer".into());
    }
    j.hardlinks = Some(probe(&q)?);
    j.id = expected.into();
    let d = q.join(expected);
    fs::create_dir_all(&d).map_err(err)?;
    checked(&d)?;
    fsutil::write_json_atomic(&d.join("plan.json"), &p).map_err(err)?;
    save(&q, &mut j, "uploading")?;
    let total = diff(&p.before, &p.after).count() as u64;
    for (i, k) in diff(&p.before, &p.after).enumerate() {
        ctx.check().map_err(err)?;
        for (src, h) in [(Path::new(&l.local), p.after.get(k)), (r, p.before.get(k))] {
            if let Some(h) = h {
                let dest = d.join(h);
                if dest.try_exists().map_err(err)? {
                    checked(&dest)?
                }
                if txn::hash_file(&dest).ok().as_ref() != Some(h) {
                    copy(&src.join(k), &dest, h, true, None)?
                }
            }
        }
        ctx.progress("stage", i as u64 + 1, total);
    }
    verify(&d, &p)?;
    if tree(r, ctx)? != p.before || tree(Path::new(&l.local), ctx)? != p.after {
        return Err("Dateien während Upload geändert".into());
    }
    save(&q, &mut j, "pending")?;
    Ok(report(&p, j))
}

/// Called only from the server's stop/start boundary. Nonzero exit blocks launch.
pub fn activate(r: &Path, action: &str) -> R<String> {
    checked(r)?;
    let q = queue(r)?;
    let _guard = lock(&q)?;
    let mut j = journal(&q)?;
    let ctx = JobCtx::detached();
    if j.phase.is_empty() {
        return Ok("idle".into());
    }
    let p = load(&q, &j, r)?;
    let d = q.join(&j.id);
    if action == "cancel" && matches!(j.phase.as_str(), "pending" | "uploading") {
        save(&q, &mut j, "cancelled")?;
        return Ok(j.phase);
    }
    if action == "cancel" {
        return Err("Nur vor Beginn der Aktivierung möglich".into());
    }
    if !matches!(action, "prestart" | "rollback") {
        return Err("Unbekannte Aktion".into());
    }
    let reverse = action == "rollback" || j.phase == "rollingBack";
    if reverse && !matches!(j.phase.as_str(), "active" | "applying" | "rollingBack") {
        return Err("Kein Rollback möglich".into());
    }
    if !reverse && !matches!(j.phase.as_str(), "pending" | "applying") {
        return Ok(j.phase);
    }
    verify(&d, &p)?;
    let (from, to) = if reverse {
        (&p.after, &p.before)
    } else {
        (&p.before, &p.after)
    };
    let now = tree(r, &ctx)?;
    if matches!(j.phase.as_str(), "pending" | "active") && now != *from {
        return Err("Resource seit Freigabe geändert".into());
    }
    for k in now.keys().chain(from.keys()).chain(to.keys()) {
        if now.get(k) != from.get(k) && now.get(k) != to.get(k) {
            return Err(format!("Externe Änderung: {k}"));
        }
    }
    save(&q, &mut j, if reverse { "rollingBack" } else { "applying" })?;
    for k in diff(from, to) {
        let dest = r.join(k);
        let current = if dest.try_exists().map_err(err)? {
            checked(&dest)?;
            Some(txn::hash_file(&dest).map_err(err)?)
        } else {
            None
        };
        if current.as_ref() == to.get(k) {
            continue;
        }
        if current.as_ref() != from.get(k) {
            return Err(format!("Konflikt: {k}"));
        }
        if let Some(h) = to.get(k) {
            copy(&d.join(h), &dest, h, current.is_some(), Some(&d))?
        } else {
            fs::remove_file(dest).map_err(err)?
        }
    }
    if tree(r, &ctx)? != *to {
        return Err("Endprüfung fehlgeschlagen".into());
    }
    save(&q, &mut j, if reverse { "rolledBack" } else { "active" })?;
    Ok(j.phase)
}
pub fn probe_link(l: &SyncLink) -> R<bool> {
    let q = queue(Path::new(&l.remote))?;
    let _guard = lock(&q)?;
    probe(&q)
}
pub fn check_busy(r: &Path) -> R<Option<File>> {
    let q = queue(r)?;
    if !q.try_exists().map_err(err)? {
        return Ok(None);
    }
    let g = lock(&q)?;
    if matches!(
        journal(&q)?.phase.as_str(),
        "pending" | "applying" | "rollingBack" | "uploading"
    ) {
        return Err("Safe Sync ausstehend".into());
    }
    Ok(Some(g))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> (tempfile::TempDir, SyncLink) {
        let t = tempfile::tempdir().unwrap();
        let a = t.path().join("source");
        let b = t.path().join("resource");
        for d in [&a, &b] {
            fs::create_dir(d).unwrap();
            fs::write(d.join("fxmanifest.lua"), "original").unwrap()
        }
        fs::write(a.join("new.ydd"), "model").unwrap();
        fs::write(a.join("a.ytd"), "texture-new").unwrap();
        fs::write(b.join("a.ytd"), "old").unwrap();
        let project = t.path().join("project");
        let id = sync::add_link(&project, "test", a.to_str().unwrap(), b.to_str().unwrap())
            .unwrap()
            .id;
        let link = sync::find(&project, &id).unwrap();
        (t, link)
    }
    #[test]
    fn upload_restart_resume_and_rollback() {
        let (t, l) = setup();
        let ctx = JobCtx::detached();
        let r = Path::new(&l.remote);
        let cache = t.path().join("cache");
        let a = r.join("a.ytd");
        fs::hard_link(&a, &cache).unwrap();
        let resolve = ["a.ytd".into()];
        assert!(plan(&l, &[], &ctx).is_err());
        let p = plan(&l, &resolve, &ctx).unwrap();
        let q = queue(r).unwrap();
        let g = lock(&q).unwrap();
        assert!(stage(&l, &resolve, &p.digest, &ctx).is_err());
        drop(g);
        stage(&l, &resolve, &p.digest, &ctx).unwrap();
        assert_eq!(fs::read(&a).unwrap(), b"old");
        assert!(!r.join("new.ydd").exists());
        let mut j = journal(&q).unwrap();
        save(&q, &mut j, "applying").unwrap();
        fs::write(r.join("new.ydd"), "model").unwrap();
        activate(r, "prestart").unwrap();
        assert_eq!(fs::read(&cache).unwrap(), b"old");
        assert_eq!(fs::read(&a).unwrap(), b"texture-new");
        let cache2 = t.path().join("cache2");
        fs::hard_link(&a, &cache2).unwrap();
        activate(r, "rollback").unwrap();
        assert_eq!(fs::read(&a).unwrap(), b"old");
        assert_eq!(fs::read(cache2).unwrap(), b"texture-new");
        assert!(!r.join("new.ydd").exists());
    }
    #[test]
    fn corruption_or_external_changes_block_activation() {
        let (_t, l) = setup();
        let ctx = JobCtx::detached();
        let r = Path::new(&l.remote);
        let resolve = ["a.ytd".into()];
        let p = plan(&l, &resolve, &ctx).unwrap();
        fs::write(r.join("a.ytd"), "xyz").unwrap();
        assert!(stage(&l, &resolve, &p.digest, &ctx).is_err());
        fs::write(r.join("a.ytd"), "old").unwrap();
        stage(&l, &resolve, &p.digest, &ctx).unwrap();
        let blob = queue(r)
            .unwrap()
            .join(&p.digest)
            .join(txn::hash_bytes(b"model"));
        fs::write(&blob, "bad").unwrap();
        assert!(activate(r, "prestart").is_err());
        fs::write(blob, "model").unwrap();
        fs::write(r.join("b.ymt"), "edit").unwrap();
        assert!(activate(r, "prestart").is_err());
        assert_eq!(fs::read(r.join("a.ytd")).unwrap(), b"old");
    }
}
