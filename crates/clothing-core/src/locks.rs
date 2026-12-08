//! Cross-process write locks.
//!
//! The desktop app and a headless MCP server may run at the same time on the
//! same data folder. Every job that writes project data or pack files takes an
//! exclusive OS file lock for its key (project, pack folder). A second process
//! that tries the same key gets a clear error instead of interleaving writes.
//! OS locks are released automatically when a process ends (also on crash).

use crate::error::{CoreError, Result};
use std::fs::File;
use std::path::{Path, PathBuf};

pub struct LockGuard {
    _file: File,
    pub path: PathBuf,
}

fn lock_path(data_dir: &Path, key: &str) -> PathBuf {
    let k = crate::txn::key(key);
    let h = blake3::hash(k.as_bytes()).to_hex();
    data_dir.join("locks").join(format!("{}.lock", &h[..24]))
}

/// Try to take the exclusive lock for `key`. Fails immediately if another
/// process (or another handle in this process) holds it.
pub fn try_lock(data_dir: &Path, key: &str, what: &str) -> Result<LockGuard> {
    let p = lock_path(data_dir, key);
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| CoreError::io(d, e))?;
    }
    let f = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&p)
        .map_err(|e| CoreError::io(&p, e))?;
    match f.try_lock() {
        Ok(()) => {
            use std::io::Write;
            let mut g = &f;
            let _ = f.set_len(0);
            let _ = writeln!(g, "pid={} key={key}", std::process::id());
            Ok(LockGuard { _file: f, path: p })
        }
        Err(std::fs::TryLockError::WouldBlock) => Err(CoreError::Invalid(format!(
            "{what} wird gerade von einer anderen Instanz bearbeitet (Desktop-App oder MCP-Server). Bitte warten, bis diese Aufgabe fertig ist."
        ))),
        Err(std::fs::TryLockError::Error(e)) => Err(CoreError::io(&p, e)),
    }
}

/// Whether `key` is currently locked by someone.
pub fn is_locked(data_dir: &Path, key: &str) -> bool {
    let p = lock_path(data_dir, key);
    let Ok(f) = std::fs::OpenOptions::new().read(true).write(true).open(&p) else {
        return false;
    };
    match f.try_lock() {
        Ok(()) => {
            let _ = f.unlock();
            false
        }
        Err(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exclusive_until_dropped() {
        let d = tempfile::tempdir().unwrap();
        let g = try_lock(d.path(), "C:\\Pack", "Pack").unwrap();
        assert!(
            try_lock(d.path(), "c:/pack", "Pack").is_err(),
            "same key, other case/separator"
        );
        assert!(is_locked(d.path(), "C:\\Pack"));
        assert!(try_lock(d.path(), "C:\\Other", "x").is_ok());
        drop(g);
        assert!(!is_locked(d.path(), "C:\\Pack"));
        assert!(try_lock(d.path(), "C:\\Pack", "Pack").is_ok());
    }
}
