//! Project folders.
//!
//! ```text
//! <Project>/
//!   project.json   – manifest (id, name, format version)
//!   project.db     – SQLite index (sources, files, items, textures, issues)
//!   backups/       – SQLite snapshots (automatic + manual)
//!   cache/         – thumbnails and derived data (rebuildable)
//! ```
//!
//! Imported clothing files are *referenced*, never copied or modified.
//! Every project has its own isolated database.

use crate::db;
use crate::error::{CoreError, Result};
use crate::fsutil;
use rusqlite::{backup::Progress, Connection, MAIN_DB};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const PROJECT_FILE: &str = "project.json";
pub const DB_FILE: &str = "project.db";
pub const BACKUP_DIR: &str = "backups";
pub const CACHE_DIR: &str = "cache";
pub const FORMAT_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectManifest {
    pub format_version: u32,
    pub id: String,
    pub name: String,
    pub created_at: String,
    pub updated_at: String,
}

pub struct Project {
    pub root: PathBuf,
    manifest: Mutex<ProjectManifest>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfo {
    pub id: String,
    pub name: String,
    pub path: String,
    pub created_at: String,
    pub updated_at: String,
    pub sources: i64,
    pub files: i64,
    pub items: i64,
    pub texture_files: i64,
    pub drawable_files: i64,
    /// Issue counts per severity: critical, error, warning, optimisation, info
    pub issues: [i64; 5],
    pub indexed_bytes: i64,
    pub database_bytes: u64,
    pub last_import: Option<String>,
    pub last_validation: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub file_name: String,
    pub created_at: String,
    pub reason: String,
    pub bytes: u64,
}

impl Project {
    pub fn create(parent: &Path, name: &str) -> Result<Project> {
        let name = name.trim();
        if name.is_empty() {
            return Err(CoreError::Invalid("project name must not be empty".into()));
        }
        let root = parent.join(fsutil::sanitize_file_name(name));
        if root.join(PROJECT_FILE).exists() {
            return Err(CoreError::AlreadyExists(root.display().to_string()));
        }
        if root.exists()
            && fs::read_dir(&root)
                .map(|mut d| d.next().is_some())
                .unwrap_or(false)
        {
            return Err(CoreError::AlreadyExists(root.display().to_string()));
        }
        fs::create_dir_all(root.join(BACKUP_DIR)).map_err(|e| CoreError::io(&root, e))?;
        fs::create_dir_all(root.join(CACHE_DIR)).map_err(|e| CoreError::io(&root, e))?;
        let now = chrono::Utc::now().to_rfc3339();
        let manifest = ProjectManifest {
            format_version: FORMAT_VERSION,
            id: uuid::Uuid::new_v4().to_string(),
            name: name.to_string(),
            created_at: now.clone(),
            updated_at: now,
        };
        // Create database first so a half-created project is never "valid".
        db::open(&root.join(DB_FILE))?;
        fsutil::write_json_atomic(&root.join(PROJECT_FILE), &manifest)?;
        Ok(Project {
            root,
            manifest: Mutex::new(manifest),
        })
    }

    /// Open from a project folder or a path to `project.json`.
    pub fn open(path: &Path) -> Result<Project> {
        let root = if path.file_name().map(|n| n == PROJECT_FILE).unwrap_or(false) {
            path.parent().unwrap_or(path).to_path_buf()
        } else {
            path.to_path_buf()
        };
        let mf = root.join(PROJECT_FILE);
        if !mf.is_file() {
            return Err(CoreError::NotAProject(root.display().to_string()));
        }
        let manifest: ProjectManifest = fsutil::read_json(&mf)?;
        if manifest.format_version > FORMAT_VERSION {
            return Err(CoreError::UnsupportedVersion(manifest.format_version));
        }
        fs::create_dir_all(root.join(BACKUP_DIR)).map_err(|e| CoreError::io(&root, e))?;
        fs::create_dir_all(root.join(CACHE_DIR)).map_err(|e| CoreError::io(&root, e))?;
        db::open(&root.join(DB_FILE))?; // runs migrations
        Ok(Project {
            root,
            manifest: Mutex::new(manifest),
        })
    }

    pub fn conn(&self) -> Result<Connection> {
        db::open(&self.db_path())
    }

    pub fn db_path(&self) -> PathBuf {
        self.root.join(DB_FILE)
    }

    pub fn manifest(&self) -> ProjectManifest {
        self.manifest.lock().unwrap().clone()
    }

    pub fn name(&self) -> String {
        self.manifest.lock().unwrap().name.clone()
    }

    pub fn path_string(&self) -> String {
        self.root.display().to_string()
    }

    /// Rename the project (display name). The folder is left untouched so
    /// external references stay valid.
    pub fn rename(&self, new_name: &str) -> Result<()> {
        let new_name = new_name.trim();
        if new_name.is_empty() {
            return Err(CoreError::Invalid("project name must not be empty".into()));
        }
        let mut m = self.manifest.lock().unwrap();
        let mut updated = m.clone();
        updated.name = new_name.to_string();
        updated.updated_at = chrono::Utc::now().to_rfc3339();
        fsutil::write_json_atomic(&self.root.join(PROJECT_FILE), &updated)?;
        *m = updated;
        Ok(())
    }

    pub fn touch(&self) -> Result<()> {
        let mut m = self.manifest.lock().unwrap();
        m.updated_at = chrono::Utc::now().to_rfc3339();
        fsutil::write_json_atomic(&self.root.join(PROJECT_FILE), &*m)
    }

    /// Duplicate into a sibling folder. The database is copied with the SQLite
    /// backup API (consistent even while open); cache and backups are skipped.
    pub fn duplicate(&self, new_name: &str) -> Result<PathBuf> {
        let parent = self
            .root
            .parent()
            .ok_or_else(|| CoreError::Invalid("project has no parent folder".into()))?;
        let target = fsutil::unique_dir(parent, &fsutil::sanitize_file_name(new_name));
        fs::create_dir_all(target.join(BACKUP_DIR)).map_err(|e| CoreError::io(&target, e))?;
        fs::create_dir_all(target.join(CACHE_DIR)).map_err(|e| CoreError::io(&target, e))?;
        let conn = self.conn()?;
        conn.backup(MAIN_DB, target.join(DB_FILE), None::<fn(Progress)>)?;
        let now = chrono::Utc::now().to_rfc3339();
        let m = ProjectManifest {
            format_version: FORMAT_VERSION,
            id: uuid::Uuid::new_v4().to_string(),
            name: new_name.trim().to_string(),
            created_at: now.clone(),
            updated_at: now,
        };
        fsutil::write_json_atomic(&target.join(PROJECT_FILE), &m)?;
        Ok(target)
    }

    pub fn info(&self) -> Result<ProjectInfo> {
        let conn = self.conn()?;
        let count = |sql: &str| -> Result<i64> { Ok(conn.query_row(sql, [], |r| r.get(0))?) };
        let mut issues = [0i64; 5];
        {
            let mut st = conn.prepare("SELECT severity, COUNT(*) FROM issues GROUP BY severity")?;
            let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?;
            for row in rows {
                let (s, c) = row?;
                if (0..5).contains(&s) {
                    issues[s as usize] = c;
                }
            }
        }
        let m = self.manifest();
        Ok(ProjectInfo {
            id: m.id,
            name: m.name,
            path: self.path_string(),
            created_at: m.created_at,
            updated_at: m.updated_at,
            sources: count("SELECT COUNT(*) FROM sources")?,
            files: count("SELECT COUNT(*) FROM files")?,
            items: count("SELECT COUNT(*) FROM items")?,
            texture_files: count("SELECT COUNT(*) FROM files WHERE ext = 'ytd'")?,
            drawable_files: count("SELECT COUNT(*) FROM files WHERE ext = 'ydd'")?,
            issues,
            indexed_bytes: count("SELECT COALESCE(SUM(size), 0) FROM files")?,
            database_bytes: fs::metadata(self.db_path()).map(|m| m.len()).unwrap_or(0),
            last_import: db::get_meta(&conn, "last_import")?,
            last_validation: db::get_meta(&conn, "last_validation")?,
        })
    }

    // ---- backups -------------------------------------------------------

    pub fn backup_dir(&self) -> PathBuf {
        self.root.join(BACKUP_DIR)
    }

    pub fn create_backup(&self, reason: &str) -> Result<BackupInfo> {
        let reason: String = reason
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .take(24)
            .collect();
        let reason = if reason.is_empty() {
            "manual".to_string()
        } else {
            reason
        };
        let now = chrono::Utc::now();
        let name = format!("backup-{}-{}.db", now.format("%Y%m%d-%H%M%S%3f"), reason);
        let path = self.backup_dir().join(&name);
        fs::create_dir_all(self.backup_dir()).map_err(|e| CoreError::io(self.backup_dir(), e))?;
        self.conn()?.backup(MAIN_DB, &path, None::<fn(Progress)>)?;
        let bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        Ok(BackupInfo {
            file_name: name,
            created_at: now.to_rfc3339(),
            reason,
            bytes,
        })
    }

    pub fn list_backups(&self) -> Result<Vec<BackupInfo>> {
        let mut out = Vec::new();
        let rd = match fs::read_dir(self.backup_dir()) {
            Ok(r) => r,
            Err(_) => return Ok(out),
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let Some(core) = name
                .strip_prefix("backup-")
                .and_then(|n| n.strip_suffix(".db"))
            else {
                continue;
            };
            // core = YYYYMMDD-HHMMSSmmm-reason
            let mut parts = core.splitn(3, '-');
            let (Some(d), Some(t), reason) =
                (parts.next(), parts.next(), parts.next().unwrap_or(""))
            else {
                continue;
            };
            let created = chrono::NaiveDateTime::parse_from_str(
                &format!("{d}{}", &t[..t.len().min(6)]),
                "%Y%m%d%H%M%S",
            )
            .map(|dt| dt.and_utc().to_rfc3339())
            .unwrap_or_default();
            let bytes = e.metadata().map(|m| m.len()).unwrap_or(0);
            let reason = reason.to_string();
            out.push(BackupInfo {
                file_name: name.clone(),
                created_at: created,
                reason,
                bytes,
            });
        }
        out.sort_by(|a, b| b.file_name.cmp(&a.file_name));
        Ok(out)
    }

    /// Restore a backup. The current state is saved as a `pre-restore` backup first.
    pub fn restore_backup(&self, file_name: &str) -> Result<()> {
        if file_name.contains(['/', '\\'])
            || file_name.contains("..")
            || !file_name.ends_with(".db")
        {
            return Err(CoreError::Invalid("invalid backup name".into()));
        }
        let src = self.backup_dir().join(file_name);
        if !src.is_file() {
            return Err(CoreError::NotFound(file_name.into()));
        }
        // Make sure the backup is a readable database before touching anything.
        {
            let c = Connection::open_with_flags(&src, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            let ok: String = c.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
            if ok != "ok" {
                return Err(CoreError::Invalid(format!("backup is damaged: {ok}")));
            }
        }
        self.create_backup("pre-restore")?;
        let mut conn = self.conn()?;
        conn.restore(MAIN_DB, &src, None::<fn(Progress)>)?;
        Ok(())
    }

    pub fn prune_backups(&self, keep: usize) -> Result<()> {
        let list = self.list_backups()?;
        for b in list.iter().filter(|b| b.reason == "auto").skip(keep) {
            let _ = fs::remove_file(self.backup_dir().join(&b.file_name));
        }
        Ok(())
    }

    /// Create an automatic backup if the newest backup is older than `hours`.
    pub fn auto_backup_if_due(&self, hours: u32, keep: usize) -> Result<Option<BackupInfo>> {
        if hours == 0 {
            return Ok(None);
        }
        let newest = self.list_backups()?.into_iter().next();
        let due = match newest
            .and_then(|b| chrono::DateTime::parse_from_rfc3339(&b.created_at).ok())
        {
            Some(t) => {
                chrono::Utc::now().signed_duration_since(t) > chrono::Duration::hours(hours as i64)
            }
            None => true,
        };
        if !due {
            return Ok(None);
        }
        let b = self.create_backup("auto")?;
        self.prune_backups(keep)?;
        Ok(Some(b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_open_rename_duplicate() {
        let d = tempfile::tempdir().unwrap();
        let p = Project::create(d.path(), "My Pack").unwrap();
        assert!(p.root.join(PROJECT_FILE).is_file());
        assert!(Project::create(d.path(), "My Pack").is_err());
        p.rename("Renamed").unwrap();
        let o = Project::open(&p.root).unwrap();
        assert_eq!(o.name(), "Renamed");
        let dup = p.duplicate("Copy").unwrap();
        let c = Project::open(&dup).unwrap();
        assert_eq!(c.name(), "Copy");
        assert_ne!(c.manifest().id, o.manifest().id);
        assert!(Project::open(d.path()).is_err());
    }

    #[test]
    fn backup_and_restore() {
        let d = tempfile::tempdir().unwrap();
        let p = Project::create(d.path(), "B").unwrap();
        db::set_meta(&p.conn().unwrap(), "x", "1").unwrap();
        let b = p.create_backup("manual").unwrap();
        db::set_meta(&p.conn().unwrap(), "x", "2").unwrap();
        p.restore_backup(&b.file_name).unwrap();
        assert_eq!(
            db::get_meta(&p.conn().unwrap(), "x").unwrap().as_deref(),
            Some("1")
        );
        let list = p.list_backups().unwrap();
        assert_eq!(list.len(), 2);
        assert!(list.iter().any(|b| b.reason == "pre-restore"));
        assert!(p.restore_backup("..\\evil.db").is_err());
    }
}
