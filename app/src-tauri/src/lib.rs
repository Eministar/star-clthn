//! Tauri adapter: exposes the core engine to the WebView UI.
//! No business logic lives here – every command forwards to `clothing_core::Engine`.

use clothing_core::catalog::{ItemFilter, TextureFilter};
use clothing_core::error::ErrorDto;
use clothing_core::settings::{AppPaths, Settings};
use clothing_core::Engine;
use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;
use tauri::{Emitter, Manager, State};

mod quick;
mod mcp;
mod preview;
mod layer_store;
mod inspector;
mod legacy;
mod updater;

type Res<T> = Result<T, ErrorDto>;

fn map<T>(r: clothing_core::Result<T>) -> Res<T> {
    r.map_err(|e| ErrorDto::from(&e))
}

fn json<T: Serialize>(r: clothing_core::Result<T>) -> Res<Value> {
    let v = map(r)?;
    serde_json::to_value(v).map_err(|e| ErrorDto {
        code: "json".into(),
        message: e.to_string(),
    })
}

struct AppState {
    engine: Arc<Engine>,
    mcp: Arc<mcp::McpHost>,
    quick: Option<std::path::PathBuf>,
    /// This instance is only the window that shows what an assistant does.
    mcp_view: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    quick_path: Option<String>,
    mcp_view: bool,
    version: String,
    data_dir: String,
    logs_dir: String,
    default_projects_dir: String,
    accent_color: Option<String>,
    save_filters: bool,
}

/// Accent colour chosen in the system settings.
/// Windows: DWM registry key (ABGR DWORD). macOS: `AppleAccentColor`.
fn accent_color() -> Option<String> {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        let key = winreg::RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey("Software\\Microsoft\\Windows\\DWM")
            .ok()?;
        let v: u32 = key.get_value("AccentColor").ok()?;
        let (r, g, b) = (v & 0xFF, (v >> 8) & 0xFF, (v >> 16) & 0xFF);
        Some(format!("#{r:02x}{g:02x}{b:02x}"))
    }
    #[cfg(target_os = "macos")]
    {
        // The key only exists on macOS 10.14+ and only when the user picked a
        // colour; otherwise the system default (blue) applies.
        let out = std::process::Command::new("/usr/bin/defaults")
            .args(["read", "-g", "AppleAccentColor"])
            .output()
            .ok()?;
        let index = String::from_utf8_lossy(&out.stdout).trim().parse().ok()?;
        mac_accent(index).map(Into::into)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    None
}

/// System colours behind the values of `AppleAccentColor`.
#[cfg(any(target_os = "macos", test))]
fn mac_accent(index: i32) -> Option<&'static str> {
    Some(match index {
        -1 => "#8c8c8c",
        0 => "#ff5257",
        1 => "#f7821b",
        2 => "#ffc600",
        3 => "#62ba46",
        4 => "#007aff",
        5 => "#a550a7",
        6 => "#f74f9e",
        _ => return None,
    })
}

/// Whether save dialogs may have file type filters. The dialog library needs
/// UniformTypeIdentifiers for them, which only exists since macOS 11.
fn save_filters() -> bool {
    #[cfg(target_os = "macos")]
    return std::process::Command::new("/usr/bin/sw_vers")
        .arg("-productVersion")
        .output()
        .is_ok_and(|o| has_uniform_types(&String::from_utf8_lossy(&o.stdout)));
    #[cfg(not(target_os = "macos"))]
    true
}

/// macOS 11 may report itself as 10.16.
#[cfg(any(target_os = "macos", test))]
fn has_uniform_types(version: &str) -> bool {
    let mut parts = version.trim().split('.').map(|p| p.parse().unwrap_or(0));
    (parts.next().unwrap_or(0), parts.next().unwrap_or(0)) >= (10, 16)
}

#[tauri::command]
fn app_info(s: State<AppState>) -> AppInfo {
    let e = &s.engine;
    AppInfo {
        quick_path:s.quick.as_ref().map(|p|p.display().to_string()),
        mcp_view: s.mcp_view,
        version: env!("CARGO_PKG_VERSION").into(),
        data_dir: e.paths().data_dir.display().to_string(),
        logs_dir: e.paths().logs_dir().display().to_string(),
        default_projects_dir: e.default_projects_dir().display().to_string(),
        accent_color: accent_color(),
        save_filters: save_filters(),
    }
}

#[tauri::command]
fn gta_installation(path: Option<String>) -> Option<std::path::PathBuf> {
    clothing_core::settings::gta_installation(path.as_deref())
}
#[tauri::command]
fn get_settings(s: State<AppState>) -> Settings {
    s.engine.settings()
}

#[tauri::command]
fn save_settings(s: State<AppState>, settings: Settings) -> Res<Settings> {
    let r = s.engine.update_settings(settings);
    s.engine.refresh_watch();
    s.mcp.apply_settings();
    map(r)
}

#[tauri::command]
fn watch_status(s: State<AppState>) -> Res<Value> {
    json(Ok(s.engine.watch_status()))
}

#[tauri::command]
fn recent_projects(s: State<AppState>) -> Res<Value> {
    json(Ok(s.engine.recent_projects()))
}

/// Opens a folder in Explorer or Finder. Only existing directories are accepted, so the UI
/// can never launch a program or document through this command. (The opener
/// plugin's own `open_path` permission needs a path scope, which cannot cover
/// project folders the user picks at runtime – that caused "Not allowed to open path".)
#[tauri::command]
fn open_folder(app: tauri::AppHandle, path: String) -> Res<()> {
    use tauri_plugin_opener::OpenerExt;
    let err = |code: &str, message: String| ErrorDto { code: code.into(), message };
    let dir = std::path::Path::new(&path);
    if !dir.is_dir() {
        return Err(err("notFound", format!("Ordner nicht gefunden: {path}")));
    }
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| err("open", format!("Ordner konnte nicht geöffnet werden: {e}")))
}

// ---- network drive sync

#[tauri::command]
fn sync_links(s: State<AppState>) -> Res<Value> {
    json(s.engine.sync_links())
}

#[tauri::command]
fn sync_add_link(s: State<AppState>, name: String, local: String, remote: String) -> Res<Value> {
    json(s.engine.sync_add_link(&name, &local, &remote))
}

#[tauri::command]
fn sync_remove_link(s: State<AppState>, id: String) -> Res<()> {
    map(s.engine.sync_remove_link(&id))
}

type CancelFlags = std::sync::Mutex<
    std::collections::HashMap<String, Arc<std::sync::atomic::AtomicBool>>,
>;

fn sync_cancel_flags() -> &'static CancelFlags {
    static F: std::sync::OnceLock<CancelFlags> = std::sync::OnceLock::new();
    F.get_or_init(Default::default)
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct SyncProgressEvent<'a> {
    link_id: &'a str,
    #[serde(flatten)]
    progress: &'a clothing_core::sync::SyncProgress,
}

/// Compare one link, emitting `sync-progress` events. `wait = false` skips
/// links that are being compared already (background check).
fn run_sync_check(
    app: &tauri::AppHandle,
    engine: &Engine,
    id: &str,
    wait: bool,
) -> clothing_core::Result<Option<clothing_core::sync::SyncStatus>> {
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    sync_cancel_flags()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id.to_string(), cancel.clone());
    let emit = |p: &clothing_core::sync::SyncProgress| {
        let _ = app.emit("sync-progress", SyncProgressEvent { link_id: id, progress: p });
    };
    let r = engine.sync_status_with(id, cancel, &emit, wait);
    sync_cancel_flags()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(id);
    let _ = app.emit("sync-progress-end", id);
    r
}

/// Reads both folders; may take a while on a slow network drive (progress
/// arrives as `sync-progress` events, cancel with `sync_cancel`).
#[tauri::command]
async fn sync_status(app: tauri::AppHandle, s: State<'_, AppState>, id: String) -> Res<Value> {
    let engine = s.engine.clone();
    tauri::async_runtime::spawn_blocking(move || {
        json(run_sync_check(&app, &engine, &id, true).map(|s| s.expect("waited")))
    })
    .await
    .map_err(|e| ErrorDto {
        code: "internal".into(),
        message: e.to_string(),
    })?
}

#[tauri::command]
fn sync_cancel(id: String) {
    if let Some(c) = sync_cancel_flags()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&id)
    {
        c.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

#[tauri::command]
async fn safe_plan(s: State<'_,AppState>,id:String,resolve:Vec<String>,probe:bool)->Res<Value>{
 let root=map(s.engine.current())?.root.clone();
 tauri::async_runtime::spawn_blocking(move||{
 let link=map(clothing_core::sync::find(&root,&id))?;
 let mut plan=map(clothing_core::deploy::plan(&link,&resolve,&clothing_core::jobs::JobCtx::detached()).map_err(clothing_core::CoreError::Invalid))?;
 if probe{plan.hardlinks=Some(map(clothing_core::deploy::probe_link(&link).map_err(clothing_core::CoreError::Invalid))?)}
 Ok(serde_json::json!(plan))
 }).await.unwrap_or_else(|e|map(Err(clothing_core::CoreError::Invalid(e.to_string()))))
}
#[tauri::command]
fn safe_stage(s:State<AppState>,id:String,resolve:Vec<String>,digest:String)->Res<u64>{
 let link=map(clothing_core::sync::find(&map(s.engine.current())?.root,&id))?;
 Ok(s.engine.jobs.spawn("sync","Safe Sync",move|ctx|{
 let result=clothing_core::deploy::stage(&link,&resolve,&digest,ctx).map_err(clothing_core::CoreError::Invalid)?;
 Ok(serde_json::json!(result))
 }))
}
#[tauri::command]
fn server_plan(s: State<AppState>, source: std::path::PathBuf, target: std::path::PathBuf) -> u64 {
    s.engine.plan_server_update(source, target)
}
#[tauri::command]
fn server_update(s: State<AppState>, source: std::path::PathBuf, target: std::path::PathBuf, digest: String) -> Res<u64> {
    map(s.engine.start_server_update(source, target, digest))
}
#[tauri::command]
fn server_recover(s: State<AppState>, backup_dir: String, resume: bool) -> Res<u64> {
    map(s.engine.recover_server_update(&backup_dir, resume))
}
/// Hashes the affected files on the server, so never on the UI thread.
#[tauri::command]
async fn server_interrupted(s: State<'_, AppState>) -> Res<Vec<clothing_core::update::Interrupted>> {
    let engine = s.engine.clone();
    preview::preview_task(move || Ok(engine.interrupted_server_updates())).await
}
#[tauri::command]
fn start_sync(s: State<AppState>, request: clothing_core::sync::SyncRequest) -> Res<u64> {
    map(s.engine.start_sync(request))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SyncSummary {
    link_id: String,
    name: String,
    pull: usize,
    push: usize,
    conflicts: usize,
    fingerprint: String,
    error: Option<String>,
}

/// Checks all sync links of the open project every two minutes and tells the
/// UI (event `sync-status`). Read only – pulling always needs a click.
fn spawn_sync_watch(app: tauri::AppHandle, engine: Arc<Engine>) {
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(20));
        if let Ok(links) = engine.sync_links() {
            let summary: Vec<SyncSummary> = links
                .into_iter()
                .filter_map(|l| match run_sync_check(&app, &engine, &l.id, false) {
                    Ok(None) => None, // being compared right now
                    Ok(Some(st)) => Some(SyncSummary {
                        link_id: l.id,
                        name: l.name,
                        pull: st.pull,
                        push: st.push,
                        conflicts: st.conflicts,
                        fingerprint: st.fingerprint,
                        error: None,
                    }),
                    Err(clothing_core::error::CoreError::Cancelled) => None,
                    Err(e) => Some(SyncSummary {
                        link_id: l.id,
                        name: l.name,
                        pull: 0,
                        push: 0,
                        conflicts: 0,
                        fingerprint: String::new(),
                        error: Some(e.to_string()),
                    }),
                })
                .collect();
            if !summary.is_empty() {
                let _ = app.emit("sync-status", &summary);
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(100));
    });
}

#[tauri::command]
fn forget_recent(s: State<AppState>, path: String) -> Res<()> {
    map(s.engine.forget_recent(&path))
}

#[tauri::command]
async fn create_project(
    app: tauri::AppHandle,
    s: State<'_, AppState>,
    parent: Option<String>,
    name: String,
) -> Res<Value> {
    let r = s.engine.create_project(parent.as_deref(), &name);
    s.engine.refresh_watch();
    if r.is_ok() { let _ = app.emit("preview-project-changed", ()); }
    json(r)
}

#[tauri::command]
async fn open_project(app: tauri::AppHandle, s: State<'_, AppState>, path: String) -> Res<Value> {
    let r = s.engine.open_project(&path);
    s.engine.refresh_watch();
    if r.is_ok() { let _ = app.emit("preview-project-changed", ()); }
    json(r)
}

#[tauri::command]
fn close_project(app: tauri::AppHandle, s: State<AppState>) -> Res<()> {
    map(s.engine.close_project())?;
    let _ = app.emit("preview-project-changed", ());
    Ok(())
}

#[tauri::command]
async fn project_info(s: State<'_, AppState>) -> Res<Value> {
    json(s.engine.project_info())
}

#[tauri::command]
fn rename_project(s: State<AppState>, name: String) -> Res<Value> {
    json(s.engine.rename_project(&name))
}

#[tauri::command]
async fn duplicate_project(s: State<'_, AppState>, name: String) -> Res<String> {
    map(s.engine.duplicate_project(&name))
}

#[tauri::command]
fn list_backups(s: State<AppState>) -> Res<Value> {
    json(s.engine.list_backups())
}

#[tauri::command]
async fn create_backup(s: State<'_, AppState>) -> Res<Value> {
    json(s.engine.create_backup())
}

#[tauri::command]
async fn restore_backup(s: State<'_, AppState>, file_name: String) -> Res<Value> {
    json(s.engine.restore_backup(&file_name))
}

#[tauri::command]
fn start_import(s: State<AppState>, paths: Vec<String>) -> Res<u64> {
    map(s.engine.start_import(paths))
}

#[tauri::command]
async fn plan_fixes(s: State<'_, AppState>, level: clothing_core::fixes::FixLevel) -> Res<Value> {
    json(s.engine.plan_fixes(level))
}

#[tauri::command]
fn start_fixes(s: State<AppState>, plan: clothing_core::fixes::FixPlan) -> Res<u64> {
    map(s.engine.start_fixes(plan))
}

#[tauri::command]
async fn export_report(s: State<'_, AppState>, path: String) -> Res<()> {
    map(s.engine.export_report(&path))
}

#[tauri::command]
fn fix_history(s: State<AppState>) -> Res<Value> {
    json(Ok(s.engine.fix_history()))
}

#[tauri::command]
fn start_undo_fixes(s: State<AppState>, backup_dir: String) -> Res<u64> {
    map(s.engine.start_undo_fixes(&backup_dir))
}

#[tauri::command]
fn variant_target_for_item(s: State<AppState>, item_id: i64) -> Res<Value> {
    json(s.engine.variant_target_for_item(item_id))
}

#[tauri::command]
async fn variant_info(
    s: State<'_, AppState>,
    target: clothing_core::variants::VariantTarget,
) -> Res<Value> {
    json(s.engine.variant_info(&target))
}

#[tauri::command]
async fn plan_variants(
    s: State<'_, AppState>,
    request: clothing_core::variants::VariantRequest,
) -> Res<Value> {
    json(s.engine.plan_variants(&request))
}

#[tauri::command]
fn start_variants(
    s: State<AppState>,
    plan: clothing_core::variants::VariantPlan,
    labels: Vec<Option<String>>,
) -> Res<u64> {
    map(s.engine.start_variants(plan, labels))
}

#[tauri::command]
fn set_variant_labels(
    s: State<AppState>,
    target: clothing_core::variants::VariantTarget,
    labels: Vec<Option<String>>,
) -> Res<()> {
    map(s.engine.set_variant_labels(&target, &labels))
}

#[tauri::command]
fn change_history(s: State<AppState>, kind: Option<String>) -> Res<Value> {
    json(Ok(s.engine.change_history(kind.as_deref())))
}

#[tauri::command]
fn start_undo_change(s: State<AppState>, backup_dir: String) -> Res<u64> {
    map(s.engine.start_undo_change(&backup_dir))
}

#[tauri::command]
fn start_validation(s: State<AppState>) -> Res<u64> {
    map(s.engine.start_validation())
}

#[tauri::command]
async fn plan_merge(s: State<'_, AppState>, source: String, target: String) -> Res<Value> {
    json(s.engine.plan_merge(&source, &target))
}

type EncOpts = clothing_core::texture_tools::EncodeOptions;

#[tauri::command]
async fn studio_open(s: State<'_, AppState>, path: Option<String>) -> Res<Value> {
    json(s.engine.studio_open(path.as_deref()))
}

#[tauri::command]
fn studio_close(s: State<AppState>) {
    s.engine.studio_close()
}

#[tauri::command]
fn studio_info(s: State<AppState>) -> Res<Value> {
    json(s.engine.studio_info())
}

#[tauri::command]
async fn studio_preview(s: State<'_, AppState>, index: usize, max_edge: u32) -> Res<String> {
    map(s.engine.studio_preview(index, max_edge))
}

#[tauri::command]
async fn studio_add(s: State<'_, AppState>, files: Vec<String>, options: EncOpts) -> Res<Value> {
    json(s.engine.studio_add(&files, &options))
}

#[tauri::command]
async fn studio_composite(s:State<'_,AppState>,index:usize,name:String,original:String,png:Vec<u8>,options:EncOpts)->Res<Value>{
    json(s.engine.studio_composite(index,&name,&original,&png,&options))
}
#[tauri::command]
async fn studio_replace(
    s: State<'_, AppState>,
    index: usize,
    file: String,
    options: EncOpts,
) -> Res<Value> {
    json(s.engine.studio_replace(index, &file, &options))
}

#[tauri::command]
async fn studio_recompress(
    s: State<'_, AppState>,
    indices: Vec<usize>,
    options: EncOpts,
) -> Res<Value> {
    json(s.engine.studio_recompress(&indices, &options))
}

#[tauri::command]
fn studio_rename(s: State<AppState>, index: usize, name: String) -> Res<()> {
    map(s.engine.studio_rename(index, &name))
}

#[tauri::command]
fn studio_remove(s: State<AppState>, index: usize) -> Res<()> {
    map(s.engine.studio_remove(index))
}

#[tauri::command]
fn studio_undo(s: State<AppState>) -> Res<bool> {
    map(s.engine.studio_undo())
}

#[tauri::command]
async fn studio_export(s: State<'_, AppState>, index: usize, path: String) -> Res<()> {
    map(s.engine.studio_export(index, &path))
}

#[tauri::command]
async fn studio_save(app: tauri::AppHandle, s: State<'_, AppState>, path: Option<String>) -> Res<Value> {
    let result = json(s.engine.studio_save(path.as_deref()))?;
    let _ = app.emit("preview-assets-changed", ());
    Ok(result)
}

#[tauri::command]
fn start_convert(
    s: State<AppState>,
    files: Vec<String>,
    out_dir: String,
    options: EncOpts,
) -> Res<u64> {
    map(s.engine.start_convert(files, out_dir, options))
}

#[tauri::command]
async fn stage_textures(
    s: State<'_, AppState>,
    files: Vec<String>,
    options: EncOpts,
) -> Res<Vec<String>> {
    map(s.engine.stage_textures(&files, &options))
}

#[tauri::command]
async fn stage_design(
    s: State<'_, AppState>,
    name: String,
    png: Vec<u8>,
    options: EncOpts,
) -> Res<String> {
    map(s.engine.stage_design(&name, &png, &options))
}

/// An image file dropped onto the layer editor, as a data URL.
#[tauri::command]
async fn read_image(path: std::path::PathBuf) -> Res<String> {
    map(clothing_core::texstudio::layers::read_image(&path))
}

#[tauri::command]
async fn preview_generated(
    s: State<'_, AppState>,
    files: Vec<std::path::PathBuf>,
    recipe: clothing_core::texstudio::generate::Recipe,
) -> Res<Vec<String>> {
    map(s.engine.preview_generated(&files, &recipe))
}

#[tauri::command]
async fn stage_generated(
    s: State<'_, AppState>,
    files: Vec<std::path::PathBuf>,
    recipe: clothing_core::texstudio::generate::Recipe,
) -> Res<Value> {
    json(s.engine.stage_generated(&files, &recipe))
}

#[tauri::command]
async fn plan_request(
    s: State<'_, AppState>,
    request: clothing_core::merge::MergeRequest,
    target: String,
) -> Res<Value> {
    json(s.engine.plan_request(&request, &target))
}

#[tauri::command]
async fn scan_sources(
    s: State<'_, AppState>,
    sources: Vec<String>,
    target: Option<String>,
    genders: std::collections::BTreeMap<String, clothing_core::gta_formats::naming::Gender>,
) -> Res<Value> {
    json(s.engine.scan_sources(&sources, target.as_deref(), &genders))
}

#[tauri::command]
async fn expand_sources(s: State<'_, AppState>, paths: Vec<String>) -> Res<Value> {
    json(s.engine.expand_sources(&paths))
}

#[tauri::command]
async fn find_packs(path: std::path::PathBuf) -> Res<Vec<String>> {
    Ok(clothing_core::merge::find_packs(&path))
}

#[tauri::command]
async fn export_mapping(
    s: State<'_, AppState>,
    plan: clothing_core::merge::MergePlan,
    path: String,
) -> Res<usize> {
    map(s.engine.export_mapping(&plan, &path))
}

#[tauri::command]
async fn pack_info(s: State<'_, AppState>, target: String) -> Res<Value> {
    json(
        s.engine
            .pack_info(&target)
            .map(|(targets, errors)| serde_json::json!({ "targets": targets, "errors": errors })),
    )
}

#[tauri::command]
async fn plan_add_textures(
    s: State<'_, AppState>,
    target: String,
    gender: clothing_core::gta_formats::naming::Gender,
    kind: clothing_core::gta_formats::naming::SlotKind,
    slot_index: u8,
    drawable: usize,
    files: Vec<String>,
) -> Res<Value> {
    json(
        s.engine
            .plan_add_textures(&target, gender, kind, slot_index, drawable, files),
    )
}

#[tauri::command]
fn start_merge(s: State<AppState>, plan: clothing_core::merge::MergePlan) -> Res<u64> {
    map(s.engine.start_merge(plan))
}

#[tauri::command]
async fn build_testkit(s: State<'_, AppState>, pack: String, out_dir: String) -> Res<Value> {
    json(
        s.engine
            .build_testkit(&pack, &out_dir)
            .map(|(dir, n)| serde_json::json!({ "dir": dir, "collections": n })),
    )
}

#[tauri::command]
fn merge_history(s: State<AppState>) -> Res<Value> {
    json(Ok(s.engine.merge_history()))
}

#[tauri::command]
async fn undo_merge(s: State<'_, AppState>, backup_dir: String) -> Res<Value> {
    json(s.engine.undo_merge(&backup_dir))
}

#[tauri::command]
fn list_jobs(s: State<AppState>) -> Res<Value> {
    json(Ok(s.engine.jobs.list()))
}

#[tauri::command]
fn cancel_job(s: State<AppState>, id: u64) -> bool {
    s.engine.jobs.cancel(id)
}

#[tauri::command]
async fn list_items(
    s: State<'_, AppState>,
    filter: ItemFilter,
    offset: i64,
    limit: i64,
) -> Res<Value> {
    json(s.engine.list_items(&filter, offset, limit))
}

#[tauri::command]
async fn export_resources(s: State<'_,AppState>,project:String,sources:Vec<i64>,path:String)->Res<usize>{
 let p=map(s.engine.current())?;
 preview::preview_task(move||{
 if p.manifest().id!=project{return Err(clothing_core::CoreError::Invalid("Project changed".into()))}
 clothing_core::archive::export(&p,&sources,std::path::Path::new(&path))
 }).await
}
#[tauri::command]
async fn streaming_report(s:State<'_,AppState>,project:String,source:i64,path:Option<String>)->Res<u64>{
    map(s.engine.start_streaming(&project,source,path.map(Into::into)))
}
#[tauri::command]
async fn resource_groups(s:State<'_,AppState>,source:i64)->Res<Value>{
 let p=map(s.engine.current())?;
 json(clothing_core::catalog::resource_groups(&map(p.conn())?,source))
}
#[tauri::command]
async fn set_cover(s: State<'_, AppState>, project: String, id: i64, revision: String, file: Option<String>, clear: bool) -> Res<()> {
    let p = map(s.engine.current())?;
    preview::preview_task(move || {
        if p.manifest().id != project || clear == file.is_some() {
            return Err(clothing_core::CoreError::Invalid("Project or cover changed".into()));
        }
        clothing_core::preview::gallery::cover(&p, id, &revision, file.as_deref().map(std::path::Path::new))
    }).await
}
#[tauri::command]
async fn batch_thumbnails(s: State<'_, AppState>, project: String, ids: Vec<i64>, mode: String, variants: bool, out: Option<String>) -> Res<u64> {
    map(s.engine.start_thumbnails(&project, ids, mode, variants, out.map(Into::into)))
}
#[tauri::command]
async fn get_annotation(s:State<'_,AppState>,id:i64)->Res<Value>{
 let p=map(s.engine.current())?;
 json(clothing_core::organization::get(&map(p.conn())?,id))
}
#[tauri::command]
async fn save_annotations(s:State<'_,AppState>,project:String,changes:Vec<(i64,clothing_core::organization::Annotation)>)->Res<Value>{
 let p=map(s.engine.current())?;
 if map(p.info())?.id!=project{return Err(ErrorDto{code:"project".into(),message:"Project changed".into()})}
 json(clothing_core::organization::save(&map(p.conn())?,changes))
}
#[tauri::command]
async fn list_outfits(s:State<'_,AppState>)->Res<Value>{
 let p=map(s.engine.current())?;
 json(clothing_core::outfits::list(&p))
}
#[tauri::command]
async fn write_outfit(s:State<'_,AppState>,project:String,id:Option<String>,revision:i64,name:Option<String>,picks:Vec<clothing_core::outfits::Pick>)->Res<String>{
 let p=map(s.engine.current())?;
 let doc=map(name.map(|n|clothing_core::outfits::preview(&p,&n,&picks)).transpose())?;
 map(clothing_core::outfits::write(&p,&project,id.as_deref(),revision,doc.as_ref()))
}
#[tauri::command]
async fn export_outfit(s:State<'_,AppState>,path:String,name:String,picks:Vec<clothing_core::outfits::Pick>)->Res<()>{
 let p=map(s.engine.current())?;
 let doc=map(clothing_core::outfits::preview(&p,&name,&picks))?;
 write_json_new(path,&doc)
}
fn write_json_new(path:String,doc:&impl Serialize)->Res<()>{
 let target=std::path::Path::new(&path);
 if !target.extension().is_some_and(|x|x.eq_ignore_ascii_case("json")){return map(Err(clothing_core::CoreError::Invalid("JSON only".into())))}
 use std::io::Write;
 let bytes=map(serde_json::to_vec_pretty(&doc).map_err(Into::into))?;
 let mut f=map(std::fs::File::create_new(target).map_err(|e|clothing_core::CoreError::io(target,e)))?;
 map(f.write_all(&bytes).and_then(|_|f.sync_all()).map_err(|e|clothing_core::CoreError::io(target,e)))
}
#[tauri::command]
async fn get_item(s: State<'_, AppState>, id: i64) -> Res<Value> {
    json(s.engine.get_item(id))
}

#[tauri::command]
fn set_item_label(s: State<AppState>, id: i64, label: Option<String>) -> Res<()> {
    map(s.engine.set_item_label(id, label.as_deref()))
}

#[tauri::command]
async fn list_textures(
    s: State<'_, AppState>,
    filter: TextureFilter,
    offset: i64,
    limit: i64,
) -> Res<Value> {
    json(s.engine.list_textures(&filter, offset, limit))
}

#[tauri::command]
async fn texture_formats(s: State<'_, AppState>) -> Res<Value> {
    json(s.engine.texture_formats())
}

#[tauri::command]
async fn list_sources(s: State<'_, AppState>) -> Res<Value> {
    json(s.engine.list_sources())
}

#[tauri::command]
async fn remove_source(s: State<'_, AppState>, id: i64) -> Res<()> {
    let r = s.engine.remove_source(id);
    s.engine.refresh_watch();
    map(r)
}

#[tauri::command]
async fn list_issues(
    s: State<'_, AppState>,
    severity: Option<i64>,
    code: Option<String>,
    offset: i64,
    limit: i64,
) -> Res<Value> {
    json(
        s.engine
            .list_issues(severity, code.as_deref(), offset, limit),
    )
}

#[tauri::command]
async fn issue_groups(s: State<'_, AppState>) -> Res<Value> {
    json(s.engine.issue_groups())
}

#[tauri::command]
fn file_path(s: State<AppState>, id: i64) -> Res<String> {
    map(s.engine.file_path(id))
}

// ---- MCP ---------------------------------------------------------------

#[tauri::command]
fn mcp_status(s: State<AppState>) -> mcp::McpStatus {
    mcp::status(&s.mcp)
}

#[tauri::command]
fn mcp_tools(s: State<AppState>) -> Vec<Value> {
    mcp::tools(&s.mcp)
}

/// Steps and waiting design work for the live window. `steps` is null while the log has not grown past `seen`.
#[tauri::command]
fn mcp_live(s: State<AppState>, seen: u64) -> Value {
    let audit = &s.mcp.server.audit;
    let size = std::fs::metadata(audit.path()).map_or(0, |m| m.len());
    serde_json::json!({
        "size": size,
        "steps": (size != seen).then(|| audit.live(200)),
        "request": mcp_server::live::take_request(&s.engine.paths().mcp_dir()),
    })
}

#[tauri::command]
fn mcp_live_answer(s: State<AppState>, id: String, answer: Value) -> Result<(), String> {
    mcp_server::live::give_answer(&s.engine.paths().mcp_dir(), &id, &answer)
}

#[tauri::command]
fn mcp_audit(s: State<AppState>, lines: usize) -> Vec<Value> {
    mcp::audit_tail(&s.mcp, lines)
}

#[tauri::command]
fn mcp_generate_token(s: State<AppState>) -> Res<String> {
    let t = mcp::generate_token(&s.engine)?;
    s.mcp.apply_settings();
    Ok(t)
}

#[tauri::command]
fn mcp_client_configs(s: State<AppState>) -> Value {
    serde_json::to_value(mcp::client_configs(&s.mcp)).unwrap_or(Value::Null)
}

#[tauri::command]
fn mcp_close_session(s: State<AppState>, id: String) {
    s.mcp.server.close_session(&id);
}

#[tauri::command]
async fn mcp_test(s: State<'_, AppState>, transport: String) -> Res<Value> {
    let host = s.mcp.clone();
    let steps = tauri::async_runtime::spawn_blocking(move || match transport.as_str() {
        "stdio" => mcp::test_stdio(),
        _ => mcp::test_http(&host),
    })
    .await
    .map_err(|e| ErrorDto {
        code: "mcp".into(),
        message: e.to_string(),
    })?;
    serde_json::to_value(steps).map_err(|e| ErrorDto {
        code: "json".into(),
        message: e.to_string(),
    })
}

// ---- updates -------------------------------------------------------------

#[tauri::command]
fn update_status(app: tauri::AppHandle, st: State<updater::UpdaterState>) -> updater::UpdateStatus {
    updater::status(&app, &st)
}

#[tauri::command]
async fn update_check(
    app: tauri::AppHandle,
) -> Result<updater::UpdateStatus, updater::UpdateError> {
    updater::check(&app).await
}

#[tauri::command]
async fn update_install(app: tauri::AppHandle) -> Result<(), updater::UpdateError> {
    updater::install(&app).await
}

#[tauri::command]
fn update_set_prefs(
    st: State<updater::UpdaterState>,
    auto_check: bool,
    auto_install: bool,
) -> Res<updater::UpdatePrefs> {
    updater::set_prefs(&st, auto_check, auto_install).map_err(|e| ErrorDto {
        code: "io".into(),
        message: e,
    })
}

fn init_logging(paths: &AppPaths) -> Option<tracing_appender::non_blocking::WorkerGuard> {
    let dir = paths.logs_dir();
    std::fs::create_dir_all(&dir).ok()?;
    let appender = tracing_appender::rolling::daily(dir, "app.log");
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_ansi(false)
        .init();
    Some(guard)
}

/// Sleep on Tauri's async runtime without a direct tokio dependency.
async fn tokio_sleep(d: std::time::Duration) {
    let _ = tauri::async_runtime::spawn_blocking(move || std::thread::sleep(d)).await;
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Headless MCP server: `star-clothing-app.exe --mcp-stdio` (started by an
    // MCP client) or `--mcp-http`. No window, same engine and data folder.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--mcp-stdio" || a == "--mcp-http") {
        let args: Vec<String> = args
            .into_iter()
            .map(|a| {
                if a == "--mcp-http" {
                    "--http".into()
                } else {
                    a
                }
            })
            .collect();
        std::process::exit(mcp_server::run_cli(&args, std::env::current_exe().ok()));
    }
    let paths = AppPaths::default_location();
    #[cfg(debug_assertions)]
    let paths = std::env::var_os("STAR_TEST_DATA_DIR")
        .map(AppPaths::at)
        .unwrap_or(paths);
    let quick=args.first().filter(|a|!a.starts_with('-')).map(std::path::PathBuf::from)
        .and_then(|path|std::path::absolute(path).ok()).filter(|p|clothing_core::packs::supported(p));
    let mut isolated=quick.as_ref().map(|_|tempfile::Builder::new().prefix("star-quick-").tempdir().expect("Quick preview directory"));
    let paths=isolated.as_ref().map(|dir|AppPaths::at(dir.path().join("data"))).unwrap_or(paths);
    let mcp_view = args.iter().any(|a| a == "--mcp-view");
    let paths = args
        .iter()
        .position(|a| mcp_view && a == "--data-dir")
        .and_then(|i| args.get(i + 1))
        .map(AppPaths::at)
        .unwrap_or(paths);
    // One live window per data folder. Servers check the lock for a moment, so try more than once.
    let _view_lock = mcp_view.then(|| {
        for _ in 0..10 {
            if let Ok(lock) = clothing_core::locks::try_lock(&paths.data_dir, mcp_server::live::LOCK, "KI live") {
                return lock;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        std::process::exit(0)
    });
    let _guard = init_logging(&paths);
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting");
    let engine = Arc::new(Engine::new(paths));
    let mcp_host = Arc::new(mcp::McpHost::new(engine.clone()));
    let updater_state = updater::UpdaterState::new(engine.paths().data_dir.clone());

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(updater_state)
        .manage(AppState {
            engine: engine.clone(),
            mcp: mcp_host.clone(),
            quick:quick.clone(),
            mcp_view,
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            let weak = Arc::downgrade(&engine);
            engine.jobs.set_sink(Arc::new(move |job| {
                let _ = handle.emit("job-update", job);
                // new or removed sources: watch the current set of folders
                if job.kind == "import" && job.status == clothing_core::jobs::JobStatus::Completed {
                    if let Some(e) = weak.upgrade() {
                        std::thread::spawn(move || {
                            e.refresh_watch();
                        });
                    }
                }
            }));
            // MCP tool calls that change something: the UI reloads its data.
            let h2 = app.handle().clone();
            mcp_host
                .server
                .set_activity_hook(Arc::new(move |tool: &str| {
                    let _ = h2.emit("mcp-activity", tool);
                }));
            if mcp_view {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.set_title("STAR · KI live");
                    let _ = w.set_size(tauri::LogicalSize::new(1080.0, 720.0));
                }
                return Ok(());
            }
            if let Ok(exe) = std::env::current_exe() {
                mcp_host.server.set_viewer(exe);
            }
            if let Some(path)=quick {
                if let Some(w)=app.get_webview_window("main"){
                    let _=w.set_title(&format!("{} · STAR Clothing Manager",path.file_name().unwrap_or_default().to_string_lossy()));
                }
                return Ok(());
            }
            mcp_host.apply_settings();
            spawn_sync_watch(app.handle().clone(), engine.clone());
            // Automatic update check shortly after start (not during startup work).
            let h3 = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let prefs = h3.state::<updater::UpdaterState>().prefs();
                if !prefs.auto_check || updater::endpoint().is_none() {
                    return;
                }
                tokio_sleep(std::time::Duration::from_secs(8)).await;
                match updater::check(&h3).await {
                    Ok(st) => {
                        let _ = h3.emit("update-status", &st);
                        if prefs.auto_install && st.has_update() {
                            if let Err(e) = updater::install(&h3).await {
                                let _ = h3.emit("update-error", &e);
                            }
                        }
                    }
                    Err(e) => {
                        tracing::warn!(?e, "automatic update check failed");
                        let _ = h3.emit("update-error", &e);
                    }
                }
            });
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.set_title("STAR Clothing Manager");
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_info, quick::quick_launch, quick::quick_index,
            gta_installation, legacy::index_game, legacy::legacy_status,
            get_settings,
            save_settings,
            recent_projects,
            forget_recent,
            open_folder,
            server_plan, server_update, server_recover, server_interrupted,
            safe_plan, safe_stage, sync_links,
            sync_add_link,
            sync_remove_link,
            sync_status,
            sync_cancel,
            start_sync,
            create_project,
            open_project,
            close_project,
            project_info,
            rename_project,
            duplicate_project,
            list_backups,
            create_backup,
            restore_backup,
            start_import,
            start_validation,
            list_jobs,
            cancel_job,
            list_items,
            layer_store::layer_read, layer_store::layer_save, inspector::inspector_control, streaming_report,
            batch_thumbnails, set_cover, export_resources, resource_groups, get_annotation, save_annotations,
            list_outfits, write_outfit, export_outfit,
            get_item,
            set_item_label,
            list_textures,
            texture_formats,
            list_sources,
            remove_source,
            list_issues,
            issue_groups,
            file_path,
            studio_open,
            studio_close,
            studio_info,
            studio_preview,
            preview::clothing_texture_view,
            preview::clothing_texture_metadata,
            preview::open_clothing_preview,
            preview::clothing_model_info,
            preview::clothing_model_geometry,
            preview::freemode, preview::freemode_skeleton, preview::static_crossings,
            preview::clothing_model_textures,
            preview::clothing_thumbnail,
            preview::regenerate_thumbnails,
            preview::save_preview_png,
            preview::marketing_read,
            preview::marketing_save,
            preview::marketing_export,
            preview::ymt_compare,
            preview::ymt_convert,
            studio_add,
            studio_composite,
            studio_replace,
            studio_recompress,
            studio_rename,
            studio_remove,
            studio_undo,
            studio_export,
            studio_save,
            start_convert,
            stage_textures,
            stage_design,
            read_image,
            preview_generated,
            stage_generated,
            plan_merge,
            plan_request,
            scan_sources,
            expand_sources,
            find_packs,
            export_mapping,
            pack_info,
            plan_add_textures,
            start_merge,
            merge_history,
            build_testkit,
            undo_merge,
            plan_fixes,
            start_fixes,
            fix_history,
            start_undo_fixes,
            variant_target_for_item,
            variant_info,
            plan_variants,
            start_variants,
            set_variant_labels,
            change_history,
            start_undo_change,
            export_report,
            watch_status,
            mcp_status,
            mcp_tools,
            mcp_audit,
            mcp_live,
            mcp_live_answer,
            mcp_generate_token,
            mcp_client_configs,
            mcp_close_session,
            mcp_test,
            updater::update_versions, updater::update_switch, updater::update_channel,
            update_status,
            update_check,
            update_install,
            update_set_prefs
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(move |app,event| {
            if matches!(event,tauri::RunEvent::Exit) {
                if let Some(dir)=isolated.take() {
                    let _=app.state::<AppState>().engine.close_project();
                    drop(dir);
                }
            }
        });
}

#[cfg(test)]
mod tests {
    #[test]
    fn save_filters_need_big_sur() {
        for old in ["10.13.6\n", "10.15.7", ""] {
            assert!(!super::has_uniform_types(old), "{old}");
        }
        for new in ["10.16", "11.0\n", "26.1"] {
            assert!(super::has_uniform_types(new), "{new}");
        }
    }

    #[test]
    fn accent_colours_are_hex() {
        for i in -1..=6 {
            let c = super::mac_accent(i).unwrap();
            assert!(c.len() == 7 && u32::from_str_radix(&c[1..], 16).is_ok());
        }
        assert!(super::mac_accent(7).is_none());
    }
}
