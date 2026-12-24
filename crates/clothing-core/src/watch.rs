//! Live watching of imported source folders.
//!
//! File system events are filtered to resource files, grouped by source root
//! and debounced. Once no event has arrived for the debounce period, the
//! callback receives the roots that changed. The watcher only reports changes;
//! it never touches files itself.

use crate::error::{CoreError, Result};
use notify::{RecursiveMode, Watcher};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const RELEVANT: &[&str] = &["ydd", "ytd", "yld", "ymt", "meta", "lua", "xml"];

pub struct FolderWatcher {
    _watcher: notify::RecommendedWatcher,
    roots: Vec<PathBuf>,
}

impl FolderWatcher {
    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }
}

/// Whether a changed path matters for the index (resource files, no temp files).
pub fn is_relevant(p: &Path) -> bool {
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if name.starts_with('.') || name.ends_with(".tmp") {
        return false;
    }
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    // a removed or renamed folder has no extension: re-import its root too
    RELEVANT.contains(&ext.as_str()) || ext.is_empty()
}

/// A watched folder as the user chose it and as the OS reports it. macOS
/// (FSEvents) reports resolved paths, e.g. `/private/var/…` for `/var/…`.
struct Root {
    given: PathBuf,
    resolved: PathBuf,
}

fn root_of<'a>(roots: &'a [Root], p: &Path) -> Option<&'a PathBuf> {
    roots
        .iter()
        .filter(|r| p.starts_with(&r.given) || p.starts_with(&r.resolved))
        .max_by_key(|r| r.given.as_os_str().len())
        .map(|r| &r.given)
}

/// Watch `roots` recursively. `on_change` runs on a background thread with the
/// roots that changed, at most once per `debounce` of quiet time.
/// Dropping the returned watcher stops watching and ends the thread.
pub fn watch<F>(roots: Vec<PathBuf>, debounce: Duration, on_change: F) -> Result<FolderWatcher>
where
    F: Fn(Vec<PathBuf>) + Send + 'static,
{
    let (tx, rx) = mpsc::channel::<PathBuf>();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(ev) = res {
            if matches!(ev.kind, notify::EventKind::Access(_)) {
                return;
            }
            for p in ev.paths {
                if is_relevant(&p) {
                    let _ = tx.send(p);
                }
            }
        }
    })
    .map_err(|e| CoreError::Invalid(format!("Ordnerüberwachung: {e}")))?;
    let mut watched = Vec::new();
    for r in &roots {
        match watcher.watch(r, RecursiveMode::Recursive) {
            Ok(()) => watched.push(r.clone()),
            Err(e) => tracing::warn!(root = %r.display(), %e, "cannot watch folder"),
        }
    }
    if watched.is_empty() {
        return Err(CoreError::Invalid(
            "Keiner der Quellordner kann überwacht werden".into(),
        ));
    }
    let thread_roots: Vec<Root> = watched
        .iter()
        .map(|r| Root {
            given: r.clone(),
            resolved: r.canonicalize().unwrap_or_else(|_| r.clone()),
        })
        .collect();
    std::thread::Builder::new()
        .name("folder-watch".into())
        .spawn(move || {
            let mut pending: BTreeSet<PathBuf> = BTreeSet::new();
            let mut last = Instant::now();
            loop {
                match rx.recv_timeout(Duration::from_millis(250)) {
                    Ok(p) => {
                        if let Some(r) = root_of(&thread_roots, &p) {
                            pending.insert(r.clone());
                            last = Instant::now();
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
                if !pending.is_empty() && last.elapsed() >= debounce {
                    on_change(std::mem::take(&mut pending).into_iter().collect());
                }
            }
        })
        .map_err(|e| CoreError::Invalid(e.to_string()))?;
    Ok(FolderWatcher {
        _watcher: watcher,
        roots: watched,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn relevance() {
        assert!(is_relevant(Path::new("a/stream/x^jbib_000_u.ydd")));
        assert!(is_relevant(Path::new("a/fxmanifest.lua")));
        assert!(!is_relevant(Path::new("a/.x.ytd.123.tmp")));
        assert!(!is_relevant(Path::new("a/notes.txt")));
    }

    #[test]
    fn debounced_changes_are_reported_per_root() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        std::fs::create_dir_all(a.join("stream")).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let seen: Arc<Mutex<Vec<Vec<PathBuf>>>> = Arc::default();
        let s = seen.clone();
        let w = watch(
            vec![a.clone(), b.clone()],
            Duration::from_millis(300),
            move |r| s.lock().unwrap().push(r),
        )
        .unwrap();
        assert_eq!(w.roots().len(), 2);
        for i in 0..5 {
            std::fs::write(a.join("stream").join(format!("t{i}.ytd")), b"x").unwrap();
        }
        std::fs::write(a.join("ignored.txt"), b"x").unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while seen.lock().unwrap().is_empty() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        std::thread::sleep(Duration::from_millis(600));
        let got = seen.lock().unwrap().clone();
        assert_eq!(got.len(), 1, "five writes, one callback: {got:?}");
        assert_eq!(got[0], vec![a.clone()]);
        drop(w);
    }
}
