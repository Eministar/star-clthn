//! The engine facade used by every front end (desktop UI, future MCP server, CLI).

use crate::catalog::{self, ItemDetail, ItemFilter, ItemRow, Page, SourceRow, TextureFilter, TextureRow};
use crate::error::{CoreError, Result};
use crate::import;
use crate::jobs::JobManager;
use crate::merge;
use crate::project::{BackupInfo, Project, ProjectInfo};
use crate::settings::{self, AppPaths, RecentEntry, RecentProjects, Settings};
use crate::validate::{self, IssueRow, ValidationOptions};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

pub struct Engine {
    paths: AppPaths,
    settings: RwLock<Settings>,
    recent: Mutex<RecentProjects>,
    current: RwLock<Option<Arc<Project>>>,
    pub jobs: JobManager,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentProjectDto {
    #[serde(flatten)]
    pub entry: RecentEntry,
    pub exists: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueGroup {
    pub severity: i64,
    pub code: String,
    pub count: i64,
}

impl Engine {
    pub fn new(paths: AppPaths) -> Self {
        let _ = std::fs::create_dir_all(&paths.data_dir);
        let s = settings::load(&paths.settings_file());
        let recent = crate::fsutil::read_json(&paths.recent_file()).unwrap_or_default();
        Self {
            paths,
            settings: RwLock::new(s),
            recent: Mutex::new(recent),
            current: RwLock::new(None),
            jobs: JobManager::new(),
        }
    }

    pub fn paths(&self) -> &AppPaths {
        &self.paths
    }

    // ---- settings --------------------------------------------------------

    pub fn settings(&self) -> Settings {
        self.settings.read().unwrap().clone()
    }

    pub fn update_settings(&self, s: Settings) -> Result<Settings> {
        settings::save(&self.paths.settings_file(), &s)?;
        *self.settings.write().unwrap() = s.clone();
        Ok(s)
    }

    pub fn default_projects_dir(&self) -> PathBuf {
        self.settings()
            .projects_dir
            .map(PathBuf::from)
            .unwrap_or_else(|| self.paths.default_projects_dir())
    }

    // ---- projects --------------------------------------------------------

    fn remember(&self, p: &Project) -> Result<()> {
        let mut r = self.recent.lock().unwrap();
        r.touch(&p.path_string(), &p.name());
        crate::fsutil::write_json_atomic(&self.paths.recent_file(), &*r)
    }

    pub fn recent_projects(&self) -> Vec<RecentProjectDto> {
        self.recent
            .lock()
            .unwrap()
            .entries
            .iter()
            .map(|e| RecentProjectDto {
                exists: Path::new(&e.path).join(crate::project::PROJECT_FILE).is_file(),
                entry: e.clone(),
            })
            .collect()
    }

    pub fn forget_recent(&self, path: &str) -> Result<()> {
        let mut r = self.recent.lock().unwrap();
        r.remove(path);
        crate::fsutil::write_json_atomic(&self.paths.recent_file(), &*r)
    }

    fn set_current(&self, p: Project) -> Result<ProjectInfo> {
        let s = self.settings();
        if let Err(e) = p.auto_backup_if_due(s.auto_backup_hours, s.backups_to_keep) {
            tracing::warn!(%e, "automatic backup failed");
        }
        self.remember(&p)?;
        let info = p.info()?;
        *self.current.write().unwrap() = Some(Arc::new(p));
        Ok(info)
    }

    fn ensure_idle(&self) -> Result<()> {
        if self.jobs.list().iter().any(|j| j.status == crate::jobs::JobStatus::Running) {
            return Err(CoreError::Invalid("a background task is still running".into()));
        }
        Ok(())
    }

    pub fn create_project(&self, parent: Option<&str>, name: &str) -> Result<ProjectInfo> {
        self.ensure_idle()?;
        let parent = parent.map(PathBuf::from).unwrap_or_else(|| self.default_projects_dir());
        std::fs::create_dir_all(&parent).map_err(|e| CoreError::io(&parent, e))?;
        let p = Project::create(&parent, name)?;
        self.set_current(p)
    }

    pub fn open_project(&self, path: &str) -> Result<ProjectInfo> {
        self.ensure_idle()?;
        let p = Project::open(Path::new(path))?;
        self.set_current(p)
    }

    pub fn close_project(&self) -> Result<()> {
        self.ensure_idle()?;
        *self.current.write().unwrap() = None;
        Ok(())
    }

    pub fn current(&self) -> Result<Arc<Project>> {
        self.current.read().unwrap().clone().ok_or(CoreError::NoProject)
    }

    pub fn project_info(&self) -> Result<Option<ProjectInfo>> {
        match self.current.read().unwrap().clone() {
            Some(p) => Ok(Some(p.info()?)),
            None => Ok(None),
        }
    }

    pub fn rename_project(&self, name: &str) -> Result<ProjectInfo> {
        let p = self.current()?;
        p.rename(name)?;
        self.remember(&p)?;
        p.info()
    }

    pub fn duplicate_project(&self, name: &str) -> Result<String> {
        let p = self.current()?;
        let target = p.duplicate(name)?;
        let dup = Project::open(&target)?;
        let mut r = self.recent.lock().unwrap();
        r.touch(&dup.path_string(), &dup.name());
        // keep the currently open project on top
        r.touch(&p.path_string(), &p.name());
        crate::fsutil::write_json_atomic(&self.paths.recent_file(), &*r)?;
        Ok(dup.path_string())
    }

    pub fn list_backups(&self) -> Result<Vec<BackupInfo>> {
        self.current()?.list_backups()
    }

    pub fn create_backup(&self) -> Result<BackupInfo> {
        self.current()?.create_backup("manual")
    }

    pub fn restore_backup(&self, file_name: &str) -> Result<ProjectInfo> {
        self.ensure_idle()?;
        let p = self.current()?;
        p.restore_backup(file_name)?;
        p.info()
    }

    // ---- jobs ------------------------------------------------------------

    pub fn start_import(&self, paths: Vec<String>) -> Result<u64> {
        if paths.is_empty() {
            return Err(CoreError::Invalid("nothing to import".into()));
        }
        if self.jobs.any_running("import") || self.jobs.any_running("validate") {
            return Err(CoreError::Invalid("an import or validation is already running".into()));
        }
        let p = self.current()?;
        let s = self.settings();
        let workers = s.effective_workers();
        let opts = ValidationOptions { max_texture_size: s.max_texture_size };
        let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        Ok(self.jobs.spawn("import", "Import", move |ctx| {
            let report = import::import_paths(&p, &inputs, workers, ctx)?;
            // Analyse immediately so the user sees problems right after import.
            let summary = validate::validate_project(&p, &opts, ctx)?;
            Ok(serde_json::json!({ "import": report, "validation": summary }))
        }))
    }

    pub fn start_validation(&self) -> Result<u64> {
        if self.jobs.any_running("import") || self.jobs.any_running("validate") {
            return Err(CoreError::Invalid("an import or validation is already running".into()));
        }
        let p = self.current()?;
        let opts = ValidationOptions { max_texture_size: self.settings().max_texture_size };
        Ok(self.jobs.spawn("validate", "Validation", move |ctx| {
            Ok(serde_json::to_value(validate::validate_project(&p, &opts, ctx)?)?)
        }))
    }

    pub fn remove_source(&self, id: i64) -> Result<()> {
        self.ensure_idle()?;
        import::remove_source(&*self.current()?, id)
    }

    // ---- queries ---------------------------------------------------------

    pub fn list_items(&self, f: &ItemFilter, offset: i64, limit: i64) -> Result<Page<ItemRow>> {
        catalog::list_items(&self.current()?.conn()?, f, offset, limit)
    }

    pub fn get_item(&self, id: i64) -> Result<ItemDetail> {
        catalog::get_item(&self.current()?.conn()?, id)
    }

    pub fn set_item_label(&self, id: i64, label: Option<&str>) -> Result<()> {
        catalog::set_item_label(&self.current()?.conn()?, id, label)
    }

    pub fn list_textures(&self, f: &TextureFilter, offset: i64, limit: i64) -> Result<Page<TextureRow>> {
        catalog::list_textures(&self.current()?.conn()?, f, offset, limit)
    }

    pub fn texture_formats(&self) -> Result<Vec<(String, i64)>> {
        catalog::texture_formats(&self.current()?.conn()?)
    }

    pub fn list_sources(&self) -> Result<Vec<SourceRow>> {
        catalog::list_sources(&self.current()?.conn()?)
    }

    pub fn list_issues(&self, severity: Option<i64>, code: Option<&str>, offset: i64, limit: i64) -> Result<Page<IssueRow>> {
        validate::list_issues(&self.current()?.conn()?, severity, code, offset, limit)
    }

    pub fn issue_groups(&self) -> Result<Vec<IssueGroup>> {
        Ok(validate::issue_groups(&self.current()?.conn()?)?
            .into_iter()
            .map(|(severity, code, count)| IssueGroup { severity, code, count })
            .collect())
    }

    pub fn file_path(&self, file_id: i64) -> Result<String> {
        Ok(catalog::get_file(&self.current()?.conn()?, file_id)?.abs_path)
    }

    // ---- merge (works on folders, no project needed) ---------------------

    pub fn merge_backup_root(&self) -> PathBuf {
        self.paths.data_dir.join("merge-backups")
    }

    pub fn plan_merge(&self, source: &str, target: &str) -> Result<merge::MergePlan> {
        merge::plan_merge(Path::new(source), Path::new(target))
    }

    /// Dry run for any merge request (selective import, new pack, options).
    pub fn plan_request(&self, request: &merge::MergeRequest, target: &str) -> Result<merge::MergePlan> {
        merge::plan_request(request, Path::new(target))
    }

    /// Clothing items in source folders, duplicates marked against `target`.
    pub fn scan_sources(&self, sources: &[String], target: Option<&str>) -> Result<merge::SourceScan> {
        let src: Vec<PathBuf> = sources.iter().map(PathBuf::from).collect();
        merge::scan_sources(&src, target.map(Path::new))
    }

    /// Write the ID mapping of a plan as `.json` or `.csv` (by extension).
    pub fn export_mapping(&self, plan: &merge::MergePlan, path: &str) -> Result<usize> {
        merge::export_mapping(plan, Path::new(path))
    }

    pub fn pack_info(&self, target: &str) -> Result<(Vec<merge::TargetCollection>, Vec<String>)> {
        merge::pack_info(Path::new(target))
    }

    pub fn plan_add_textures(
        &self,
        target: &str,
        gender: gta_formats::naming::Gender,
        kind: gta_formats::naming::SlotKind,
        slot_index: u8,
        drawable: usize,
        files: Vec<String>,
    ) -> Result<merge::MergePlan> {
        let files: Vec<PathBuf> = files.into_iter().map(PathBuf::from).collect();
        merge::plan_add_textures(Path::new(target), gender, kind, slot_index, drawable, &files)
    }

    pub fn start_merge(&self, plan: merge::MergePlan) -> Result<u64> {
        if self.jobs.any_running("merge") {
            return Err(CoreError::Invalid("a merge is already running".into()));
        }
        let root = self.merge_backup_root();
        Ok(self.jobs.spawn("merge", "Merge", move |ctx| Ok(serde_json::to_value(merge::execute_merge(&plan, &root, ctx)?)?)))
    }

    /// Generate the FiveM test resource for `pack` into `out_dir`.
    pub fn build_testkit(&self, pack: &str, out_dir: &str) -> Result<(String, usize)> {
        crate::testkit::build_testkit(Path::new(pack), Path::new(out_dir)).map(|(p, n)| (p.display().to_string(), n))
    }

    pub fn merge_history(&self) -> Vec<merge::MergeHistoryEntry> {
        merge::merge_history(&self.merge_backup_root())
    }

    pub fn undo_merge(&self, backup_dir: &str) -> Result<merge::UndoResult> {
        let p = PathBuf::from(backup_dir);
        if !p.starts_with(self.merge_backup_root()) {
            return Err(CoreError::Invalid("not a merge backup folder".into()));
        }
        merge::undo_merge(&p)
    }
}
