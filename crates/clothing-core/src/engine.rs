//! The engine facade used by every front end (desktop UI, future MCP server, CLI).

use crate::catalog::{
    self, ItemDetail, ItemFilter, ItemRow, Page, SourceRow, TextureFilter, TextureRow,
};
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
    studio: Mutex<Option<crate::texstudio::Studio>>,
    pub(crate) thumbnail_job: Mutex<bool>,
    pub(crate) thumbnail_db: Mutex<Option<rusqlite::Connection>>,
    pub(crate) preview_models: crate::preview::ModelCache,
    watcher: Mutex<Option<crate::watch::FolderWatcher>>,
    pub jobs: JobManager,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchStatus {
    pub enabled: bool,
    pub active: bool,
    pub folders: usize,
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
            studio: Mutex::new(None),
            thumbnail_db: Mutex::new(None),
            thumbnail_job: Mutex::new(false),
            preview_models: Default::default(),
            watcher: Mutex::new(None),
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
                exists: Path::new(&e.path)
                    .join(crate::project::PROJECT_FILE)
                    .is_file(),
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
        *self.watcher.lock().unwrap() = None;
        *self.current.write().unwrap() = Some(Arc::new(p));
        Ok(info)
    }

    fn ensure_idle(&self) -> Result<()> {
        if self
            .jobs
            .list()
            .iter()
            .any(|j| j.status == crate::jobs::JobStatus::Running)
        {
            return Err(CoreError::Invalid(
                "a background task is still running".into(),
            ));
        }
        Ok(())
    }

    pub fn create_project(&self, parent: Option<&str>, name: &str) -> Result<ProjectInfo> {
        self.ensure_idle()?;
        let parent = parent
            .map(PathBuf::from)
            .unwrap_or_else(|| self.default_projects_dir());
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
        *self.watcher.lock().unwrap() = None;
        *self.current.write().unwrap() = None;
        Ok(())
    }

    pub fn current(&self) -> Result<Arc<Project>> {
        self.current
            .read()
            .unwrap()
            .clone()
            .ok_or(CoreError::NoProject)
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
        self.ensure_no_index_job()?;
        let p = self.current()?;
        let s = self.settings();
        let workers = s.effective_workers();
        let opts = ValidationOptions {
            max_texture_size: s.max_texture_size,
        };
        let inputs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        let dd = self.paths.data_dir.clone();
        Ok(self.jobs.spawn("import", "Import", move |ctx| {
            let _lock = crate::locks::try_lock(&dd, &project_key(&p), "Das Projekt")?;
            let (inputs, dirs) = crate::packs::inputs(&inputs,&dd,ctx)?;
            // Indexing can commit one source at a time. Never delete an already linked copy.
            for dir in dirs { let _ = dir.keep(); }
            let report = import::import_paths(&p, &inputs, workers, ctx)?;
            // Analyse immediately so the user sees problems right after import.
            let summary = validate::validate_project(&p, &opts, ctx)?;
            Ok(serde_json::json!({ "import": report, "validation": summary }))
        }))
    }

    pub fn start_validation(&self) -> Result<u64> {
        self.ensure_no_index_job()?;
        let p = self.current()?;
        let opts = ValidationOptions {
            max_texture_size: self.settings().max_texture_size,
        };
        let dd = self.paths.data_dir.clone();
        Ok(self.jobs.spawn("validate", "Validation", move |ctx| {
            let _lock = crate::locks::try_lock(&dd, &project_key(&p), "Das Projekt")?;
            Ok(serde_json::to_value(validate::validate_project(
                &p, &opts, ctx,
            )?)?)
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

    pub fn list_textures(
        &self,
        f: &TextureFilter,
        offset: i64,
        limit: i64,
    ) -> Result<Page<TextureRow>> {
        catalog::list_textures(&self.current()?.conn()?, f, offset, limit)
    }

    pub fn texture_formats(&self) -> Result<Vec<(String, i64)>> {
        catalog::texture_formats(&self.current()?.conn()?)
    }

    pub fn list_sources(&self) -> Result<Vec<SourceRow>> {
        catalog::list_sources(&self.current()?.conn()?)
    }

    pub fn list_issues(
        &self,
        severity: Option<i64>,
        code: Option<&str>,
        offset: i64,
        limit: i64,
    ) -> Result<Page<IssueRow>> {
        validate::list_issues(&self.current()?.conn()?, severity, code, offset, limit)
    }

    pub fn issue_groups(&self) -> Result<Vec<IssueGroup>> {
        Ok(validate::issue_groups(&self.current()?.conn()?)?
            .into_iter()
            .map(|(severity, code, count)| IssueGroup {
                severity,
                code,
                count,
            })
            .collect())
    }

    pub fn file_path(&self, file_id: i64) -> Result<String> {
        Ok(catalog::get_file(&self.current()?.conn()?, file_id)?.abs_path)
    }

    // ---- texture studio (works on single .ytd files) ---------------------

    pub fn texture_backup_root(&self) -> PathBuf {
        self.paths.data_dir.join("texture-backups")
    }

    fn with_studio<T>(
        &self,
        f: impl FnOnce(&mut crate::texstudio::Studio) -> Result<T>,
    ) -> Result<T> {
        let mut g = self.studio.lock().unwrap();
        let s = g
            .as_mut()
            .ok_or_else(|| CoreError::Invalid("keine YTD geöffnet".into()))?;
        f(s)
    }

    pub fn studio_open(&self, path: Option<&str>) -> Result<crate::texstudio::StudioInfo> {
        let s = match path {
            Some(p) => crate::texstudio::Studio::open(Path::new(p))?,
            None => crate::texstudio::Studio::new_empty(),
        };
        let info = s.info();
        *self.studio.lock().unwrap() = Some(s);
        Ok(info)
    }

    pub fn studio_close(&self) {
        *self.studio.lock().unwrap() = None;
    }

    pub fn studio_info(&self) -> Result<Option<crate::texstudio::StudioInfo>> {
        Ok(self.studio.lock().unwrap().as_ref().map(|s| s.info()))
    }

    /// `data:image/png;base64,...` preview of one texture.
    pub fn studio_preview(&self, index: usize, max_edge: u32) -> Result<String> {
        use base64::Engine as _;
        let png = self.with_studio(|s| s.preview_png(index, max_edge))?;
        Ok(format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png)
        ))
    }

    pub fn studio_add(
        &self,
        files: &[String],
        opts: &texture_tools::EncodeOptions,
    ) -> Result<Vec<texture_tools::EncodeReport>> {
        let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
        self.with_studio(|s| s.add_images(&files, opts))
    }

    pub fn studio_composite(&self,index:usize,name:&str,original:&str,png:&[u8],opts:&texture_tools::EncodeOptions)->Result<texture_tools::EncodeReport>{
        self.with_studio(|s|s.composite(index,name,original,png,opts))
    }

    pub fn studio_replace(
        &self,
        index: usize,
        file: &str,
        opts: &texture_tools::EncodeOptions,
    ) -> Result<texture_tools::EncodeReport> {
        self.with_studio(|s| s.replace(index, Path::new(file), opts))
    }

    pub fn studio_recompress(
        &self,
        indices: &[usize],
        opts: &texture_tools::EncodeOptions,
    ) -> Result<Vec<(usize, texture_tools::EncodeReport)>> {
        self.with_studio(|s| s.recompress(indices, opts))
    }

    pub fn studio_rename(&self, index: usize, name: &str) -> Result<()> {
        self.with_studio(|s| s.rename(index, name))
    }

    pub fn studio_remove(&self, index: usize) -> Result<()> {
        self.with_studio(|s| s.remove(index))
    }

    pub fn studio_undo(&self) -> Result<bool> {
        self.with_studio(|s| Ok(s.undo()))
    }

    pub fn studio_export(&self, index: usize, path: &str) -> Result<()> {
        // the save dialog already asked before replacing an existing file
        self.with_studio(|s| s.export(index, Path::new(path), true))
    }

    pub fn studio_save(&self, path: Option<&str>) -> Result<crate::texstudio::SaveResult> {
        let root = self.texture_backup_root();
        self.with_studio(|s| s.save(path.map(Path::new), &root))
    }

    /// Batch: images -> one .ytd each in `out_dir` (job kind "convert").
    pub fn start_convert(
        &self,
        files: Vec<String>,
        out_dir: String,
        opts: texture_tools::EncodeOptions,
    ) -> Result<u64> {
        let files: Vec<PathBuf> = files.into_iter().map(PathBuf::from).collect();
        Ok(self.jobs.spawn("convert", "Konvertieren", move |ctx| {
            Ok(serde_json::to_value(crate::texstudio::convert_images(
                &files,
                Path::new(&out_dir),
                &opts,
                ctx,
            )?)?)
        }))
    }

    /// New private staging folder path. Removes staging folders older than 7 days.
    fn staging_dir(&self) -> PathBuf {
        let staging = self.paths.data_dir.join("staging");
        if let Ok(rd) = std::fs::read_dir(&staging) {
            for e in rd.flatten() {
                let old = e
                    .metadata()
                    .and_then(|m| m.modified())
                    .map(|t| {
                        t.elapsed()
                            .map(|d| d.as_secs() > 7 * 86400)
                            .unwrap_or(false)
                    })
                    .unwrap_or(false);
                if old {
                    let _ = std::fs::remove_dir_all(e.path());
                }
            }
        }
        staging.join(uuid::Uuid::new_v4().simple().to_string())
    }

    /// Data URLs of the variants [`Self::stage_generated`] would write.
    pub fn preview_generated(
        &self,
        files: &[PathBuf],
        recipe: &crate::texstudio::generate::Recipe,
    ) -> Result<Vec<String>> {
        use base64::Engine as _;
        let b64 = base64::engine::general_purpose::STANDARD;
        Ok(crate::texstudio::generate::preview(files, recipe)?
            .iter()
            .map(|png| format!("data:image/png;base64,{}", b64.encode(png)))
            .collect())
    }

    /// Generated variants as `.ytd` files in the staging folder.
    pub fn stage_generated(
        &self,
        files: &[PathBuf],
        recipe: &crate::texstudio::generate::Recipe,
    ) -> Result<Vec<crate::texstudio::generate::Generated>> {
        crate::texstudio::generate::generate(files, recipe, &self.staging_dir())
    }

    /// Turns a finished design into a `.ytd` in the staging folder, ready to
    /// be added as a new colour. Nothing in the pack changes.
    pub fn stage_design(
        &self,
        name: &str,
        png: &[u8],
        opts: &texture_tools::EncodeOptions,
    ) -> Result<String> {
        if name.is_empty()
            || !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        {
            return Err(CoreError::Invalid(format!("Texture name: {name}")));
        }
        let dir = self.staging_dir();
        std::fs::create_dir_all(&dir).map_err(|e| CoreError::io(&dir, e))?;
        let file = dir.join(format!("{name}.png"));
        crate::fsutil::write_atomic(&file, png)?;
        let mut staged = self.stage_textures(&[file.to_string_lossy().into_owned()], opts)?;
        Ok(staged.remove(0))
    }

    /// Convert images into `.ytd` files in a private staging folder (for the
    /// Resource Builder). `.ytd` inputs are passed through unchanged.
    pub fn stage_textures(
        &self,
        files: &[String],
        opts: &texture_tools::EncodeOptions,
    ) -> Result<Vec<String>> {
        let dir = self.staging_dir();
        let mut out = Vec::new();
        let mut images = Vec::new();
        for f in files {
            if f.to_ascii_lowercase().ends_with(".ytd") {
                out.push((f.clone(), f.clone()));
            } else {
                images.push(PathBuf::from(f));
            }
        }
        if !images.is_empty() {
            let res = crate::texstudio::convert_images(
                &images,
                &dir,
                opts,
                &crate::jobs::JobCtx::detached(),
            )?;
            for r in res {
                match (r.output, r.error) {
                    (Some(o), _) => out.push((r.source, o)),
                    (None, e) => {
                        return Err(CoreError::Invalid(format!(
                            "{}: {}",
                            r.source,
                            e.unwrap_or_default()
                        )))
                    }
                }
            }
        }
        // keep the user's order
        Ok(files
            .iter()
            .filter_map(|f| out.iter().find(|(s, _)| s == f).map(|(_, o)| o.clone()))
            .collect())
    }

    // ---- live folder watching --------------------------------------------

    pub fn watch_status(&self) -> WatchStatus {
        let w = self.watcher.lock().unwrap();
        WatchStatus {
            enabled: self.settings().watch_sources,
            active: w.is_some(),
            folders: w.as_ref().map_or(0, |w| w.roots().len()),
        }
    }

    /// (Re)start watching the sources of the current project if enabled in the
    /// settings, otherwise stop. Changes trigger an incremental import plus
    /// analysis, delayed while another import, analysis or fix is running.
    pub fn refresh_watch(self: &Arc<Self>) -> WatchStatus {
        *self.watcher.lock().unwrap() = None;
        if !self.settings().watch_sources {
            return self.watch_status();
        }
        let roots: Vec<PathBuf> = match self
            .current()
            .and_then(|p| catalog::list_sources(&p.conn()?))
        {
            Ok(s) => s
                .into_iter()
                .map(|s| PathBuf::from(s.root_path))
                .filter(|p| p.is_dir())
                .collect(),
            Err(_) => return self.watch_status(),
        };
        if roots.is_empty() {
            return self.watch_status();
        }
        let weak = Arc::downgrade(self);
        let project_id = self.current().map(|p| p.manifest().id).ok();
        let on_change = move |changed: Vec<PathBuf>| {
            // wait up to 10 minutes for running jobs to finish
            for _ in 0..600 {
                let Some(e) = weak.upgrade() else { return };
                if e.current().map(|p| p.manifest().id).ok() != project_id
                    || e.watcher.lock().unwrap().is_none()
                {
                    return;
                }
                let busy = e.ensure_no_index_job().is_err() || e.jobs.any_running("merge");
                if !busy {
                    let paths = changed.iter().map(|p| p.display().to_string()).collect();
                    if let Err(err) = e.start_import(paths) {
                        tracing::warn!(%err, "watch: re-import failed to start");
                    }
                    return;
                }
                drop(e);
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
        };
        match crate::watch::watch(roots, std::time::Duration::from_millis(1500), on_change) {
            Ok(w) => *self.watcher.lock().unwrap() = Some(w),
            Err(e) => tracing::warn!(%e, "folder watching not started"),
        }
        self.watch_status()
    }

    // ---- reports ---------------------------------------------------------

    /// Write a build report of the current project (.json, .csv or .html).
    pub fn export_report(&self, path: &str) -> Result<()> {
        let r = crate::report::build_report(&*self.current()?)?;
        crate::report::write_report(&r, Path::new(path))
    }

    // ---- automatic fixes -------------------------------------------------

    pub fn fix_backup_root(&self) -> PathBuf {
        self.paths.data_dir.join("fix-backups")
    }

    /// Preview of the automatic fixes for the current project. Changes nothing.
    pub fn plan_fixes(&self, level: crate::fixes::FixLevel) -> Result<crate::fixes::FixPlan> {
        let p = self.current()?;
        crate::fixes::plan_fixes(&p.conn()?, level, self.settings().max_texture_size)
    }

    fn ensure_no_index_job(&self) -> Result<()> {
        if ["import", "validate", "fix", "variants", "change"]
            .iter()
            .any(|k| self.jobs.any_running(k))
        {
            return Err(CoreError::Invalid(
                "an import, validation or fix is already running".into(),
            ));
        }
        Ok(())
    }

    /// Execute a fix plan, then re-import the touched sources and validate again.
    pub fn start_fixes(&self, plan: crate::fixes::FixPlan) -> Result<u64> {
        self.ensure_no_index_job()?;
        let p = self.current()?;
        let s = self.settings();
        let (workers, opts) = (
            s.effective_workers(),
            ValidationOptions {
                max_texture_size: s.max_texture_size,
            },
        );
        let root = self.fix_backup_root();
        let dd = self.paths.data_dir.clone();
        Ok(self.jobs.spawn("fix", "Korrekturen", move |ctx| {
            let _lock = crate::locks::try_lock(&dd, &project_key(&p), "Das Projekt")?;
            let fresh = crate::fixes::plan_fixes(&p.conn()?, plan.level, opts.max_texture_size)?;
            if serde_json::to_value(&fresh)? != serde_json::to_value(&plan)? {
                return Err(CoreError::Invalid("Vorschau veraltet. Bitte erneut erstellen.".into()));
            }
            let result = crate::fixes::execute_fixes(&fresh, &root, ctx)?;
            let roots: Vec<PathBuf> = result.source_roots.iter().map(PathBuf::from).collect();
            let summary = if roots.is_empty() {
                None
            } else {
                let inner = crate::jobs::JobCtx::detached();
                import::import_paths(&p, &roots, workers, &inner)?;
                Some(validate::validate_project(&p, &opts, &inner)?)
            };
            Ok(serde_json::json!({ "fix": result, "validation": summary }))
        }))
    }

    pub fn fix_history(&self) -> Vec<crate::fixes::FixHistoryEntry> {
        crate::fixes::fix_history(&self.fix_backup_root())
    }

    /// Undo one fix run (as a job: restore, re-import, validate).
    pub fn start_undo_fixes(&self, backup_dir: &str) -> Result<u64> {
        self.ensure_no_index_job()?;
        let dir = PathBuf::from(backup_dir);
        if !dir.starts_with(self.fix_backup_root()) {
            return Err(CoreError::Invalid("not a fix backup folder".into()));
        }
        let p = self.current()?;
        let roots: Vec<String> = catalog::list_sources(&p.conn()?)?
            .into_iter()
            .map(|s| s.root_path)
            .collect();
        let s = self.settings();
        let (workers, opts) = (
            s.effective_workers(),
            ValidationOptions {
                max_texture_size: s.max_texture_size,
            },
        );
        let dd = self.paths.data_dir.clone();
        Ok(self
            .jobs
            .spawn("fix", "Korrekturen rückgängig", move |_ctx| {
                let _lock = crate::locks::try_lock(&dd, &project_key(&p), "Das Projekt")?;
                let undo = crate::fixes::undo_fixes(&dir, &roots)?;
                let inner = crate::jobs::JobCtx::detached();
                let touched: Vec<PathBuf> = undo.source_roots.iter().map(PathBuf::from).collect();
                if !touched.is_empty() {
                    import::import_paths(&p, &touched, workers, &inner)?;
                    validate::validate_project(&p, &opts, &inner)?;
                }
                Ok(serde_json::json!({ "undo": undo }))
            }))
    }

    // ---- transactional changes (variants, explorer, splitting) -----------

    pub fn change_backup_root(&self) -> PathBuf {
        self.paths.data_dir.join("changes")
    }

    /// Changes that can still be undone, newest first.
    pub fn change_history(&self, kind: Option<&str>) -> Vec<crate::txn::TxnHistoryEntry> {
        crate::txn::history(&self.change_backup_root(), kind)
    }

    /// Run a transactional change as job `kind`, then re-import and validate
    /// the affected project sources. `after` runs on success (e.g. labels).
    fn spawn_change<F, A>(
        &self,
        kind: &'static str,
        title: &str,
        lock_keys: Vec<String>,
        run: F,
        after: A,
    ) -> Result<u64>
    where
        F: FnOnce(&Path, &crate::jobs::JobCtx) -> Result<crate::txn::TxnResult> + Send + 'static,
        A: FnOnce(Option<&Project>, &crate::txn::TxnResult) + Send + 'static,
    {
        self.ensure_no_index_job()?;
        let root = self.change_backup_root();
        let project = self.current().ok();
        let s = self.settings();
        let (workers, opts) = (
            s.effective_workers(),
            ValidationOptions {
                max_texture_size: s.max_texture_size,
            },
        );
        let sources: Vec<String> = project
            .as_ref()
            .and_then(|p| p.conn().ok())
            .and_then(|c| catalog::list_sources(&c).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|s| s.root_path)
            .collect();
        let dd = self.paths.data_dir.clone();
        Ok(self.jobs.spawn(kind, title, move |ctx| {
            let _locks = lock_all(&dd, project.as_deref(), &lock_keys)?;
            let result = run(&root, ctx)?;
            after(project.as_deref(), &result);
            let mut validation = None;
            if let Some(p) = &project {
                let touched: Vec<PathBuf> = sources
                    .iter()
                    .map(PathBuf::from)
                    .filter(|sp| {
                        result
                            .roots
                            .iter()
                            .any(|r| Path::new(r).starts_with(sp) || sp.starts_with(r))
                    })
                    .collect();
                if !touched.is_empty() {
                    let inner = crate::jobs::JobCtx::detached();
                    import::import_paths(p, &touched, workers, &inner)?;
                    validation = Some(validate::validate_project(p, &opts, &inner)?);
                }
            }
            Ok(serde_json::json!({ "change": result, "validation": validation }))
        }))
    }

    /// Undo a transactional change (as a job: restore, re-import, validate).
    pub fn start_undo_change(&self, backup_dir: &str) -> Result<u64> {
        let dir = PathBuf::from(backup_dir);
        if !dir.starts_with(self.change_backup_root()) {
            return Err(CoreError::Invalid("not a change backup folder".into()));
        }
        let m = crate::txn::read_manifest(&dir)?;
        self.ensure_no_index_job()?;
        let project = self.current().ok();
        let s = self.settings();
        let (workers, opts) = (
            s.effective_workers(),
            ValidationOptions {
                max_texture_size: s.max_texture_size,
            },
        );
        let sources: Vec<String> = project
            .as_ref()
            .and_then(|p| p.conn().ok())
            .and_then(|c| catalog::list_sources(&c).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|s| s.root_path)
            .collect();
        let dd = self.paths.data_dir.clone();
        let lock_keys = m.roots.clone();
        Ok(self
            .jobs
            .spawn("change", "Änderung rückgängig", move |_ctx| {
                let _locks = lock_all(&dd, project.as_deref(), &lock_keys)?;
                let undo = crate::txn::undo(&dir)?;
                if let Some(sync) = m.extra.get("sync") {
                    // the files no longer match the recorded sync state: let the
                    // next comparison show them as conflicts instead of guessing
                    if let (Some(root), Some(id), Some(files)) = (
                        sync["projectRoot"].as_str(),
                        sync["linkId"].as_str(),
                        serde_json::from_value::<Vec<String>>(sync["files"].clone()).ok(),
                    ) {
                        let _ = crate::sync::forget(Path::new(root), id, &files);
                    }
                }
                if let (Some(p), Some(before)) = (&project, m.extra.get("labelsBefore")) {
                    if let (Ok(t), Ok(labels)) = (
                        serde_json::from_value::<crate::variants::VariantTarget>(
                            m.extra["target"].clone(),
                        ),
                        serde_json::from_value::<Vec<Option<String>>>(before.clone()),
                    ) {
                        let _ = write_labels(p, &t, &labels);
                    }
                }
                if let Some(p) = &project {
                    let touched: Vec<PathBuf> = sources
                        .iter()
                        .map(PathBuf::from)
                        .filter(|sp| {
                            undo.roots
                                .iter()
                                .any(|r| Path::new(r).starts_with(sp) || sp.starts_with(r))
                        })
                        .collect();
                    if !touched.is_empty() {
                        let inner = crate::jobs::JobCtx::detached();
                        import::import_paths(p, &touched, workers, &inner)?;
                        validate::validate_project(p, &opts, &inner)?;
                    }
                }
                Ok(serde_json::json!({ "undo": undo }))
            }))
    }

    // ---- network drive sync ----------------------------------------------

    pub fn sync_links(&self) -> Result<Vec<crate::sync::SyncLinkInfo>> {
        let p = self.current()?;
        Ok(crate::sync::load(&p.root)?
            .links
            .iter()
            .map(crate::sync::SyncLinkInfo::from)
            .collect())
    }

    pub fn sync_add_link(
        &self,
        name: &str,
        local: &str,
        remote: &str,
    ) -> Result<crate::sync::SyncLinkInfo> {
        crate::sync::add_link(&self.current()?.root, name, local, remote)
    }

    pub fn sync_remove_link(&self, id: &str) -> Result<()> {
        crate::sync::remove_link(&self.current()?.root, id)
    }

    /// Compare local folder and drive (read only; only changed files are hashed).
    pub fn sync_status(&self, id: &str) -> Result<crate::sync::SyncStatus> {
        self.sync_status_with(id, Default::default(), &|_| {}, true)
            .map(|s| s.expect("waited for the check lock"))
    }

    /// Compare with progress and cancellation. With `wait = false` returns
    /// `None` when another comparison of this link is already running.
    pub fn sync_status_with(
        &self,
        id: &str,
        cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
        progress: &(dyn Fn(&crate::sync::SyncProgress) + Sync),
        wait: bool,
    ) -> Result<Option<crate::sync::SyncStatus>> {
        let p = self.current()?;
        let link = crate::sync::find(&p.root, id)?;
        let lock = crate::sync::check_lock(id);
        let _guard = if wait {
            lock.lock().unwrap_or_else(|e| e.into_inner())
        } else {
            match lock.try_lock() {
                Ok(g) => g,
                Err(_) => return Ok(None),
            }
        };
        let ctx = crate::jobs::JobCtx::with_cancel(cancel);
        let rep = crate::sync::Reporter::new(progress);
        Ok(Some(crate::sync::status_with(&link, &ctx, &rep)?.pending()))
    }

    /// Pull or push as a transactional change (backup, rollback, undo), then
    /// re-import the affected pack.
    pub fn start_sync(&self, req: crate::sync::SyncRequest) -> Result<u64> {
        let p = self.current()?;
        let link = crate::sync::find(&p.root, &req.link_id)?;
        let root = p.root.clone();
        let title = match req.direction {
            crate::sync::Direction::Pull => format!("Pull: {}", link.name),
            crate::sync::Direction::Push => format!("Push: {}", link.name),
        };
        self.spawn_change(
            "sync",
            &title,
            vec![link.local.clone(), link.remote.clone()],
            move |backups, ctx| Ok(crate::sync::apply(&root, &req, backups, ctx)?.change),
            |_, _| {},
        )
    }


    // ---- update of a running server --------------------------------------

    pub fn plan_server_update(&self, source: PathBuf, target: PathBuf) -> u64 {
        self.jobs.spawn("server-plan", "Server-Update", move |ctx| {
            Ok(serde_json::to_value(crate::update::plan(&source, &target, ctx)?)?)
        })
    }

    pub fn start_server_update(
        &self,
        source: PathBuf,
        target: PathBuf,
        digest: String,
    ) -> Result<u64> {
        let keys = [&source, &target].map(|p| p.display().to_string()).to_vec();
        self.spawn_change(
            "server-update",
            "Server-Update",
            keys,
            move |backups, ctx| crate::update::start(&source, &target, &digest, backups, ctx),
            |_, _| {},
        )
    }

    /// Finish (`resume`) or take back an update that stopped half way.
    pub fn recover_server_update(&self, backup_dir: &str, resume: bool) -> Result<u64> {
        let dir = PathBuf::from(backup_dir);
        if !dir.starts_with(self.change_backup_root()) {
            return Err(CoreError::Invalid("not a change backup folder".into()));
        }
        let keys = crate::txn::read_manifest(&dir)?.roots;
        let (kind, run): (_, fn(&Path, &crate::jobs::JobCtx) -> _) = if resume {
            ("server-update", crate::update::resume)
        } else {
            ("server-reset", crate::update::reset)
        };
        self.spawn_change(kind, "Server-Update", keys, move |_, ctx| run(&dir, ctx), |_, _| {})
    }

    pub fn interrupted_server_updates(&self) -> Vec<crate::update::Interrupted> {
        if ["server-update", "server-reset"].iter().any(|k| self.jobs.any_running(k)) {
            return Vec::new(); // still at work
        }
        crate::update::interrupted(&self.change_backup_root())
    }

    /// YMT + slot of a catalog item, for the variant editor.
    pub fn variant_target_for_item(&self, item_id: i64) -> Result<crate::variants::VariantTarget> {
        let p = self.current()?;
        let conn = p.conn()?;
        let d = catalog::get_item(&conn, item_id)?;
        let i = &d.item;
        let gender = i
            .gender
            .as_deref()
            .ok_or_else(|| CoreError::Invalid("Geschlecht des Teils unbekannt".into()))?;
        let ped = if i.ped.is_empty() {
            if gender == "female" {
                "mp_f_freemode_01"
            } else {
                "mp_m_freemode_01"
            }
            .to_string()
        } else {
            i.ped.clone()
        };
        if i.collection.is_empty() {
            return Err(CoreError::Invalid("Das Teil gehört zu keiner Sammlung (kein Addon-Pack) – Varianten lassen sich nur in Packs mit YMT verwalten.".into()));
        }
        let want = format!("{ped}_{}.ymt", i.collection).to_lowercase();
        let ymt: Option<String> = conn
            .query_row(
                "SELECT abs_path FROM files WHERE source_id = ?1 AND lower(file_name) = ?2 ORDER BY length(abs_path) LIMIT 1",
                rusqlite::params![i.source_id, want],
                |r| r.get(0),
            )
            .ok();
        let ymt = ymt.ok_or_else(|| CoreError::NotFound(format!("{want} im Pack")))?;
        let kind = if i.kind == "prop" {
            gta_formats::naming::SlotKind::Prop
        } else {
            gta_formats::naming::SlotKind::Component
        };
        Ok(crate::variants::VariantTarget {
            ymt_path: ymt,
            kind,
            slot_index: i.slot_index as u8,
            drawable: i.drawable as usize,
        })
    }

    /// Current variants (with display names stored in the project).
    pub fn variant_info(
        &self,
        target: &crate::variants::VariantTarget,
    ) -> Result<crate::variants::VariantInfo> {
        let mut info = crate::variants::variant_info(target)?;
        if let Ok(p) = self.current() {
            let labels = read_labels(&p, target)?;
            for v in &mut info.variants {
                v.label = labels.get(&v.letter).cloned();
            }
        }
        Ok(info)
    }

    pub fn plan_variants(
        &self,
        req: &crate::variants::VariantRequest,
    ) -> Result<crate::variants::VariantPlan> {
        let mut plan = crate::variants::plan(req)?.0;
        if let Ok(p) = self.current() {
            let labels = read_labels(&p, &req.target)?;
            for v in &mut plan.info.variants {
                v.label = labels.get(&v.letter).cloned();
            }
        }
        Ok(plan)
    }

    /// Save display names only (no file change).
    pub fn set_variant_labels(
        &self,
        target: &crate::variants::VariantTarget,
        labels: &[Option<String>],
    ) -> Result<()> {
        write_labels(&*self.current()?, target, labels)
    }

    /// Execute a variant plan. `labels` are the display names of the new
    /// variants (same order as the request).
    pub fn start_variants(
        &self,
        plan: crate::variants::VariantPlan,
        labels: Vec<Option<String>>,
    ) -> Result<u64> {
        let before: Vec<Option<String>> =
            plan.info.variants.iter().map(|v| v.label.clone()).collect();
        let before = match self.current() {
            Ok(p) => {
                let l = read_labels(&p, &plan.request.target)?;
                plan.info
                    .variants
                    .iter()
                    .map(|v| l.get(&v.letter).cloned())
                    .collect()
            }
            Err(_) => before,
        };
        let extra = serde_json::json!({ "target": plan.request.target, "labelsBefore": before, "labelsAfter": labels });
        let target = plan.request.target.clone();
        let title = format!(
            "Varianten {} {:03}",
            plan.info.slot_code, plan.info.target.drawable
        );
        let keys = vec![plan.info.resource_root.clone()];
        self.spawn_change(
            "variants",
            &title,
            keys,
            move |root, ctx| crate::variants::execute(&plan, extra, root, ctx),
            move |p, _| {
                if let Some(p) = p {
                    let _ = write_labels(p, &target, &labels);
                }
            },
        )
    }

    // ---- merge (works on folders, no project needed) ---------------------

    pub fn merge_backup_root(&self) -> PathBuf {
        self.paths.data_dir.join("merge-backups")
    }

    pub fn plan_merge(&self, source: &str, target: &str) -> Result<merge::MergePlan> {
        merge::plan_merge(Path::new(source), Path::new(target))
    }

    /// Dry run for any merge request (selective import, new pack, options).
    pub fn plan_request(
        &self,
        request: &merge::MergeRequest,
        target: &str,
    ) -> Result<merge::MergePlan> {
        merge::plan_request(request, Path::new(target))
    }

    /// Clothing items in source folders, duplicates marked against `target`.
    pub fn scan_sources(
        &self,
        sources: &[String],
        target: Option<&str>,
        genders: &std::collections::BTreeMap<String, gta_formats::naming::Gender>,
    ) -> Result<merge::SourceScan> {
        let src: Vec<PathBuf> = sources.iter().map(PathBuf::from).collect();
        merge::scan_sources(&src, target.map(Path::new), genders)
    }

    /// Folders to search for clothing: archives in `paths` are unpacked into the staging area.
    pub fn expand_sources(&self, paths: &[String]) -> Result<crate::expand::Expanded> {
        let paths: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
        crate::expand::expand(&paths, &self.staging_dir())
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
        merge::plan_add_textures(
            Path::new(target),
            gender,
            kind,
            slot_index,
            drawable,
            &files,
        )
    }

    pub fn start_merge(&self, plan: merge::MergePlan) -> Result<u64> {
        if self.jobs.any_running("merge") {
            return Err(CoreError::Invalid("a merge is already running".into()));
        }
        let root = self.merge_backup_root();
        let dd = self.paths.data_dir.clone();
        Ok(self.jobs.spawn("merge", "Merge", move |ctx| {
            let _lock = crate::locks::try_lock(&dd, &plan.target, "Das Ziel-Pack")?;
            Ok(serde_json::to_value(merge::execute_merge(
                &plan, &root, ctx,
            )?)?)
        }))
    }

    /// Generate the FiveM test resource for `pack` into `out_dir`.
    pub fn build_testkit(&self, pack: &str, out_dir: &str) -> Result<(String, usize)> {
        crate::testkit::build_testkit(Path::new(pack), Path::new(out_dir))
            .map(|(p, n)| (p.display().to_string(), n))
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

fn label_key(t: &crate::variants::VariantTarget) -> (String, &'static str) {
    (crate::txn::key(&t.ymt_path), t.kind.as_str())
}

fn read_labels(
    p: &Project,
    t: &crate::variants::VariantTarget,
) -> Result<std::collections::HashMap<char, String>> {
    let conn = p.conn()?;
    let (k, kind) = label_key(t);
    let mut st = conn.prepare("SELECT letter, label FROM variant_labels WHERE ymt_key = ?1 AND kind = ?2 AND slot_index = ?3 AND drawable = ?4")?;
    let rows = st.query_map(
        rusqlite::params![k, kind, t.slot_index, t.drawable as i64],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
    )?;
    let mut m = std::collections::HashMap::new();
    for r in rows {
        let (l, label) = r?;
        if let Some(c) = l.chars().next() {
            m.insert(c, label);
        }
    }
    Ok(m)
}

/// Replace the display names of one drawable (`labels[i]` = variant `a + i`).
fn write_labels(
    p: &Project,
    t: &crate::variants::VariantTarget,
    labels: &[Option<String>],
) -> Result<()> {
    let conn = p.conn()?;
    let (k, kind) = label_key(t);
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "DELETE FROM variant_labels WHERE ymt_key = ?1 AND kind = ?2 AND slot_index = ?3 AND drawable = ?4",
        rusqlite::params![k, kind, t.slot_index, t.drawable as i64],
    )?;
    for (i, l) in labels.iter().enumerate() {
        if let Some(l) = l.as_deref().map(str::trim).filter(|l| !l.is_empty()) {
            tx.execute(
                "INSERT INTO variant_labels(ymt_key, kind, slot_index, drawable, letter, label) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![k, kind, t.slot_index, t.drawable as i64, ((b'a' + i as u8) as char).to_string(), l],
            )?;
        }
    }
    tx.commit()?;
    Ok(())
}

fn project_key(p: &Project) -> String {
    format!("project:{}", p.root.display())
}

/// Locks for a change: the project (index is rewritten afterwards) and every pack folder.
fn lock_all(
    data_dir: &Path,
    p: Option<&Project>,
    keys: &[String],
) -> Result<Vec<crate::locks::LockGuard>> {
    let mut v = Vec::new();
    if let Some(p) = p {
        v.push(crate::locks::try_lock(
            data_dir,
            &project_key(p),
            "Das Projekt",
        )?);
    }
    for k in keys {
        v.push(crate::locks::try_lock(data_dir, k, "Das Pack")?);
    }
    Ok(v)
}
