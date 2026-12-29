//! Tool definitions. Each tool validates its arguments against its schema
//! (done by the server), then calls existing engine / core functions.
//! Only functions that exist in the core are registered.

use crate::schema::{arr, bool_, en, int, obj, s};
use crate::CallCtx;
use base64::Engine as _;
use clothing_core::catalog::{ItemFilter, TextureFilter};
use clothing_core::fixes::{FixLevel, FixPlan};
use clothing_core::merge::{MergePlan, MergeRequest, PackOptions, Selection};
use clothing_core::settings::McpPermission;
use clothing_core::variants::{VariantPlan, VariantRequest, VariantSource};
use clothing_core::{inspect, CoreError};
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

pub type Handler = fn(&CallCtx, &Value) -> Result<ToolOutput, String>;

pub struct ToolDef {
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub level: McpPermission,
    pub read_only: bool,
    pub destructive: bool,
    pub input_schema: Value,
    pub handler: Handler,
}

pub enum PlanPayload {
    SafeSync(String,String,String,bool),
    Inspector(Value),
    Outfit(String,clothing_core::outfits::Outfit),
    Fix(Box<FixPlan>),
    Variants {
        plan: Box<VariantPlan>,
        labels: Vec<Option<String>>,
    },
    Merge(Box<MergePlan>),
    Undo {
        source: String,
        dir: String,
    },
    RestoreBackup {
        file: String,
    },
}

pub struct ToolOutput {
    pub data: Value,
    pub images: Vec<(Vec<u8>, String)>,
}

const MAX_TEXT: usize = 200_000;

impl ToolOutput {
    pub fn json(data: Value) -> Self {
        Self {
            data,
            images: Vec::new(),
        }
    }
    pub fn into_result(self) -> Value {
        let structured = if self.data.is_object() {
            self.data.clone()
        } else {
            json!({ "result": self.data })
        };
        let mut text = serde_json::to_string_pretty(&structured).unwrap_or_default();
        if text.len() > MAX_TEXT {
            let mut cut = MAX_TEXT;
            while !text.is_char_boundary(cut) {
                cut -= 1;
            }
            text.truncate(cut);
            text.push_str("\n… (gekürzt – bitte mit offset/limit oder Filtern genauer abfragen)");
        }
        let mut content = vec![json!({ "type": "text", "text": text })];
        for (png, caption) in self.images {
            content.push(json!({ "type": "text", "text": caption }));
            content.push(json!({ "type": "image", "data": base64::engine::general_purpose::STANDARD.encode(png), "mimeType": "image/png" }));
        }
        json!({ "content": content, "structuredContent": structured, "isError": false })
    }
}

type R = Result<ToolOutput, String>;

fn err(e: CoreError) -> String {
    match e {
        CoreError::NoProject => "Es ist kein Projekt geöffnet. Mit list_projects und open_project ein Projekt öffnen (oder create_project).".into(),
        other => other.to_string(),
    }
}
fn ok<T: serde::Serialize>(v: T) -> R {
    Ok(ToolOutput::json(
        serde_json::to_value(v).map_err(|e| e.to_string())?,
    ))
}

fn a_str<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a.get(k).and_then(Value::as_str)
}
fn a_i64(a: &Value, k: &str) -> Option<i64> {
    a.get(k).and_then(Value::as_i64)
}
fn a_bool(a: &Value, k: &str, d: bool) -> bool {
    a.get(k).and_then(Value::as_bool).unwrap_or(d)
}
fn req_str<'a>(a: &'a Value, k: &str) -> Result<&'a str, String> {
    a_str(a, k).ok_or_else(|| format!("{k} fehlt"))
}
fn page(a: &Value) -> (i64, i64) {
    (
        a_i64(a, "offset").unwrap_or(0).max(0),
        a_i64(a, "limit").unwrap_or(50).clamp(1, 200),
    )
}
fn paged<T: serde::Serialize>(p: clothing_core::catalog::Page<T>, limit: i64) -> R {
    let n = p.rows.len() as i64;
    let next = (p.offset + n < p.total).then_some(p.offset + n);
    let _ = limit;
    ok(
        json!({ "total": p.total, "offset": p.offset, "count": n, "nextOffset": next, "rows": p.rows }),
    )
}

fn paging_props() -> Vec<(&'static str, Value)> {
    vec![
        ("offset", int("Erster Eintrag (Standard 0)", 0, i64::MAX)),
        ("limit", int("Anzahl (Standard 50, höchstens 200)", 1, 200)),
    ]
}
fn props(list: Vec<(&'static str, Value)>) -> Value {
    Value::Object(list.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

// ---------------------------------------------------------------- paths

fn key(p: &Path) -> String {
    clothing_core::txn::key(&p.display().to_string())
}

/// Folders the assistant may use: projects folder, released folders, the open
/// project and its sources, recent projects, the private staging folder.
pub fn allowed_roots(e: &clothing_core::Engine) -> Vec<PathBuf> {
    let s = e.settings();
    let mut v: Vec<PathBuf> = vec![e.default_projects_dir(), e.paths().data_dir.join("staging")];
    v.extend(s.mcp.allowed_folders.iter().map(PathBuf::from));
    v.extend(
        e.recent_projects()
            .into_iter()
            .map(|r| PathBuf::from(r.entry.path)),
    );
    if let Ok(p) = e.current() {
        v.push(p.root.clone());
        if let Ok(src) = p
            .conn()
            .and_then(|c| clothing_core::catalog::list_sources(&c))
        {
            v.extend(src.into_iter().map(|s| PathBuf::from(s.root_path)));
        }
    }
    v
}

/// Resolve and check a path argument.
fn check_path(ctx: &CallCtx, p: &str) -> Result<PathBuf, String> {
    let raw = PathBuf::from(p);
    if !raw.is_absolute() {
        return Err(format!("{p}: bitte einen absoluten Pfad angeben"));
    }
    if raw.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(format!("{p}: „..“ ist in Pfaden nicht erlaubt"));
    }
    let abs = std::path::absolute(&raw).map_err(|e| e.to_string())?;
    let k = key(&abs);
    let allowed = allowed_roots(&ctx.server.engine);
    if allowed.iter().any(|r| {
        let rk = key(r);
        k == rk || k.starts_with(&format!("{rk}\\"))
    }) {
        Ok(abs)
    } else {
        Err(format!(
            "{p} liegt außerhalb der freigegebenen Ordner. Freigegeben sind der Projektordner, die Quellordner des geöffneten Projekts und die in der App unter Integrationen → MCP freigegebenen Ordner."
        ))
    }
}

// ---------------------------------------------------------------- jobs

fn job_json(j: &clothing_core::jobs::JobInfo) -> Value {
    serde_json::to_value(j).unwrap_or(Value::Null)
}

/// Wait for a job (progress notifications, cancellation, timeout).
fn wait_job(ctx: &CallCtx, id: u64, timeout_s: u64) -> R {
    let jobs = &ctx.server.engine.jobs;
    let start = Instant::now();
    let mut last = (u64::MAX, String::new());
    loop {
        let j = jobs
            .get(id)
            .ok_or_else(|| format!("Aufgabe {id} unbekannt"))?;
        if j.status != clothing_core::jobs::JobStatus::Running {
            let failed = j.status == clothing_core::jobs::JobStatus::Failed;
            let mut v = job_json(&j);
            if failed {
                v["hint"] = json!("Die Aufgabe ist fehlgeschlagen; Details in error. Es wurde nichts als erfolgreich gemeldet.");
            }
            return ok(json!({ "job": v, "finished": true }));
        }
        if ctx.cancelled() {
            jobs.cancel(id);
        }
        if (j.done, j.phase.clone()) != last {
            ctx.progress(j.done, j.total, &j.phase);
            last = (j.done, j.phase.clone());
        }
        if start.elapsed().as_secs() >= timeout_s {
            return ok(
                json!({ "job": job_json(&j), "finished": false, "hint": "Läuft noch – mit wait_for_job oder get_job_status weiter verfolgen." }),
            );
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

fn started(ctx: &CallCtx, id: Result<u64, CoreError>, a: &Value) -> R {
    let id = id.map_err(err)?;
    if a_bool(a, "wait", true) {
        wait_job(
            ctx,
            id,
            a_i64(a, "timeoutSeconds").unwrap_or(600).clamp(1, 3600) as u64,
        )
    } else {
        ok(json!({ "jobId": id, "finished": false }))
    }
}

fn wait_props() -> Vec<(&'static str, Value)> {
    vec![
        (
            "wait",
            bool_("Auf das Ende warten (Standard true). false = sofort mit jobId zurückkehren."),
        ),
        (
            "timeoutSeconds",
            int("Maximale Wartezeit (Standard 600)", 1, 3600),
        ),
    ]
}

// ---------------------------------------------------------------- plans

fn plan_reply(
    ctx: &CallCtx,
    kind: &str,
    destructive: bool,
    payload: PlanPayload,
    summary: Value,
    errors: &[String],
    apply_tool: &str,
) -> R {
    if !errors.is_empty() {
        return ok(json!({ "executable": false, "errors": errors, "summary": summary }));
    }
    let (id, token) = ctx.server.store_plan(kind, destructive, payload);
    let level_ok = !destructive || ctx.server.permission() >= McpPermission::Full;
    ok(json!({
        "executable": level_ok,
        "planId": id,
        "confirmationToken": token,
        "destructive": destructive,
        "applyWith": apply_tool,
        "summary": summary,
        "note": if level_ok {
            "Zeige dem Nutzer diese Zusammenfassung und führe den Plan erst nach seiner Zustimmung aus. Der Plan ist 30 Minuten gültig; ändern sich Dateien vorher, wird die Ausführung abgelehnt."
        } else {
            "Destruktiver Plan: Ausführung erst mit der Berechtigung „Erweiterter Zugriff“ möglich (Einstellung in der App)."
        },
    }))
}

fn apply_payload(ctx: &CallCtx, p: crate::StoredPlan, a: &Value) -> R {
    let e = &ctx.server.engine;
    let id = match p.payload {
        PlanPayload::SafeSync(root,id,digest,probe)=>{
            let project=e.current().map_err(err)?;
            if root!=project.root.display().to_string(){return Err("Projekt gewechselt".into())}
            let link=clothing_core::sync::find(&project.root,&id).map_err(err)?;
            if probe{return ok(json!({"hardlinks":clothing_core::deploy::probe_link(&link)?}))}
            return ok(clothing_core::deploy::stage(&link,&[],&digest,&clothing_core::jobs::JobCtx::detached())?)
        }
        PlanPayload::Inspector(plan) => return ok(crate::inspector::submit(e, plan)?),
        PlanPayload::Outfit(project,doc) => {
            let current=e.current().map_err(err)?;
            let id=clothing_core::outfits::write(&current,&project,None,0,Some(&doc)).map_err(err)?;
            return ok(json!({"id":id,"finished":true}));
        }
        PlanPayload::Fix(plan) => e.start_fixes(*plan),
        PlanPayload::Variants { plan, labels } => e.start_variants(*plan, labels),
        PlanPayload::Merge(plan) => e.start_merge(*plan),
        PlanPayload::Undo { source, dir } => match source.as_str() {
            "fix" => e.start_undo_fixes(&dir),
            "merge" => {
                let r = e.undo_merge(&dir).map_err(err)?;
                return ok(json!({ "finished": true, "undo": r }));
            }
            _ => e.start_undo_change(&dir),
        },
        PlanPayload::RestoreBackup { file } => {
            let info = e.restore_backup(&file).map_err(err)?;
            return ok(json!({ "finished": true, "project": info }));
        }
    };
    started(ctx, id, a)
}

fn apply_props() -> Value {
    obj(
        props(
            [
                ("planId", s("planId aus der Vorschau")),
                (
                    "confirmationToken",
                    s("confirmationToken aus derselben Vorschau"),
                ),
            ]
            .into_iter()
            .chain(wait_props())
            .collect(),
        ),
        &["planId", "confirmationToken"],
    )
}

fn apply_kinds(ctx: &CallCtx, a: &Value, kinds: &[&str]) -> R {
    let p = ctx.server.take_plan(
        req_str(a, "planId")?,
        req_str(a, "confirmationToken")?,
        kinds,
    )?;
    apply_payload(ctx, p, a)
}

// ---------------------------------------------------------------- tool impls

fn t_app_info(ctx: &CallCtx, _a: &Value) -> R {
    let e = &ctx.server.engine;
    ok(json!({
        "name": "STAR Clothing Manager",
        "version": env!("CARGO_PKG_VERSION"),
        "host": ctx.server.host,
        "dataDir": e.paths().data_dir,
        "logsDir": e.paths().logs_dir(),
        "protocolVersions": crate::SUPPORTED_VERSIONS,
        "permission": ctx.server.permission(),
        "projectOpen": e.current().is_ok(),
        "validationNote": "Alle Funktionen sind technisch implementiert und automatisiert getestet, aber noch nicht im Spiel bestätigt.",
    }))
}

fn t_capabilities(ctx: &CallCtx, _a: &Value) -> R {
    let level = ctx.server.permission();
    let available: Vec<&str> = ctx
        .server
        .tool_defs()
        .iter()
        .filter(|t| t.level <= level)
        .map(|t| t.name)
        .collect();
    let locked: Vec<Value> = ctx
        .server
        .tool_defs()
        .iter()
        .filter(|t| t.level > level)
        .map(|t| json!({ "tool": t.name, "needs": t.level }))
        .collect();
    ok(json!({
        "permission": level,
        "permissionName": crate::level_name(level),
        "allowedFolders": allowed_roots(&ctx.server.engine),
        "tools": available,
        "lockedTools": locked,
        "features": {
            "binaryYmtEdit": true, "xmlYmtRead": true, "xmlYmtWrite": true,
            "variantManagement": true, "autoFix": true, "texturePreview": true, "beforeAfterPreview": true,
            "resourceExplorer": false, "resourceSplit": false, "zipExport": false,
            "render3d": false, "characterPreview": "static-open-rpf7-or-loose", "clippingAnalysis": false,
        },
        "note": "Funktionen mit false sind noch nicht implementiert und daher nicht als Werkzeuge registriert.",
    }))
}

fn t_formats(_ctx: &CallCtx, _a: &Value) -> R {
    ok(json!({
        "read": {
            ".ydd": "Kleidungsmodell (RSC7) – Kopf/Version/Größe, kein vollständiger Modell-Reader",
            ".ytd": "Texture Dictionary (RSC7) – vollständig, alle Mip-Stufen",
            ".yld": "Cloth-Physik (RSC7) – Kopf/Version",
            ".ymt": "CPedVariationInfo – binär und XML vollständig",
            ".meta": "ShopPedApparel / weitere Metadaten",
            "fxmanifest.lua / __resource.lua": "Manifest",
        },
        "write": { ".ytd": "ja (eigener Writer)", ".ymt": "binär und XML", ".meta": "Shop-Meta", "fxmanifest.lua": "ja" },
        "imageImport": ["png", "jpg", "jpeg", "tga", "bmp", "webp", "dds"],
        "textureFormats": ["DXT1/BC1", "DXT3", "DXT5/BC3", "ATI1/BC4", "ATI2/BC5", "BC7", "A8R8G8B8", "A1R5G5B5", "R5G6B5", "L8", "A8"],
        "encode": ["DXT1", "DXT5", "ATI2", "BC7", "A8R8G8B8"],
        "export": ["png", "dds", "ytd"],
    }))
}

fn t_diagnose(ctx: &CallCtx, _a: &Value) -> R {
    let e = &ctx.server.engine;
    let project = e.project_info().ok().flatten();
    let running: Vec<Value> = e
        .jobs
        .list()
        .into_iter()
        .filter(|j| j.status == clothing_core::jobs::JobStatus::Running)
        .map(|j| job_json(&j))
        .collect();
    let s = e.settings();
    ok(json!({
        "ok": true,
        "server": { "host": ctx.server.host, "pid": std::process::id(), "sessions": ctx.server.sessions().len() },
        "session": ctx.session,
        "permission": ctx.server.permission(),
        "project": project,
        "runningJobs": running,
        "http": { "enabled": s.mcp.http_enabled, "port": s.mcp.port, "network": s.mcp.allow_network, "tokenRequired": s.mcp.require_token || s.mcp.allow_network },
        "dataDirWritable": std::fs::metadata(&e.paths().data_dir).map(|m| !m.permissions().readonly()).unwrap_or(false),
    }))
}

fn t_logs(ctx: &CallCtx, a: &Value) -> R {
    let dir = ctx.server.engine.paths().logs_dir();
    let n = a_i64(a, "lines").unwrap_or(100).clamp(1, 1000) as usize;
    let filter = a_str(a, "contains").map(str::to_ascii_lowercase);
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    files.sort_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
    let mut lines: Vec<String> = Vec::new();
    for f in files.iter().rev().take(3) {
        let text = std::fs::read_to_string(f).unwrap_or_default();
        for l in text.lines().rev() {
            if filter
                .as_ref()
                .map(|x| l.to_ascii_lowercase().contains(x))
                .unwrap_or(true)
            {
                lines.push(l.to_string());
                if lines.len() >= n {
                    break;
                }
            }
        }
        if lines.len() >= n {
            break;
        }
    }
    lines.reverse();
    ok(json!({ "dir": dir, "lines": lines }))
}

fn t_list_projects(ctx: &CallCtx, _a: &Value) -> R {
    let e = &ctx.server.engine;
    let recent = e.recent_projects();
    let dir = e.default_projects_dir();
    let mut found = Vec::new();
    for d in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        if d.path()
            .join(clothing_core::project::PROJECT_FILE)
            .is_file()
        {
            found.push(d.path().display().to_string());
        }
    }
    ok(
        json!({ "current": e.project_info().ok().flatten(), "recent": recent, "projectsDir": dir, "inProjectsDir": found }),
    )
}

fn t_get_project(ctx: &CallCtx, _a: &Value) -> R {
    match ctx.server.engine.project_info().map_err(err)? {
        Some(p) => ok(p),
        None => Err(err(CoreError::NoProject)),
    }
}

fn t_project_stats(ctx: &CallCtx, _a: &Value) -> R {
    let e = &ctx.server.engine;
    let info = e
        .project_info()
        .map_err(err)?
        .ok_or_else(|| err(CoreError::NoProject))?;
    ok(json!({
        "project": info,
        "textureFormats": e.texture_formats().map_err(err)?,
        "issueGroups": e.issue_groups().map_err(err)?,
        "sources": e.list_sources().map_err(err)?.into_iter().map(|s| json!({ "id": s.id, "name": s.resource_name, "path": s.root_path, "files": s.files, "items": s.items, "bytes": s.bytes })).collect::<Vec<_>>(),
    }))
}

fn t_create_project(ctx: &CallCtx, a: &Value) -> R {
    let parent = match a_str(a, "parentDir") {
        Some(p) => Some(check_path(ctx, p)?.display().to_string()),
        None => None,
    };
    ok(ctx
        .server
        .engine
        .create_project(parent.as_deref(), req_str(a, "name")?)
        .map_err(err)?)
}

fn t_open_project(ctx: &CallCtx, a: &Value) -> R {
    let p = check_path(ctx, req_str(a, "path")?)?;
    let e = &ctx.server.engine;
    if e.jobs
        .list()
        .iter()
        .any(|j| j.status == clothing_core::jobs::JobStatus::Running)
    {
        return Err(
            "Es läuft noch eine Aufgabe – das Projekt kann erst danach gewechselt werden.".into(),
        );
    }
    ok(e.open_project(&p.display().to_string()).map_err(err)?)
}

fn t_close_project(ctx: &CallCtx, _a: &Value) -> R {
    ctx.server.engine.close_project().map_err(err)?;
    ok(json!({ "closed": true }))
}

fn t_get_settings(ctx: &CallCtx, _a: &Value) -> R {
    let mut s = serde_json::to_value(ctx.server.engine.settings()).map_err(|e| e.to_string())?;
    if let Some(m) = s.get_mut("mcp") {
        m["token"] = json!(if m["token"].as_str().unwrap_or("").is_empty() {
            ""
        } else {
            "***"
        });
    }
    ok(s)
}

fn t_update_settings(ctx: &CallCtx, a: &Value) -> R {
    let e = &ctx.server.engine;
    let mut s = e.settings();
    if let Some(v) = a_i64(a, "maxTextureSize") {
        s.max_texture_size = v as u32;
    }
    if let Some(v) = a_i64(a, "workerThreads") {
        s.worker_threads = v as usize;
    }
    if let Some(v) = a.get("watchSources").and_then(Value::as_bool) {
        s.watch_sources = v;
    }
    if let Some(v) = a_i64(a, "autoBackupHours") {
        s.auto_backup_hours = v as u32;
    }
    if let Some(v) = a_i64(a, "backupsToKeep") {
        s.backups_to_keep = v as usize;
    }
    if let Some(v) = a_str(a, "language") {
        s.language = v.into();
    }
    let s = e.update_settings(s).map_err(err)?;
    ok(
        json!({ "maxTextureSize": s.max_texture_size, "workerThreads": s.worker_threads, "watchSources": s.watch_sources, "autoBackupHours": s.auto_backup_hours, "backupsToKeep": s.backups_to_keep, "language": s.language, "note": "MCP-Einstellungen (Berechtigungen, Ordner) lassen sich nur in der App ändern." }),
    )
}

fn t_list_backups(ctx: &CallCtx, _a: &Value) -> R {
    ok(json!({ "backups": ctx.server.engine.list_backups().map_err(err)? }))
}
fn t_create_backup(ctx: &CallCtx, _a: &Value) -> R {
    ok(ctx.server.engine.create_backup().map_err(err)?)
}
fn t_preview_restore(ctx: &CallCtx, a: &Value) -> R {
    let file = req_str(a, "fileName")?;
    let list = ctx.server.engine.list_backups().map_err(err)?;
    let b = list
        .iter()
        .find(|b| b.file_name == file)
        .ok_or_else(|| format!("Sicherung {file} gibt es nicht"))?;
    let summary = json!({ "restore": b, "effect": "Die Projektdatenbank wird durch diese Sicherung ersetzt (vorher wird automatisch eine Sicherung des aktuellen Stands angelegt). Pack-Dateien bleiben unverändert." });
    plan_reply(
        ctx,
        "restoreBackup",
        true,
        PlanPayload::RestoreBackup { file: file.into() },
        summary,
        &[],
        "apply_plan",
    )
}

fn item_filter(a: &Value) -> ItemFilter {
    ItemFilter {
        search: a_str(a, "search").map(str::to_string),
        gender: a_str(a, "gender").map(str::to_string),
        kind: a_str(a, "kind").map(str::to_string),
        slot_code: a_str(a, "slot").map(str::to_string),
        source_id: a_i64(a, "resourceId"),
        collection:a_str(a,"collection").map(str::to_string),
        order:a_str(a,"order").map(str::to_string),
        with_issues: a_bool(a, "onlyWithIssues", false),
    }
}

fn t_export_resources(ctx:&CallCtx,a:&Value)->R{
 let p=ctx.server.engine.current().map_err(err)?;
 let ids:Vec<i64>=serde_json::from_value(a["resources"].clone()).map_err(|e|e.to_string())?;
 let out=check_path(ctx,req_str(a,"outputPath")?)?;
 let count=clothing_core::archive::export(&p,&ids,&out).map_err(err)?;
 ok(json!({"written":out,"files":count}))
}
fn t_groups(ctx:&CallCtx,a:&Value)->R{
 let c=ctx.server.engine.current().map_err(err)?.conn().map_err(err)?;
 let groups=clothing_core::catalog::resource_groups(&c,a_i64(a,"resourceId").ok_or("resourceId")?).map_err(err)?;
 let (offset,limit)=page(a);
 let total=groups.len();
 let rows:Vec<_>=groups.into_iter().skip(offset as usize).take(limit as usize).collect();
 ok(json!({"total":total,"offset":offset,"rows":rows}))
}
fn t_list_clothing(ctx: &CallCtx, a: &Value) -> R {
    let (o, l) = page(a);
    paged(
        ctx.server
            .engine
            .list_items(&item_filter(a), o, l)
            .map_err(err)?,
        l,
    )
}

fn t_get_clothing(ctx: &CallCtx, a: &Value) -> R {
    let e = &ctx.server.engine;
    let id = a_i64(a, "itemId").ok_or("itemId fehlt")?;
    let d = e.get_item(id).map_err(err)?;
    let variants = e
        .variant_target_for_item(id)
        .ok()
        .and_then(|t| e.variant_info(&t).ok());
    let conn=e.current().map_err(err)?.conn().map_err(err)?;
    let annotation=clothing_core::organization::get(&conn,id).map_err(err)?;
    ok(json!({ "item": d, "variants": variants, "annotation":annotation }))
}

fn t_annotate(ctx:&CallCtx,a:&Value)->R{
    let conn=ctx.server.engine.current().map_err(err)?.conn().map_err(err)?;
    let doc=serde_json::from_value(a["annotation"].clone()).map_err(|e|e.to_string())?;
    let result=clothing_core::organization::save(&conn,vec![(item_id(a)?,doc)]).map_err(err)?;
    ok(json!({"annotation":result[0]}))
}

fn t_rename_clothing(ctx: &CallCtx, a: &Value) -> R {
    let id = a_i64(a, "itemId").ok_or("itemId fehlt")?;
    let label = a_str(a, "label").map(str::trim).filter(|s| !s.is_empty());
    ctx.server.engine.set_item_label(id, label).map_err(err)?;
    ok(
        json!({ "itemId": id, "label": label, "note": "Anzeigename im Projekt gesetzt; Dateinamen und IDs bleiben unverändert." }),
    )
}

fn t_import(ctx: &CallCtx, a: &Value) -> R {
    let paths: Vec<String> = a["paths"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .map(|p| check_path(ctx, p).map(|x| x.display().to_string()))
        .collect::<Result<_, _>>()?;
    let r = ctx.server.engine.start_import(paths);
    started(ctx, r, a)
}

fn t_validate(ctx: &CallCtx, a: &Value) -> R {
    let r = ctx.server.engine.start_validation();
    started(ctx, r, a)
}

fn t_list_resources(ctx: &CallCtx, _a: &Value) -> R {
    ok(json!({ "resources": ctx.server.engine.list_sources().map_err(err)? }))
}

fn source_root(ctx: &CallCtx, a: &Value) -> Result<String, String> {
    let id = a_i64(a, "resourceId").ok_or("resourceId fehlt")?;
    ctx.server
        .engine
        .list_sources()
        .map_err(err)?
        .into_iter()
        .find(|s| s.id == id)
        .map(|s| s.root_path)
        .ok_or_else(|| format!("Resource {id} gibt es im Projekt nicht"))
}

fn t_get_resource(ctx: &CallCtx, a: &Value) -> R {
    let id = a_i64(a, "resourceId").ok_or("resourceId fehlt")?;
    let src = ctx
        .server
        .engine
        .list_sources()
        .map_err(err)?
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| format!("Resource {id} gibt es nicht"))?;
    let (collections, errors) = ctx.server.engine.pack_info(&src.root_path).map_err(err)?;
    ok(json!({ "resource": src, "collections": collections, "ymtErrors": errors }))
}

fn t_list_collections(ctx: &CallCtx, a: &Value) -> R {
    let roots: Vec<String> = match a_i64(a, "resourceId") {
        Some(_) => vec![source_root(ctx, a)?],
        None => ctx
            .server
            .engine
            .list_sources()
            .map_err(err)?
            .into_iter()
            .map(|s| s.root_path)
            .collect(),
    };
    let mut out = Vec::new();
    for r in roots {
        let (c, e) = ctx.server.engine.pack_info(&r).map_err(err)?;
        out.push(json!({ "resource": r, "collections": c, "ymtErrors": e }));
    }
    ok(json!({ "resources": out }))
}

fn t_read_ymt(ctx: &CallCtx, a: &Value) -> R {
    let p = check_path(ctx, req_str(a, "path")?)?;
    ok(inspect::ymt_details(&p, a_str(a, "slot")).map_err(err)?)
}

fn t_compare_ymt(ctx: &CallCtx, a: &Value) -> R {
    let left = check_path(ctx, req_str(a, "left")?)?;
    let right = check_path(ctx, req_str(a, "right")?)?;
    let mut r = inspect::ymt_compare(&left, &right).map_err(err)?;
    let differences = r.entries.len();
    r.entries.truncate(a_i64(a, "limit").unwrap_or(200).clamp(1, 1000) as usize);
    ok(json!({ "differences": differences, "comparison": r }))
}

fn t_convert_ymt(ctx: &CallCtx, a: &Value) -> R {
    let path = check_path(ctx, req_str(a, "path")?)?;
    let out = check_path(ctx, req_str(a, "outputPath")?)?;
    let format = inspect::ymt_convert(&path, &out).map_err(err)?;
    ok(json!({ "written": out, "format": format }))
}

fn t_validate_ymt(ctx: &CallCtx, a: &Value) -> R {
    let p = check_path(ctx, req_str(a, "path")?)?;
    let d = inspect::ymt_details(&p, None).map_err(err)?;
    let mut problems = Vec::new();
    if let (Ok(project), Some(g), Some(c)) = (ctx.server.engine.current(), &d.gender, &d.collection)
    {
        let conn = project.conn().map_err(err)?;
        for slot in &d.slots {
            for dr in &slot.drawables {
                let n: Option<i64> = conn
                    .query_row(
                        "SELECT texture_count FROM items WHERE gender = ?1 AND lower(collection) = lower(?2) AND kind = ?3 AND slot_index = ?4 AND drawable = ?5",
                        clothing_core::rusqlite::params![g, c, slot.kind.as_str(), slot.slot_index, dr.index as i64],
                        |r| r.get(0),
                    )
                    .ok();
                match n {
                    None => problems.push(format!(
                        "{} {:03}: in der YMT, aber keine Dateien im Projekt",
                        slot.code, dr.index
                    )),
                    Some(n) if n as usize != dr.textures.len() => problems.push(format!(
                        "{} {:03}: YMT nennt {} Texturen, im Projekt liegen {n}",
                        slot.code,
                        dr.index,
                        dr.textures.len()
                    )),
                    _ => {}
                }
            }
        }
    } else {
        problems.push(
            "Abgleich mit den Dateien nur mit geöffnetem Projekt möglich, das den Pack enthält."
                .into(),
        );
    }
    ok(
        json!({ "path": d.path, "format": d.format, "parsed": true, "components": d.component_count, "props": d.prop_count, "problems": problems }),
    )
}

fn tex_filter(a: &Value) -> TextureFilter {
    TextureFilter {
        search: a_str(a, "search").map(str::to_string),
        format: a_str(a, "format").map(str::to_string),
        problem: a_str(a, "problem").map(str::to_string),
        max_size: a_i64(a, "minEdge"),
        ..Default::default()
    }
}

fn t_list_textures(ctx: &CallCtx, a: &Value) -> R {
    let (o, l) = page(a);
    paged(
        ctx.server
            .engine
            .list_textures(&tex_filter(a), o, l)
            .map_err(err)?,
        l,
    )
}

fn file_by_id(ctx: &CallCtx, id: i64) -> Result<PathBuf, String> {
    Ok(PathBuf::from(ctx.server.engine.file_path(id).map_err(err)?))
}

fn t_get_texture(ctx: &CallCtx, a: &Value) -> R {
    let id = a_i64(a, "fileId").ok_or("fileId fehlt")?;
    let p = ctx.server.engine.current().map_err(err)?;
    let conn = p.conn().map_err(err)?;
    let f = clothing_core::catalog::get_file(&conn, id).map_err(err)?;
    let mut st = conn.prepare("SELECT idx, name, width, height, format, compressed, levels, data_size FROM ytd_textures WHERE file_id = ?1 ORDER BY idx").map_err(|e| e.to_string())?;
    let tex: Vec<Value> = st
        .query_map([id], |r| {
            Ok(json!({ "index": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "width": r.get::<_, i64>(2)?, "height": r.get::<_, i64>(3)?, "format": r.get::<_, String>(4)?, "compressed": r.get::<_, bool>(5)?, "mipLevels": r.get::<_, i64>(6)?, "dataSize": r.get::<_, Option<i64>>(7)? }))
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    ok(json!({ "file": f, "textures": tex }))
}

fn t_preview(ctx: &CallCtx, a: &Value) -> R {
    let path = match (a_i64(a, "fileId"), a_str(a, "path")) {
        (Some(id), _) => file_by_id(ctx, id)?,
        (None, Some(p)) => check_path(ctx, p)?,
        _ => return Err("fileId oder path angeben".into()),
    };
    let idx = a_i64(a, "textureIndex").unwrap_or(0) as usize;
    let pv = inspect::texture_view(&path, idx, a_i64(a, "mip").unwrap_or(0) as u8,
        a_str(a, "channel").unwrap_or("rgba"), Some(a_i64(a, "maxEdge").unwrap_or(512) as u32))
        .map_err(err)?;
    let caption = format!(
        "{} [{}] {}×{} {} · {} Mips",
        path.file_name().unwrap_or_default().to_string_lossy(),
        pv.name,
        pv.width,
        pv.height,
        pv.format,
        pv.levels
    );
    Ok(ToolOutput {
        data: json!({ "file": path, "name": pv.name, "width": pv.width, "height": pv.height, "format": pv.format, "mipLevels": pv.levels, "textureIndex": idx, "texturesInFile": pv.texture_count }),
        images: vec![(pv.png, caption)],
    })
}


fn model_id(ctx: &CallCtx, a: &Value) -> Result<i64, String> {
    if let Some(id) = a_i64(a, "fileId") { return Ok(id); }
    let id = a_i64(a, "itemId").ok_or("fileId oder itemId angeben")?;
    let item = ctx.server.engine.get_item(id).map_err(err)?;
    item.drawables.first().map(|f| f.id).ok_or("Das Kleidungsstück enthält kein YDD.".into())
}

fn t_model_info(ctx: &CallCtx, a: &Value) -> R {
    let file = model_id(ctx, a)?;
    ok(json!({ "fileId": file, "drawables": ctx.server.engine.model_info(file).map_err(err)?, "limitations": clothing_core::preview::SHADER_LIMIT }))
}

fn t_model_render(ctx: &CallCtx, a: &Value) -> R {
    let file = model_id(ctx, a)?;
    let drawable = a_i64(a, "drawable").unwrap_or(0).clamp(0, 65535) as usize;
    let variant = a_i64(a, "variantFileId");
    let view = a_str(a, "view").unwrap_or("front");
    let lod = a_str(a, "lod");
    let edge = a_i64(a, "maxEdge").unwrap_or(512).clamp(64, 1024) as u32;
    let image = ctx.server.engine.render_model(file, drawable, lod, variant, view, edge).map_err(err)?;
    Ok(ToolOutput { data: json!({
        "fileId": file, "drawable": drawable, "variantFileId": variant, "view": view, "lod": image.lod,
        "triangles": image.triangles, "untexturedMeshes": image.untextured_meshes, "warnings": image.warnings,
        "limitations": clothing_core::preview::SHADER_LIMIT
    }), images: vec![(image.png, format!("YDD · {view}"))] })
}

fn t_render_variant(ctx: &CallCtx, a: &Value) -> R {
    a_i64(a, "variantFileId").ok_or("variantFileId fehlt")?;
    t_model_render(ctx, a)
}

fn t_batch_thumbnails(ctx: &CallCtx, a: &Value) -> R {
    let ids = serde_json::from_value(a["itemIds"].clone()).map_err(|e| e.to_string())?;
    let out = a_str(a, "outputDir").map(|d| check_path(ctx, d)).transpose()?;
    let job = ctx.server.engine.start_thumbnails(req_str(a,"projectId")?, ids,
        a_str(a, "mode").unwrap_or("auto").into(), a_bool(a,"variants",false), out);
    started(ctx, job, a)
}

#[path = "design_tool.rs"]
mod design_tool;
#[path = "layer_tools.rs"]
mod layer_tools;
include!("inspector_tools.rs");

fn t_model_rig(ctx: &CallCtx, a: &Value) -> R {
    ok(ctx.server.engine.rig_summary(a_i64(a,"fileId").ok_or("fileId")?).map_err(err)?)
}

fn t_rig(ctx: &CallCtx, a: &Value) -> R {
    let joints=ctx.server.engine.freemode_skeleton(req_str(a,"gender")?).map_err(err)?;
    ok(json!({"joints":joints}))
}

fn t_stream(ctx: &CallCtx, a: &Value) -> R {
    let out = a_str(a,"outputPath").map(|p|check_path(ctx,p)).transpose()?;
    started(ctx,ctx.server.engine.start_streaming(req_str(a,"projectId")?,a_i64(a,"resourceId").ok_or("resourceId")?,out),a)
}

fn t_set_cover(ctx: &CallCtx, a: &Value) -> R {
    let p = ctx.server.engine.current().map_err(err)?;
    let file = a_str(a, "path").map(|d| check_path(ctx, d)).transpose()?;
    if p.manifest().id != req_str(a,"projectId")? || a_bool(a,"clear",false) == file.is_some() {
        return Err("Projekt-ID prüfen und entweder path oder clear=true angeben".into());
    }
    clothing_core::preview::gallery::cover(&p, a_i64(a,"itemId").ok_or("itemId")?,
        req_str(a,"revision")?, file.as_deref()).map_err(err)?;
    ok(json!({"updated":true}))
}

fn t_clothing_thumbnail(ctx: &CallCtx, a: &Value) -> R {
    let id = a_i64(a, "itemId").ok_or("itemId fehlt")?;
    let variant = a_i64(a, "variantFileId");
    let engine = &ctx.server.engine;
    let thumb = engine.clothing_thumbnail(id, variant, a_str(a, "mode").unwrap_or("auto"), false, engine.settings().thumbnail_cache_mib).map_err(err)?;
    Ok(ToolOutput { data: json!({ "itemId": id, "variantFileId": variant, "kind": thumb.kind }), images: vec![(thumb.png, thumb.kind.into())] })
}

fn t_compare_texture_variations(ctx: &CallCtx, a: &Value) -> R {
    let get = |file_key, index_key| -> Result<inspect::TexturePreview, String> {
        let path = file_by_id(ctx, a_i64(a, file_key).ok_or_else(|| format!("{file_key} fehlt"))?)?;
        inspect::texture_view(&path, a_i64(a, index_key).unwrap_or(0).clamp(0, 4095) as usize,
            a_i64(a, "mip").unwrap_or(0).clamp(0, 15) as u8,
            a_str(a, "channel").unwrap_or("rgba"), Some(512)).map_err(err)
    };
    let left = get("leftFileId", "leftTextureIndex")?;
    let right = get("rightFileId", "rightTextureIndex")?;
    Ok(ToolOutput {
        data: json!({ "left": left.name, "right": right.name }),
        images: vec![(left.png, left.name), (right.png, right.name)],
    })
}

fn t_render_capabilities(_: &CallCtx, _: &Value) -> R {
    ok(json!({
        "formats": ["YDD RSC7 165", "YTD RSC7 13"], "imageFormat": "image/png",
        "views": ["front", "back", "left", "right", "top", "iso", "azimuth:elevation"],
        "lods": ["high", "medium", "low", "verylow"], "desktopRenderer": "WebGL 2",
        "mcpRenderer": "CPU", "characterPreview": false, "limitations": clothing_core::preview::SHADER_LIMIT,
    }))
}

fn model_preview_props() -> Vec<(&'static str, Value)> {
    vec![
        ("fileId", int("YDD-Datei-ID", 1, i64::MAX)),
        ("itemId", int("Kleidungsstück-ID (verwendet dessen erstes YDD)", 1, i64::MAX)),
        ("drawable", int("Drawable-Index", 0, 65535)),
        ("variantFileId", int("YTD-Datei-ID der Variante desselben Kleidungsstücks", 1, i64::MAX)),
        ("lod", en("LOD-Stufe (Standard: beste verfügbare)", &["high", "medium", "low", "verylow"])),
        ("view", s("front, back, left, right, top, iso oder Azimut:Elevation in Grad")),
        ("maxEdge", int("Bildgröße in Pixeln (Standard 512)", 64, 1024)),
    ]
}

fn t_export_texture(ctx: &CallCtx, a: &Value) -> R {
    let src = file_by_id(ctx, a_i64(a, "fileId").ok_or("fileId fehlt")?)?;
    let out = check_path(ctx, req_str(a, "outputPath")?)?;
    if out.exists() {
        return Err(format!(
            "{} existiert bereits – Exporte überschreiben keine Dateien.",
            out.display()
        ));
    }
    let idx = a_i64(a, "textureIndex").unwrap_or(0) as usize;
    let data = std::fs::read(&src).map_err(|e| e.to_string())?;
    let dict = clothing_core::gta_formats::ytd_write::Dictionary::read(&data)
        .map_err(|e| e.to_string())?;
    let t = dict
        .textures
        .get(idx)
        .ok_or("textureIndex außerhalb der Datei")?;
    let ext = out
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" => clothing_core::texture_tools::export_png(t, &out).map_err(|e| e.to_string())?,
        "dds" => clothing_core::fsutil::write_atomic(
            &out,
            &clothing_core::texture_tools::to_dds(t).map_err(|e| e.to_string())?,
        )
        .map_err(err)?,
        _ => return Err("outputPath muss auf .png oder .dds enden".into()),
    }
    ok(json!({ "written": out, "texture": t.name }))
}

fn encode_opts(a: &Value) -> clothing_core::texture_tools::EncodeOptions {
    let mut o = clothing_core::texture_tools::EncodeOptions::default();
    if let Some(p) = a_str(a, "profile") {
        if let Ok(p) = serde_json::from_value(json!(p)) {
            o.profile = p;
        }
    }
    if let Some(m) = a_i64(a, "maxEdge") {
        o.max_edge = Some(m as u32);
    }
    o
}

fn t_convert(ctx: &CallCtx, a: &Value) -> R {
    let files: Vec<String> = match (a.get("files").and_then(Value::as_array), a_str(a, "file")) {
        (Some(v), _) => v
            .iter()
            .filter_map(Value::as_str)
            .map(|p| check_path(ctx, p).map(|x| x.display().to_string()))
            .collect::<Result<_, _>>()?,
        (None, Some(f)) => vec![check_path(ctx, f)?.display().to_string()],
        _ => return Err("file oder files angeben".into()),
    };
    let out = check_path(ctx, req_str(a, "outputDir")?)?;
    let r = ctx
        .server
        .engine
        .start_convert(files, out.display().to_string(), encode_opts(a));
    started(ctx, r, a)
}

// ---- variants

fn variant_sources(
    ctx: &CallCtx,
    info: &clothing_core::variants::VariantInfo,
    items: &[Value],
) -> Result<Vec<VariantSource>, String> {
    let mut out = Vec::new();
    let mut images = Vec::new();
    for it in items {
        if let Some(l) = a_str(it, "existing") {
            let c = l
                .chars()
                .next()
                .ok_or("existing: Buchstabe fehlt")?
                .to_ascii_lowercase();
            if !info.variants.iter().any(|v| v.letter == c) {
                return Err(format!(
                    "Variante {c} gibt es nicht (vorhanden: {})",
                    info.variants
                        .iter()
                        .map(|v| v.letter.to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            out.push(VariantSource::Existing { letter: c });
        } else if let Some(f) = a_str(it, "file") {
            let p = check_path(ctx, f)?.display().to_string();
            if !p.to_ascii_lowercase().ends_with(".ytd") {
                images.push((out.len(), p.clone()));
            }
            out.push(VariantSource::File { path: p });
        } else {
            return Err("Jeder Eintrag braucht existing (Buchstabe) oder file (Pfad)".into());
        }
    }
    if !images.is_empty() {
        let files: Vec<String> = images.iter().map(|(_, p)| p.clone()).collect();
        let staged = ctx
            .server
            .engine
            .stage_textures(
                &files,
                &clothing_core::texture_tools::EncodeOptions::default(),
            )
            .map_err(err)?;
        for ((i, _), s) in images.iter().zip(staged) {
            out[*i] = VariantSource::File { path: s };
        }
    }
    Ok(out)
}

fn variant_plan(
    ctx: &CallCtx,
    item_id: i64,
    build: impl FnOnce(
        &clothing_core::variants::VariantInfo,
    ) -> Result<(Vec<Value>, Option<Vec<Option<String>>>), String>,
) -> R {
    let e = &ctx.server.engine;
    let target = e.variant_target_for_item(item_id).map_err(err)?;
    let info = e.variant_info(&target).map_err(err)?;
    let (items, labels) = build(&info)?;
    let sources = variant_sources(ctx, &info, &items)?;
    let plan = e
        .plan_variants(&VariantRequest {
            target,
            items: sources.clone(),
        })
        .map_err(err)?;
    let labels = labels.unwrap_or_else(|| {
        sources
            .iter()
            .map(|s| match s {
                VariantSource::Existing { letter } => info
                    .variants
                    .iter()
                    .find(|v| v.letter == *letter)
                    .and_then(|v| v.label.clone()),
                VariantSource::File { .. } => None,
            })
            .collect()
    });
    let destructive = !plan.index_changes.is_empty();
    let summary = json!({
        "item": item_id,
        "collection": plan.info.collection,
        "slot": plan.info.slot_code,
        "drawable": plan.info.target.drawable,
        "before": plan.info.variants.iter().map(|v| v.letter).collect::<String>(),
        "after": plan.rows,
        "indexChanges": plan.index_changes,
        "fileOperations": plan.ops.len(),
        "warnings": plan.warnings,
    });
    let errors = plan.errors.clone();
    plan_reply(
        ctx,
        "variants",
        destructive,
        PlanPayload::Variants {
            plan: Box::new(plan),
            labels,
        },
        summary,
        &errors,
        "apply_variant_change",
    )
}

fn existing_all(info: &clothing_core::variants::VariantInfo) -> Vec<Value> {
    info.variants
        .iter()
        .map(|v| json!({ "existing": v.letter.to_string() }))
        .collect()
}

fn item_id(a: &Value) -> Result<i64, String> {
    a_i64(a, "itemId").ok_or_else(|| "itemId fehlt".into())
}

fn letters(a: &Value, k: &str) -> Vec<char> {
    a.get(k)
        .and_then(Value::as_array)
        .map(|v| {
            v.iter()
                .filter_map(Value::as_str)
                .filter_map(|s| s.chars().next())
                .map(|c| c.to_ascii_lowercase())
                .collect()
        })
        .unwrap_or_default()
}

fn t_get_variants(ctx: &CallCtx, a: &Value) -> R {
    let e = &ctx.server.engine;
    let t = e.variant_target_for_item(item_id(a)?).map_err(err)?;
    ok(e.variant_info(&t).map_err(err)?)
}

fn t_preview_variant_change(ctx: &CallCtx, a: &Value) -> R {
    let items = a["variants"].as_array().cloned().unwrap_or_default();
    let labels = a
        .get("labels")
        .and_then(Value::as_array)
        .map(|v| v.iter().map(|x| x.as_str().map(str::to_string)).collect());
    variant_plan(ctx, item_id(a)?, |_| Ok((items, labels)))
}
fn t_preview_add_variation(ctx: &CallCtx, a: &Value) -> R {
    let files: Vec<Value> = a["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| json!({ "file": f }))
        .collect();
    variant_plan(ctx, item_id(a)?, |i| {
        Ok((existing_all(i).into_iter().chain(files).collect(), None))
    })
}
fn described(description: &str, properties: Value, required: &[&str]) -> Value {
    let mut o = obj(properties, required);
    o["description"] = json!(description);
    o
}
fn t_preview_generated(ctx: &CallCtx, a: &Value) -> R {
    use clothing_core::texstudio::generate;
    let mut recipe: generate::Recipe = serde_json::from_value(json!({
        "colors": a.get("colors").cloned().unwrap_or_else(|| json!([])), "only": a["only"], "logo": a["logo"]
    }))
    .map_err(|e| e.to_string())?;
    if let Some(logo) = &mut recipe.logo {
        logo.path = check_path(ctx, &logo.path)?.display().to_string();
    }
    let chosen = letters(a, "letters");
    let replace = a_bool(a, "replace", false);
    if replace && recipe.colors.len() > 1 {
        return Err("replace erlaubt höchstens eine Farbe".into());
    }
    let mut images = Vec::new();
    let mut out = variant_plan(ctx, item_id(a)?, |info| {
        let mut files = Vec::new();
        for c in &chosen {
            let v = info.variants.iter().find(|v| v.letter == *c);
            files.push(PathBuf::from(
                v.and_then(|v| v.file.as_deref())
                    .ok_or(format!("Variante {c} gibt es nicht"))?,
            ));
        }
        images = generate::preview(&files, &recipe).map_err(err)?;
        let new = ctx.server.engine.stage_generated(&files, &recipe).map_err(err)?;
        let mut items = existing_all(info);
        let mut labels: Vec<_> = info.variants.iter().map(|v| v.label.clone()).collect();
        for g in new {
            let item = json!({ "file": g.path });
            let i = info.variants.iter().position(|v| v.letter == chosen[g.source]).unwrap_or(0);
            let label = [info.variants[i].label.clone().unwrap_or_default(), g.label].join(" ");
            let label = Some(label.trim().to_string()).filter(|l| !l.is_empty());
            if replace {
                items[i] = item;
                labels[i] = label;
            } else {
                items.push(item);
                labels.push(label);
            }
        }
        Ok((items, Some(labels)))
    })?;
    out.images = images.into_iter().take(8).map(|png| (png, "Vorschau".into())).collect();
    Ok(out)
}
fn t_preview_delete_variation(ctx: &CallCtx, a: &Value) -> R {
    let del = letters(a, "letters");
    variant_plan(ctx, item_id(a)?, |i| {
        Ok((
            i.variants
                .iter()
                .filter(|v| !del.contains(&v.letter))
                .map(|v| json!({ "existing": v.letter.to_string() }))
                .collect(),
            None,
        ))
    })
}
fn t_preview_reorder(ctx: &CallCtx, a: &Value) -> R {
    let order = letters(a, "order");
    variant_plan(ctx, item_id(a)?, |i| {
        if order.len() != i.variants.len() {
            return Err(format!("order muss alle {} Varianten genau einmal enthalten (zum Löschen preview_delete_texture_variation verwenden)", i.variants.len()));
        }
        Ok((
            order
                .iter()
                .map(|c| json!({ "existing": c.to_string() }))
                .collect(),
            None,
        ))
    })
}
fn t_preview_duplicate(ctx: &CallCtx, a: &Value) -> R {
    let l = letters(a, "letters");
    variant_plan(ctx, item_id(a)?, |i| {
        Ok((
            existing_all(i)
                .into_iter()
                .chain(l.iter().map(|c| json!({ "existing": c.to_string() })))
                .collect(),
            None,
        ))
    })
}
fn t_preview_replace(ctx: &CallCtx, a: &Value) -> R {
    let l = req_str(a, "letter")?
        .chars()
        .next()
        .unwrap_or('?')
        .to_ascii_lowercase();
    let file = req_str(a, "file")?.to_string();
    variant_plan(ctx, item_id(a)?, |i| {
        if !i.variants.iter().any(|v| v.letter == l) {
            return Err(format!("Variante {l} gibt es nicht"));
        }
        Ok((
            i.variants
                .iter()
                .map(|v| {
                    if v.letter == l {
                        json!({ "file": file })
                    } else {
                        json!({ "existing": v.letter.to_string() })
                    }
                })
                .collect(),
            None,
        ))
    })
}
fn t_set_variant_labels(ctx: &CallCtx, a: &Value) -> R {
    let e = &ctx.server.engine;
    let t = e.variant_target_for_item(item_id(a)?).map_err(err)?;
    let labels: Vec<Option<String>> = a["labels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().map(str::to_string))
        .collect();
    e.set_variant_labels(&t, &labels).map_err(err)?;
    ok(e.variant_info(&t).map_err(err)?)
}

// ---- issues / fixes

fn t_get_errors(ctx: &CallCtx, a: &Value) -> R {
    let (o, l) = page(a);
    let e = &ctx.server.engine;
    let groups = e.issue_groups().map_err(err)?;
    let p = e
        .list_issues(a_i64(a, "severity"), a_str(a, "code"), o, l)
        .map_err(err)?;
    let n = p.rows.len() as i64;
    ok(json!({
        "severityNames": ["critical", "error", "warning", "optimization", "info"],
        "groups": groups,
        "total": p.total, "offset": p.offset, "count": n,
        "nextOffset": (p.offset + n < p.total).then_some(p.offset + n),
        "rows": p.rows,
    }))
}

fn t_error_details(ctx: &CallCtx, a: &Value) -> R {
    let p = ctx.server.engine.current().map_err(err)?;
    ok(inspect::issue_detail(
        &p.conn().map_err(err)?,
        a_i64(a, "issueId").ok_or("issueId fehlt")?,
    )
    .map_err(err)?)
}

fn t_duplicates(ctx: &CallCtx, a: &Value) -> R {
    let (o, l) = page(a);
    let p = ctx.server.engine.current().map_err(err)?;
    paged(
        inspect::find_duplicates(&p.conn().map_err(err)?, a_str(a, "ext"), o, l).map_err(err)?,
        l,
    )
}

fn fix_level(s: Option<&str>) -> FixLevel {
    match s {
        Some("standard") => FixLevel::Standard,
        Some("maximum") => FixLevel::Maximum,
        _ => FixLevel::Safe,
    }
}

fn fix_preview(ctx: &CallCtx, level: FixLevel) -> R {
    let plan = ctx.server.engine.plan_fixes(level).map_err(err)?;
    let destructive = plan.lossy_count > 0;
    let summary = json!({
        "level": plan.level,
        "files": plan.actions.len(),
        "textures": plan.texture_count,
        "renames": plan.rename_count,
        "lossy": plan.lossy_count,
        "actions": plan.actions.iter().take(100).collect::<Vec<_>>(),
        "moreActions": plan.actions.len().saturating_sub(100),
        "notFixed": plan.not_fixed,
        "hint": "Mit compare_fix_preview lassen sich Vorher/Nachher-Bilder einzelner Texturen ansehen.",
    });
    let errors = if plan.actions.is_empty() {
        vec!["Für diese Stufe gibt es nichts zu korrigieren.".to_string()]
    } else {
        Vec::new()
    };
    plan_reply(
        ctx,
        "fix",
        destructive,
        PlanPayload::Fix(Box::new(plan)),
        summary,
        &errors,
        "fix_errors",
    )
}

fn t_preview_fixes(ctx: &CallCtx, a: &Value) -> R {
    fix_preview(ctx, fix_level(a_str(a, "level")))
}
fn t_preview_optimization(ctx: &CallCtx, _a: &Value) -> R {
    fix_preview(ctx, FixLevel::Safe)
}

fn t_compare_fix(ctx: &CallCtx, a: &Value) -> R {
    let plan_id = req_str(a, "planId")?;
    let file_id = a_i64(a, "fileId");
    let ai = a_i64(a, "actionIndex").unwrap_or(0) as usize;
    let ti = a_i64(a, "textureIndex").unwrap_or(0) as usize;
    let (path, fix) = ctx.server.with_plan(plan_id, |p| match &p.payload {
        PlanPayload::Fix(plan) => {
            let act = match file_id {
                Some(f) => plan.actions.iter().find(|x| x.file_id == f),
                None => plan.actions.get(ai),
            };
            act.and_then(|x| x.textures.get(ti).map(|t| (x.path.clone(), t.clone())))
                .ok_or_else(|| "Aktion/Textur nicht im Plan".to_string())
        }
        _ => Err("Kein Korrekturplan".into()),
    })??;
    let max = a_i64(a, "maxEdge").unwrap_or(512) as u32;
    let (before, after, psnr) =
        clothing_core::fixes::preview_texture_fix(Path::new(&path), &fix, max).map_err(err)?;
    Ok(ToolOutput {
        data: json!({ "file": path, "texture": fix.texture, "change": fix.change, "before": format!("{}×{} {}", fix.width, fix.height, fix.format), "after": fix.result, "lossy": fix.lossy, "psnrDb": (psnr * 100.0).round() / 100.0, "note": "PSNR ist nur ein grober Anhaltspunkt; Transparenz und Normal Maps bitte zusätzlich im Bild prüfen." }),
        images: vec![
            (before, format!("Vorher: {}", fix.texture)),
            (after, format!("Nachher: {}", fix.result)),
        ],
    })
}

fn t_build_report(ctx: &CallCtx, _a: &Value) -> R {
    let p = ctx.server.engine.current().map_err(err)?;
    ok(clothing_core::report::build_report(&p).map_err(err)?)
}
fn t_export_report(ctx: &CallCtx, a: &Value) -> R {
    let out = check_path(ctx, req_str(a, "outputPath")?)?;
    ctx.server
        .engine
        .export_report(&out.display().to_string())
        .map_err(err)?;
    ok(json!({ "written": out }))
}

// ---- builder

fn selection(a: &Value) -> Option<Vec<Selection>> {
    a.get("selection").and_then(Value::as_array).map(|v| {
        v.iter()
            .filter_map(|x| {
                Some(Selection {
                    key: a_str(x, "key")?.to_string(),
                    letters: letters(x, "letters"),
                    collection: a_str(x, "collection").map(str::to_string),
                })
            })
            .collect()
    })
}

fn t_preview_import(ctx: &CallCtx, a: &Value) -> R {
    let sources: Vec<String> = a["sources"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .map(|p| check_path(ctx, p).map(|x| x.display().to_string()))
        .collect::<Result<_, _>>()?;
    let target = match a_str(a, "target") {
        Some(t) => Some(check_path(ctx, t)?.display().to_string()),
        None => None,
    };
    let scan = ctx
        .server
        .engine
        .scan_sources(&sources, target.as_deref(), &Default::default())
        .map_err(err)?;
    let (o, l) = page(a);
    let mut v = serde_json::to_value(&scan).map_err(|e| e.to_string())?;
    if let Some(items) = v.get_mut("items").and_then(Value::as_array_mut) {
        let total = items.len();
        let filter_gender = a_str(a, "gender");
        let filter_slot = a_str(a, "slot");
        let kept: Vec<Value> = items
            .iter()
            .filter(|x| {
                filter_gender
                    .map(|g| x["gender"] == json!(g))
                    .unwrap_or(true)
            })
            .filter(|x| {
                filter_slot
                    .map(|sl| {
                        x["slotCode"]
                            .as_str()
                            .map(|c| c.eq_ignore_ascii_case(sl))
                            .unwrap_or(false)
                    })
                    .unwrap_or(true)
            })
            .cloned()
            .collect();
        let matched = kept.len();
        *items = kept.into_iter().skip(o as usize).take(l as usize).collect();
        v["totalItems"] = json!(total);
        v["matchingItems"] = json!(matched);
        v["offset"] = json!(o);
        v["hint"] = json!("Die key-Werte der items in preview_append_clothing_pack.selection verwenden, um nur diese Teile zu übernehmen.");
    }
    ok(v)
}

fn merge_preview(ctx: &CallCtx, a: &Value, new_resource: bool) -> R {
    let sources: Vec<String> = a["sources"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .map(|p| check_path(ctx, p).map(|x| x.display().to_string()))
        .collect::<Result<_, _>>()?;
    let target = check_path(ctx, req_str(a, "target")?)?;
    let mut options = PackOptions::default();
    if let Some(m) = a_i64(a, "maxPerCollection") {
        options.max_per_collection = m as usize;
    }
    options.shop_meta = a_bool(a, "shopMeta", true);
    options.skip_duplicates = a_bool(a, "skipDuplicates", true);
    let req = MergeRequest::Pack {
        sources,
        selection: selection(a),
        options,
        new_resource,
        genders: Default::default(),
    };
    let plan = ctx
        .server
        .engine
        .plan_request(&req, &target.display().to_string())
        .map_err(err)?;
    let mapping = clothing_core::merge::id_mapping(&plan);
    let summary = json!({
        "target": plan.target,
        "summary": plan.summary,
        "items": plan.items.iter().take(100).map(|i| json!({ "from": i.source_name, "gender": i.gender, "slot": i.slot_code, "collection": i.target_collection, "newDrawable": i.new_drawable, "textures": i.textures, "mode": i.mode })).collect::<Vec<_>>(),
        "moreItems": plan.items.len().saturating_sub(100),
        "writes": plan.writes,
        "idMapping": mapping.iter().take(200).collect::<Vec<_>>(),
        "warnings": plan.warnings,
        "note": "Bestehende Nummern im Ziel bleiben unverändert; neue Teile werden angehängt.",
    });
    let errors = plan.errors.clone();
    plan_reply(
        ctx,
        "merge",
        false,
        PlanPayload::Merge(Box::new(plan)),
        summary,
        &errors,
        if new_resource {
            "create_clothing_pack"
        } else {
            "append_clothing_pack"
        },
    )
}

fn t_preview_append(ctx: &CallCtx, a: &Value) -> R {
    merge_preview(ctx, a, false)
}
fn t_preview_create(ctx: &CallCtx, a: &Value) -> R {
    merge_preview(ctx, a, true)
}

fn t_id_mapping(ctx: &CallCtx, a: &Value) -> R {
    let plan_id = req_str(a, "planId")?;
    ctx.server.with_plan(plan_id, |p| match &p.payload {
        PlanPayload::Merge(m) => ok(json!({ "rows": clothing_core::merge::id_mapping(m) })),
        PlanPayload::Variants { plan, .. } => ok(json!({ "csv": clothing_core::variants::mapping_csv(plan), "indexChanges": plan.index_changes })),
        _ => Err("Dieser Plan hat kein ID-Mapping".into()),
    })?
}

fn t_export_mapping(ctx: &CallCtx, a: &Value) -> R {
    let out = check_path(ctx, req_str(a, "outputPath")?)?;
    if out.exists() {
        return Err(format!("{} existiert bereits", out.display()));
    }
    let plan_id = req_str(a, "planId")?;
    let n = ctx.server.with_plan(plan_id, |p| match &p.payload {
        PlanPayload::Merge(m) => ctx
            .server
            .engine
            .export_mapping(m, &out.display().to_string())
            .map_err(err),
        PlanPayload::Variants { plan, .. } => {
            let csv = clothing_core::variants::mapping_csv(plan);
            clothing_core::fsutil::write_atomic(&out, csv.as_bytes()).map_err(err)?;
            Ok(plan.info.variants.len())
        }
        _ => Err("Dieser Plan hat kein ID-Mapping".into()),
    })??;
    ok(json!({ "written": out, "rows": n }))
}

// ---- jobs / history

fn t_list_jobs(ctx: &CallCtx, _a: &Value) -> R {
    ok(json!({ "jobs": ctx.server.engine.jobs.list().iter().map(job_json).collect::<Vec<_>>() }))
}
fn t_job_status(ctx: &CallCtx, a: &Value) -> R {
    let id = a_i64(a, "jobId").ok_or("jobId fehlt")? as u64;
    let j = ctx
        .server
        .engine
        .jobs
        .get(id)
        .ok_or_else(|| format!("Aufgabe {id} unbekannt"))?;
    let mut v = job_json(&j);
    if !a_bool(a, "includeResult", true) {
        v["result"] = Value::Null;
    }
    ok(v)
}
fn t_cancel_job(ctx: &CallCtx, a: &Value) -> R {
    let id = a_i64(a, "jobId").ok_or("jobId fehlt")? as u64;
    ok(
        json!({ "cancelRequested": ctx.server.engine.jobs.cancel(id), "note": "Änderungen werden beim Abbruch zurückgerollt." }),
    )
}
fn t_wait_job(ctx: &CallCtx, a: &Value) -> R {
    wait_job(
        ctx,
        a_i64(a, "jobId").ok_or("jobId fehlt")? as u64,
        a_i64(a, "timeoutSeconds").unwrap_or(300).clamp(1, 3600) as u64,
    )
}

fn t_history(ctx: &CallCtx, _a: &Value) -> R {
    let e = &ctx.server.engine;
    ok(json!({
        "changes": e.change_history(None),
        "fixes": e.fix_history(),
        "merges": e.merge_history(),
        "hint": "Mit preview_undo(backupDir) und undo_operation rückgängig machen; Neueste zuerst rückgängig machen.",
    }))
}

fn t_preview_undo(ctx: &CallCtx, a: &Value) -> R {
    let dir = req_str(a, "backupDir")?.to_string();
    let e = &ctx.server.engine;
    let (source, summary) = if let Some(h) = e
        .change_history(None)
        .into_iter()
        .find(|h| h.backup_dir == dir)
    {
        (
            "change",
            json!({ "undo": h, "effect": "Dateien werden auf den Stand vor der Änderung zurückgesetzt; später veränderte Dateien bleiben unberührt." }),
        )
    } else if let Some(h) = e.fix_history().into_iter().find(|h| h.backup_dir == dir) {
        (
            "fix",
            json!({ "undo": h, "effect": "Korrigierte Dateien werden aus der Sicherung wiederhergestellt; später veränderte Dateien bleiben unberührt." }),
        )
    } else if let Some(h) = e.merge_history().into_iter().find(|h| h.backup_dir == dir) {
        (
            "merge",
            json!({ "undo": h, "effect": "Vom Builder angelegte Dateien werden entfernt und geänderte Dateien (YMT, Shop-Meta, Manifest) aus der Sicherung wiederhergestellt." }),
        )
    } else {
        return Err(
            "backupDir nicht in get_change_history gefunden (oder bereits rückgängig gemacht)"
                .into(),
        );
    };
    plan_reply(
        ctx,
        "undo",
        false,
        PlanPayload::Undo {
            source: source.into(),
            dir,
        },
        summary,
        &[],
        "undo_operation",
    )
}

fn t_apply_plan(ctx: &CallCtx, a: &Value) -> R {
    apply_kinds(ctx, a, &[])
}
fn t_render_outfit(ctx:&CallCtx,a:&Value)->R{
 let picks:Vec<clothing_core::outfits::Pick>=serde_json::from_value(a["picks"].clone()).map_err(|e|e.to_string())?;
 let (png,warnings)=ctx.server.engine.render_outfit(&picks,a_bool(a,"body",false),serde_json::from_value(a.clone()).map_err(|e|e.to_string())?,a_str(a,"view").unwrap_or("front")).map_err(err)?;
 Ok(ToolOutput{data:json!({"warnings":warnings,"pose":"rest","propAnchors":false}),images:vec![(png,"Outfit".into())]})
}
fn t_crossings(ctx:&CallCtx,a:&Value)->R{
 let ids:Vec<i64>=serde_json::from_value(a["ids"].clone()).map_err(|e|e.to_string())?;
 let body=if let Some(gender)=a_str(a,"gender"){
    let mut slots=vec![];
    let conn=ctx.server.engine.current().map_err(err)?.conn().map_err(err)?;
    for &id in &ids{
       let file=clothing_core::catalog::get_file(&conn,id).map_err(err)?;
       let item=clothing_core::catalog::get_item(&conn,file.item_id.ok_or("item")?).map_err(err)?.item;
       if item.gender.as_deref()!=Some(gender){return Err("gender".into())}
       slots.push(item.slot_code);
    }
    ctx.server.engine.freemode(gender,serde_json::from_value(a.clone()).map_err(|e|e.to_string())?,&slots).map_err(err)?
 }else{vec![]};
 let report=ctx.server.engine.crossings_with_body(&ids,body).map_err(err)?;
 ok(json!(report))
}
fn t_outfits(ctx:&CallCtx,_:&Value)->R{
 let p=ctx.server.engine.current().map_err(err)?;
 ok(json!({"outfits":clothing_core::outfits::list(&p).map_err(err)?}))
}
fn t_plan_outfit(ctx:&CallCtx,a:&Value)->R{
 let p=ctx.server.engine.current().map_err(err)?;
 let picks:Vec<clothing_core::outfits::Pick>=serde_json::from_value(a["picks"].clone()).map_err(|e|e.to_string())?;
 let doc=clothing_core::outfits::preview(&p,a_str(a,"name").unwrap_or(""),&picks).map_err(err)?;
 let summary=json!(&doc);
 plan_reply(ctx,"outfit",false,PlanPayload::Outfit(p.manifest().id,doc),summary,&[],"create_outfit")
}
fn t_save_outfit(ctx:&CallCtx,a:&Value)->R{apply_kinds(ctx,a,&["outfit"])}
fn t_fix_errors(ctx: &CallCtx, a: &Value) -> R {
    apply_kinds(ctx, a, &["fix"])
}
fn t_apply_variants(ctx: &CallCtx, a: &Value) -> R {
    apply_kinds(ctx, a, &["variants"])
}
fn t_apply_merge(ctx: &CallCtx, a: &Value) -> R {
    apply_kinds(ctx, a, &["merge"])
}
fn t_undo(ctx: &CallCtx, a: &Value) -> R {
    apply_kinds(ctx, a, &["undo"])
}

// ---------------------------------------------------------------- registry

#[allow(clippy::too_many_arguments)]
fn def(
    name: &'static str,
    title: &'static str,
    level: McpPermission,
    read_only: bool,
    destructive: bool,
    description: &'static str,
    input_schema: Value,
    handler: Handler,
) -> ToolDef {
    ToolDef {
        name,
        title,
        description,
        level,
        read_only,
        destructive,
        input_schema,
        handler,
    }
}

fn none() -> Value {
    obj(json!({}), &[])
}

pub fn all() -> Vec<ToolDef> {
    use McpPermission::{Edit, Full, Read};
    let item = || {
        (
            "itemId",
            int("ID des Kleidungsstücks (aus list_clothing)", 1, i64::MAX),
        )
    };
    let variant_item = arr(
        "Gewünschte Varianten in neuer Reihenfolge (Position = neuer Texturindex a, b, c …)",
        json!({ "type": "object", "properties": { "existing": { "type": "string", "description": "Buchstabe einer vorhandenen Variante" }, "file": { "type": "string", "description": "Pfad zu .ytd oder Bild (png, jpg, tga, bmp, webp, dds)" } }, "additionalProperties": false }),
        26,
    );
    let item_filter_props = || {
        let mut v = vec![
            (
                "search",
                s("Suchtext (Name, Nummer wie jbib_012, Sammlung, Anzeigename)"),
            ),
            ("gender", en("Geschlecht", &["male", "female"])),
            ("kind", en("component oder prop", &["component", "prop"])),
            ("slot", s("Slot-Code, z. B. jbib, lowr, feet, p_head")),
            (
                "resourceId",
                int("Nur diese Resource (aus list_resources)", 1, i64::MAX),
            ),
            ("collection",s("Exakte Collection")),
            ("order",en("Sortierung",&["name","index","textures"])),
            ("onlyWithIssues", bool_("Nur Teile mit Problemen")),
        ];
        v.extend(paging_props());
        v
    };
    vec![
        // ---- application / diagnostics
        def("get_application_info", "Anwendungsinfo", Read, true, false, "Version, Datenordner, Berechtigungsstufe und ob ein Projekt geöffnet ist.", none(), t_app_info),
        def("get_capabilities", "Fähigkeiten", Read, true, false, "Freigegebene Werkzeuge, Berechtigungsstufe, erlaubte Ordner und welche Funktionen (noch) nicht implementiert sind.", none(), t_capabilities),
        def("get_supported_formats", "Unterstützte Formate", Read, true, false, "Lesbare/schreibbare GTA-Dateiformate, Texturformate, Bildformate.", none(), t_formats),
        def("diagnose_connection", "Verbindung prüfen", Read, true, false, "Prüft Server, Sitzung, Projekt, laufende Aufgaben und HTTP-Konfiguration.", none(), t_diagnose),
        def("get_logs", "Protokoll lesen", Read, true, false, "Letzte Zeilen der Anwendungs- und MCP-Protokolle.", obj(props(vec![("lines", int("Anzahl Zeilen (Standard 100)", 1, 1000)), ("contains", s("Nur Zeilen mit diesem Text, z. B. ERROR"))]), &[]), t_logs),
        // ---- projects
        def("list_projects", "Projekte auflisten", Read, true, false, "Geöffnetes Projekt, zuletzt verwendete Projekte und Projekte im Projektordner.", none(), t_list_projects),
        def("get_project", "Projekt", Read, true, false, "Kennzahlen des geöffneten Projekts (Dateien, Teile, Probleme je Schwere, Größe).", none(), t_get_project),
        def("get_project_stats", "Projektstatistik", Read, true, false, "Projektkennzahlen plus Texturformate, Problemgruppen und Resources.", none(), t_project_stats),
        def("create_project", "Projekt erstellen", Edit, false, false, "Neues leeres Projekt anlegen und öffnen.", obj(props(vec![("name", s("Projektname")), ("parentDir", s("Übergeordneter Ordner (Standard: Projektordner)"))]), &["name"]), t_create_project),
        def("open_project", "Projekt öffnen", Edit, false, false, "Projekt öffnen (Ordner oder project.json). Wechselt auch das Projekt in der Desktop-App, wenn der Server dort läuft.", obj(props(vec![("path", s("Projektordner"))]), &["path"]), t_open_project),
        def("close_project", "Projekt schließen", Edit, false, false, "Geöffnetes Projekt schließen.", none(), t_close_project),
        def("get_project_settings", "Einstellungen lesen", Read, true, false, "Anwendungseinstellungen (ohne geheime Werte).", none(), t_get_settings),
        def("update_project_settings", "Einstellungen ändern", Edit, false, false, "Analyse- und Arbeitseinstellungen ändern. MCP-Berechtigungen sind ausgenommen.", obj(props(vec![
            ("maxTextureSize", int("Ab dieser Kantenlänge gilt eine Textur als zu groß", 256, 16384)),
            ("workerThreads", int("Arbeits-Threads, 0 = automatisch", 0, 64)),
            ("watchSources", bool_("Quellordner überwachen")),
            ("autoBackupHours", int("Automatische Datenbanksicherung nach Stunden", 0, 720)),
            ("backupsToKeep", int("Aufzubewahrende Sicherungen", 1, 500)),
            ("language", en("Sprache", &["system", "de", "en"])),
        ]), &[]), t_update_settings),
        def("list_backups", "Sicherungen auflisten", Read, true, false, "Datenbanksicherungen des Projekts.", none(), t_list_backups),
        def("create_backup", "Sicherung erstellen", Edit, false, false, "Sicherung der Projektdatenbank anlegen.", none(), t_create_backup),
        def("preview_restore_backup", "Wiederherstellung planen", Read, true, false, "Plan zum Wiederherstellen einer Datenbanksicherung (destruktiv; Ausführung mit apply_plan und Erweitertem Zugriff).", obj(props(vec![("fileName", s("Dateiname aus list_backups"))]), &["fileName"]), t_preview_restore),
        // ---- clothing & resources
        def("get_game_status","GTA V",Read,true,false,"Lokale Installation und Archivunterstützung prüfen.",none(),|ctx,_|{
            let settings=ctx.server.engine.settings();
            ok(json!({"installed":clothing_core::settings::gta_installation(settings.gta_dir.as_deref()).is_some(),"archiveRendering":"open-rpf7 / CodeWalker","indexedEntries":ctx.server.engine.legacy_count().ok(),"customSource":settings.freemode_dir.is_some()}))
        }),
        def("render_outfit","Outfit als PNG",Read,true,false,"Gemeinsame statische Szene, optional mit lokalem Freemode-Körper. Keine Prop-Anker.",obj(json!({"picks":arr("Teile",obj(json!({"itemId":int("Item",1,i64::MAX),"variantId":int("YTD",1,i64::MAX)}),&["itemId"]),16),"body":bool_("Freemode"),"torso":int("Torso",0,999),"skin":int("YTD letter index (lowr/feet)",0,25),"head":int("Kopf",0,999),"hair":int("Haare",0,999),"view":en("View",&["front","back","left","right","iso"])}),&["picks"]),t_render_outfit),
        def("analyze_clipping","Statische Schnittlinien",Read,true,false,"Prüft 2 bis 16 YDD-Datei-IDs in Originalposition. Geometrische Schnitte sind keine bestätigten Darstellungsfehler.",obj(json!({"ids":arr("YDD IDs",int("ID",1,i64::MAX),16),"gender":en("Freemode",&["male","female"]),"torso":int("Torso",0,999),"skin":int("YTD letter index (lowr/feet)",0,25),"head":int("Kopf",0,999),"hair":int("Haare",0,999)}),&["ids"]),t_crossings),
        def("list_outfits","Outfits",Read,true,false,"Gespeicherte Kombinationen. Null markiert veränderte Teile.",none(),t_outfits),
        def("preview_outfit","Outfit prüfen",Read,true,false,"Kombination aus Item- und YTD-Datei-IDs prüfen.",obj(json!({"name":s("Name"),"picks":arr("Teile",obj(json!({"itemId":int("Item",1,i64::MAX),"variantId":int("YTD",1,i64::MAX)}),&["itemId"]),32)}),&["name","picks"]),t_plan_outfit),
        def("create_outfit","Outfit speichern",Edit,false,true,"Geprüftes Outfit speichern.",apply_props(),t_save_outfit),
        def("export_resources_zip","Resource-ZIP",Edit,false,false,"Vollständig indexierte Clothing-Resources als neues ZIP speichern, ohne Überschreiben.",obj(json!({"resources":arr("Resource-IDs",int("Resource",1,i64::MAX),256),"outputPath":s("Absoluter ZIP-Pfad")}),&["resources","outputPath"]),t_export_resources),
        def("resource_groups","Resource Explorer",Read,true,false,"Collections und Kategorien mit YDD/YTD-Zahlen, Größe und Problemfällen.",obj(props([("resourceId",int("Resource",1,i64::MAX))].into_iter().chain(paging_props()).collect()),&["resourceId"]),t_groups),
        def("list_clothing", "Kleidung auflisten", Read, true, false, "Kleidungsstücke mit Filtern und Seiten (höchstens 200 je Aufruf).", obj(props(item_filter_props()), &[]), t_list_clothing),
        def("search_clothing", "Kleidung suchen", Read, true, false, "Volltextsuche über Kleidungsstücke (Name, Nummer, Sammlung, Anzeigename).", obj(props(item_filter_props()), &["search"]), t_list_clothing),
        def("get_clothing", "Kleidungsstück", Read, true, false, "Details eines Kleidungsstücks: Modelle, Physik, Texturvarianten mit Formaten, Probleme, YMT-Varianten.", obj(props(vec![item()]), &["itemId"]), t_get_clothing),
        def("annotate_clothing","Organisation",Edit,false,false,"Projektmetadaten mit aktueller Revision aus get_clothing speichern.",obj(props(vec![item(),("annotation",json!({"description":"Vollständige Projektmetadaten","type":"object","additionalProperties":false,"properties":json!({"revision":s("Revision"),"tags":arr("Tags",s("Tag"),32),"notes":s("Notizen"),"description":s("Beschreibung"),"favorite":bool_("Favorit")}),"required":["revision","tags","notes","description","favorite"]}))]),&["itemId","annotation"]),t_annotate),
        def("rename_clothing", "Anzeigename setzen", Edit, false, false, "Anzeigenamen eines Kleidungsstücks im Projekt setzen (Dateinamen bleiben gleich).", obj(props(vec![item(), ("label", s("Neuer Anzeigename; leer = entfernen"))]), &["itemId"]), t_rename_clothing),
        def("import_clothing", "Kleidung importieren", Edit, false, false, "Ordner oder Dateien ins Projekt einlesen und analysieren (die Dateien selbst werden nicht verändert).", obj(props([("paths", arr("Ordner oder Dateien", s("Pfad"), 100))].into_iter().chain(wait_props()).collect()), &["paths"]), t_import),
        def("list_resources", "Resources auflisten", Read, true, false, "Importierte Resources (Quellordner) mit Manifest, Dateien, Teilen, Größe.", none(), t_list_resources),
        def("get_resource", "Resource", Read, true, false, "Eine Resource mit ihren Sammlungen (YMTs).", obj(props(vec![("resourceId", int("ID aus list_resources", 1, i64::MAX))]), &["resourceId"]), t_get_resource),
        def("list_collections", "Sammlungen auflisten", Read, true, false, "Sammlungen (YMT) aller oder einer Resource mit Anzahl Teile je Slot.", obj(props(vec![("resourceId", int("Nur diese Resource", 1, i64::MAX))]), &[]), t_list_collections),
        // ---- ymt
        def("read_ymt", "YMT lesen", Read, true, false, "Inhalt einer YMT: Komponenten und Props mit Drawables, Texturanzahl und Rasse je Variante.", obj(props(vec![("path", s("Pfad der .ymt")), ("slot", s("Nur dieser Slot, z. B. jbib"))]), &["path"]), t_read_ymt),
        def("compare_ymt", "YMTs vergleichen", Read, true, false, "Unterschiede zweier YMTs (binär oder XML) je Slot und Drawable: Texturen, Rassen, Flags, Ausdruckswerte, Props, DLC-Name.", obj(props(vec![("left", s("Pfad der ersten YMT")), ("right", s("Pfad der zweiten YMT")), ("limit", int("Höchstzahl der Einträge (Standard 200)", 1, 1000))]), &["left", "right"]), t_compare_ymt),
        def("convert_ymt", "YMT umwandeln", Edit, false, false, "Binäre YMT als XML oder XML-YMT als binäre YMT in eine neue Datei speichern (überschreibt nichts).", obj(props(vec![("path", s("Pfad der YMT")), ("outputPath", s("Zieldatei"))]), &["path", "outputPath"]), t_convert_ymt),
        def("validate_ymt", "YMT prüfen", Read, true, false, "Prüft, ob die YMT lesbar ist und zu den Dateien im Projekt passt.", obj(props(vec![("path", s("Pfad der .ymt"))]), &["path"]), t_validate_ymt),
        // ---- textures
        def("list_textures", "Texturen auflisten", Read, true, false, "Texturen aller YTDs mit Format, Größe, Mipmaps; filterbar nach Problemen.", obj(props(vec![
            ("search", s("Datei- oder Texturname")),
            ("format", s("Format, z. B. DXT1, BC7, A8R8G8B8")),
            ("problem", en("Problemfilter", &["oversized", "uncompressed", "nomips", "npot"])),
            ("minEdge", int("Nur Texturen ab dieser Kantenlänge", 1, 16384)),
        ].into_iter().chain(paging_props()).collect()), &[]), t_list_textures),
        def("get_texture", "Texturdatei", Read, true, false, "Eine Texturdatei (YTD) mit allen enthaltenen Texturen.", obj(props(vec![("fileId", int("fileId aus list_textures / get_clothing", 1, i64::MAX))]), &["fileId"]), t_get_texture),
        def("get_render_capabilities", "Vorschaufunktionen", Read, true, false, "Verfügbare Formate, Renderer und Grenzen.", obj(props(vec![]), &[]), t_render_capabilities),
        def("get_model_info", "Modelldaten", Read, true, false, "Drawables, LODs und Materialien eines YDD.", obj(props(model_preview_props().into_iter().take(2).collect()), &[]), t_model_info),
        def("list_model_materials", "Modellmaterialien", Read, true, false, "Materialien und Texturverweise pro Drawable.", obj(props(model_preview_props().into_iter().take(2).collect()), &[]), t_model_info),
        def("list_model_lods", "Modell-LODs", Read, true, false, "Verfügbare LOD-Stufen pro Drawable.", obj(props(model_preview_props().into_iter().take(2).collect()), &[]), t_model_info),
        def("get_model_preview", "Modellvorschau", Read, true, false, "Gerendertes PNG des ausgewählten YDD-Drawables.", obj(props(model_preview_props()), &[]), t_model_render),
        def("render_clothing", "Kleidung rendern", Read, true, false, "Rendert Kleidung mit Kamera und optionaler YTD-Variante.", obj(props(model_preview_props()), &[]), t_model_render),
        def("render_texture_variation", "Variante rendern", Read, true, false, "Rendert ein YDD mit einer konkreten YTD-Variante.", obj(props(model_preview_props()), &["variantFileId"]), t_render_variant),
        def("batch_thumbnails","Vorschaubilder erstellen",Edit,false,false,"PNG für Auswahl vorbereiten oder in vorhandenen Ordner exportieren. Keine Überschreibungen.",obj(props([vec![("projectId",s("Projekt-ID")),("itemIds",arr("Auswahl",int("Item",1,i64::MAX),500)),("mode",en("Typ",&["auto","model","texture"])),("variants",bool_("Alle Varianten")),("outputDir",s("Absoluter Ausgabeordner"))],wait_props()].concat()),&["projectId","itemIds"]),t_batch_thumbnails),
        def("set_cover","Titelbild",Edit,false,false,"PNG/JPEG als Titelbild setzen oder mit clear entfernen.",obj(props(vec![item(),("projectId",s("Projekt-ID")),("revision",s("Revision des Items")),("path",s("Bildpfad")),("clear",bool_("Zurücksetzen"))]),&["projectId","itemId","revision"]),t_set_cover),
        def("get_clothing_thumbnail", "Kleidungsvorschaubild", Read, true, false, "Liefert ein zwischengespeichertes Vorschau-PNG.", obj(props(vec![item(), ("variantFileId", int("YTD-Datei-ID", 1, i64::MAX)), ("mode", en("Vorschaubildtyp", &["auto", "model", "texture"]))]), &["itemId"]), t_clothing_thumbnail),
        def("compare_texture_variations", "Texturen vergleichen", Read, true, false, "Gibt zwei YTD-Texturen als PNG zur visuellen Prüfung aus.", obj(props(vec![
            ("leftFileId", int("Linke YTD-Datei-ID", 1, i64::MAX)), ("rightFileId", int("Rechte YTD-Datei-ID", 1, i64::MAX)),
            ("leftTextureIndex", int("Linker Texturindex", 0, 4095)), ("rightTextureIndex", int("Rechter Texturindex", 0, 4095)),
            ("mip", int("Mip-Stufe", 0, 15)), ("channel", en("Farbkanal", &["rgba", "rgb", "alpha", "red", "green", "blue"])),
        ]), &["leftFileId", "rightFileId"]), t_compare_texture_variations),
        def("get_texture_preview", "Texturvorschau", Read, true, false, "PNG-Vorschau einer Textur (als Bild), z. B. um eine Variante anzusehen.", obj(props(vec![
            ("mip", int("Mip-Stufe", 0, 15)), ("channel", en("Farbkanal", &["rgba", "rgb", "alpha", "red", "green", "blue"])),
            ("fileId", int("fileId der YTD", 1, i64::MAX)),
            ("path", s("Alternativ: Pfad einer YTD")),
            ("textureIndex", int("Textur in der Datei (Standard 0)", 0, 1023)),
            ("maxEdge", int("Größte Kante der Vorschau (Standard 512)", 16, 2048)),
        ]), &[]), t_preview),
        def("export_texture", "Textur exportieren", Edit, false, false, "Eine Textur als PNG oder DDS speichern (überschreibt nichts).", obj(props(vec![
            ("fileId", int("fileId der YTD", 1, i64::MAX)),
            ("textureIndex", int("Textur in der Datei (Standard 0)", 0, 1023)),
            ("outputPath", s("Zieldatei .png oder .dds")),
        ]), &["fileId", "outputPath"]), t_export_texture),
        def("convert_image_to_ytd", "Bild zu YTD", Edit, false, false, "Ein Bild in eine YTD umwandeln (Kompression nach Profil, Mipmaps).", obj(props([
            ("file", s("Bilddatei")), ("outputDir", s("Zielordner")),
            ("profile", en("Qualität (BC7, 4096) / Ausgewogen (DXT1/5, 2048) / Klein (1024)", &["quality", "balanced", "small"])),
            ("maxEdge", int("Größte Kante", 16, 8192)),
        ].into_iter().chain(wait_props()).collect()), &["file", "outputDir"]), t_convert),
        def("batch_convert_textures", "Bilder zu YTD (Stapel)", Edit, false, false, "Mehrere Bilder in YTDs umwandeln.", obj(props([
            ("files", arr("Bilddateien", s("Pfad"), 1000)), ("outputDir", s("Zielordner")),
            ("profile", en("Kompressionsprofil", &["quality", "balanced", "small"])),
            ("maxEdge", int("Größte Kante", 16, 8192)),
        ].into_iter().chain(wait_props()).collect()), &["files", "outputDir"]), t_convert),
        // ---- variants
        def("get_texture_mapping", "Varianten eines Teils", Read, true, false, "Texturvarianten (a–z) eines Kleidungsstücks mit Datei, Rasse, Größe, Anzeigename und freien Plätzen.", obj(props(vec![item()]), &["itemId"]), t_get_variants),
        def("preview_variant_change", "Variantenänderung planen", Read, true, false, "Allgemeine Variantenänderung: gewünschte Liste in neuer Reihenfolge angeben (vorhandene per Buchstabe, neue per Datei). Zeigt Indexänderungen, Dateioperationen, YMT/Shop-Meta-Anpassung.", obj(props(vec![item(), ("variants", variant_item), ("labels", arr("Anzeigenamen je neuer Position (optional)", s("Name"), 26))]), &["itemId", "variants"]), t_preview_variant_change),
        def("preview_generated_variants", "Varianten erzeugen (Plan)", Read, true, false, "Farbvarianten und/oder Logo aus vorhandenen Varianten erzeugen. Je Buchstabe und Farbe entsteht eine Variante, Schattierung bleibt erhalten. Hängt hinten an, mit replace werden die gewählten Varianten ersetzt. Bilder zeigen höchstens die ersten 8 Ergebnisse.", obj(props(vec![item(), ("letters", arr("Ausgangsvarianten", s("Buchstabe"), 26)), ("colors", arr("Zielfarben; leer = nur Logo", obj(json!({"name": s("Anzeigename"), "hex": s("#rrggbb")}), &["hex"]), 26)), ("only", described("Nur eine Farbe ersetzen", json!({"hex": s("Nur Pixel nahe dieser Farbe umfärben, #rrggbb"), "tolerance": json!({"type":"number","minimum":0,"maximum":1,"description":"0 bis 1, z. B. 0.15"})}), &["hex", "tolerance"])), ("logo", described("Logo aufbringen", json!({"path": s("PNG, JPG, WEBP, TGA, BMP oder DDS"), "x": json!({"type":"number","minimum":0,"maximum":1,"description":"Mitte, Anteil der Texturbreite"}), "y": json!({"type":"number","minimum":0,"maximum":1,"description":"Mitte, Anteil der Texturhöhe"}), "width": json!({"type":"number","minimum":0.01,"maximum":1,"description":"Anteil der Texturbreite"})}), &["path", "x", "y", "width"])), ("replace", bool_("Gewählte Varianten ersetzen statt anhängen"))]), &["itemId", "letters"]), t_preview_generated),
        def("preview_add_texture_variation", "Variante hinzufügen (Plan)", Read, true, false, "Neue Varianten (YTD oder Bilder) hinten anhängen. Bestehende Indizes bleiben gleich.", obj(props(vec![item(), ("files", arr("YTD- oder Bilddateien", s("Pfad"), 26))]), &["itemId", "files"]), t_preview_add_variation),
        def("preview_replace_texture", "Variante ersetzen (Plan)", Read, true, false, "Eine Variante durch eine andere Datei ersetzen (gleicher Index, anderer Inhalt).", obj(props(vec![item(), ("letter", s("Buchstabe der Variante")), ("file", s("YTD- oder Bilddatei"))]), &["itemId", "letter", "file"]), t_preview_replace),
        def("preview_delete_texture_variation", "Varianten löschen (Plan)", Read, true, false, "Varianten entfernen; nachfolgende rücken auf (Indexänderung!).", obj(props(vec![item(), ("letters", arr("Buchstaben", s("a–z"), 26))]), &["itemId", "letters"]), t_preview_delete_variation),
        def("preview_reorder_texture_variations", "Varianten umsortieren (Plan)", Read, true, false, "Neue Reihenfolge aller Varianten angeben, z. B. [\"c\",\"a\",\"b\"].", obj(props(vec![item(), ("order", arr("Alle Buchstaben in neuer Reihenfolge", s("a–z"), 26))]), &["itemId", "order"]), t_preview_reorder),
        def("preview_duplicate_texture", "Variante duplizieren (Plan)", Read, true, false, "Kopien vorhandener Varianten hinten anhängen.", obj(props(vec![item(), ("letters", arr("Zu kopierende Buchstaben", s("a–z"), 25))]), &["itemId", "letters"]), t_preview_duplicate),
        def("set_variant_labels", "Variantennamen setzen", Edit, false, false, "Anzeigenamen der Varianten (Position a, b, …) setzen; ändert keine Dateien.", obj(props(vec![item(), ("labels", arr("Name je Variante (null = keiner)", s("Name"), 26))]), &["itemId", "labels"]), t_set_variant_labels),
        def("apply_variant_change", "Variantenänderung ausführen", Edit, false, true, "Führt einen Variantenplan aus (Sicherung, Rückgängig möglich). Pläne mit Indexänderungen brauchen Erweiterten Zugriff.", apply_props(), t_apply_variants),
        // ---- issues & fixes
        def("validate_project", "Projekt analysieren", Edit, false, false, "Fehleranalyse neu ausführen.", obj(props(wait_props()), &[]), t_validate),
        def("get_errors", "Probleme auflisten", Read, true, false, "Gefundene Probleme mit Filtern (Schwere 0 kritisch … 4 Hinweis, Code) und Gruppenübersicht.", obj(props(vec![("severity", int("0 kritisch, 1 Fehler, 2 Warnung, 3 Optimierung, 4 Hinweis", 0, 4)), ("code", s("Problemcode, z. B. MISSING_MIPMAPS"))].into_iter().chain(paging_props()).collect()), &[]), t_get_errors),
        def("get_error_details", "Problemdetails", Read, true, false, "Ein Problem mit betroffenen Dateien und Kleidungsstück.", obj(props(vec![("issueId", int("id aus get_errors", 1, i64::MAX))]), &["issueId"]), t_error_details),
        def("find_duplicates", "Duplikate finden", Read, true, false, "Byte-identische Modelle/Texturen im Projekt.", obj(props(vec![("ext", en("Nur diese Dateiart", &["ydd", "ytd", "yld"]))].into_iter().chain(paging_props()).collect()), &[]), t_duplicates),
        def("preview_fixes", "Korrekturen planen", Read, true, false, "Plan der automatischen Korrekturen: safe = nur verlustfrei (Mipmaps), standard = + Kompression/Zweierpotenz/Umbenennen, maximum = + Verkleinern.", obj(props(vec![("level", en("Stufe", &["safe", "standard", "maximum"]))]), &[]), t_preview_fixes),
        def("preview_optimization", "Optimierung planen", Read, true, false, "Wie preview_fixes mit Stufe safe. Für weitere Änderungen die gewünschte Stufe bei preview_fixes angeben.", none(), t_preview_optimization),
        def("compare_fix_preview", "Vorher/Nachher", Read, true, false, "Bilder einer Textur vor und nach der geplanten Korrektur plus PSNR.", obj(props(vec![
            ("planId", s("planId aus preview_fixes")),
            ("fileId", int("Datei im Plan", 1, i64::MAX)),
            ("actionIndex", int("Alternativ: Position im Plan", 0, 1_000_000)),
            ("textureIndex", int("Textur innerhalb der Aktion", 0, 1023)),
            ("maxEdge", int("Vorschaugröße (Standard 512)", 16, 2048)),
        ]), &["planId"]), t_compare_fix),
        def("fix_errors", "Korrekturen ausführen", Edit, false, true, "Führt einen Korrekturplan aus (Sicherung, erneute Analyse, Rückgängig möglich). Verlustbehaftete Pläne brauchen Erweiterten Zugriff.", apply_props(), t_fix_errors),
        def("optimize_project", "Optimierung ausführen", Edit, false, true, "Führt einen Plan aus preview_optimization aus.", apply_props(), t_fix_errors),
        layer_tools::read_tool(), layer_tools::save_tool(), design_tool::tool(),
        def("get_model_rig","Modellbindung",Read,true,false,"Gewichte und Knochenzuordnung eines YDD.",obj(json!({"fileId":int("YDD",1,i64::MAX)}),&["fileId"]),t_model_rig),
        def("get_freemode_rig","Freemode-Skelett",Read,true,false,"Lokale YFT-Hierarchie in Ruhepose mit Knochen-IDs.",obj(json!({"gender":en("Freemode",&["male","female"])}),&["gender"]),t_rig),
        def("streaming_report","Streaming",Edit,false,false,"Geschätzter Speicher, LODs, Duplikate, 15 größte Einträge. Optional vollständiger JSON-Export.",obj(props([("projectId",s("Projekt-ID")),("resourceId",int("Resource",1,i64::MAX)),("outputPath",s("Neuer JSON-Pfad"))].into_iter().chain(wait_props()).collect()),&["projectId","resourceId"]),t_stream),
        def("get_build_report", "Build-Bericht", Read, true, false, "Bericht über Projekt, Quellen, Texturformate, Slots und Probleme.", none(), t_build_report),
        def("export_build_report", "Bericht exportieren", Edit, false, false, "Bericht als .html, .json oder .csv speichern.", obj(props(vec![("outputPath", s("Zieldatei"))]), &["outputPath"]), t_export_report),
        // ---- builder
        def("preview_import", "Quellen ansehen", Read, true, false, "Listet Kleidungsstücke in Quellordnern (für selektiven Import), Duplikate gegen ein Ziel markiert; filterbar nach Geschlecht/Slot.", obj(props(vec![
            ("sources", arr("Quellordner", s("Pfad"), 20)),
            ("target", s("Ziel-Pack für Duplikaterkennung")),
            ("gender", en("Nur dieses Geschlecht", &["male", "female"])),
            ("slot", s("Nur dieser Slot, z. B. jbib")),
        ].into_iter().chain(paging_props()).collect()), &["sources"]), t_preview_import),
        def("preview_append_clothing_pack", "An Pack anhängen (Plan)", Read, true, false, "Plant das Anhängen von Kleidung an ein bestehendes Pack: neue Nummern, Sammlungsüberlauf, Dateien, ID-Mapping.", obj(props(vec![
            ("sources", arr("Quellordner", s("Pfad"), 20)),
            ("target", s("Ziel-Pack (Resource-Ordner)")),
            ("selection", arr("Nur diese Teile (key aus preview_import)", json!({ "type": "object", "properties": { "key": { "type": "string", "description": "key" }, "letters": { "type": "array", "description": "Texturbuchstaben", "items": { "type": "string" } }, "collection": { "type": "string", "description": "Zielsammlung" } }, "required": ["key"], "additionalProperties": false }), 10000)),
            ("maxPerCollection", int("Teile je Slot und Sammlung (Standard 255)", 1, 255)),
            ("shopMeta", bool_("Shop-Meta ergänzen (Standard true)")),
            ("skipDuplicates", bool_("Identische Teile überspringen (Standard true)")),
        ]), &["sources", "target"]), t_preview_append),
        def("preview_create_clothing_pack", "Neues Pack (Plan)", Read, true, false, "Plant ein neues Pack (YMT, Shop-Meta, fxmanifest) aus Quellordnern; der Zielordner muss leer sein oder fehlen.", obj(props(vec![
            ("sources", arr("Quellordner", s("Pfad"), 20)),
            ("target", s("Neuer Resource-Ordner")),
            ("selection", arr("Nur diese Teile", json!({ "type": "object", "properties": { "key": { "type": "string", "description": "key" }, "letters": { "type": "array", "description": "Texturbuchstaben", "items": { "type": "string" } }, "collection": { "type": "string", "description": "Zielsammlung" } }, "required": ["key"], "additionalProperties": false }), 10000)),
            ("maxPerCollection", int("Teile je Slot und Sammlung (Standard 255)", 1, 255)),
            ("shopMeta", bool_("Shop-Meta erzeugen (Standard true)")),
            ("skipDuplicates", bool_("Identische Teile überspringen")),
        ]), &["sources", "target"]), t_preview_create),
        def("get_clothing_id_mapping", "ID-Mapping", Read, true, false, "Altes → neues Nummern-/Textur-Mapping eines Builder- oder Variantenplans.", obj(props(vec![("planId", s("planId"))]), &["planId"]), t_id_mapping),
        def("export_clothing_id_mapping", "ID-Mapping exportieren", Edit, false, false, "ID-Mapping eines Plans als .csv oder .json speichern.", obj(props(vec![("planId", s("planId")), ("outputPath", s("Zieldatei"))]), &["planId", "outputPath"]), t_export_mapping),
        def("append_clothing_pack", "An Pack anhängen", Edit, false, false, "Führt einen Plan aus preview_append_clothing_pack aus (Sicherung, Rückgängig möglich).", apply_props(), t_apply_merge),
        def("create_clothing_pack", "Neues Pack erstellen", Edit, false, false, "Führt einen Plan aus preview_create_clothing_pack aus.", apply_props(), t_apply_merge),
        // ---- jobs
        def("list_jobs", "Aufgaben", Read, true, false, "Laufende und letzte Hintergrundaufgaben.", none(), t_list_jobs),
        def("get_job_status", "Aufgabenstatus", Read, true, false, "Status, Fortschritt, Fehler und Ergebnis einer Aufgabe.", obj(props(vec![("jobId", int("jobId", 1, i64::MAX)), ("includeResult", bool_("Ergebnis mitliefern (Standard true)"))]), &["jobId"]), t_job_status),
        def("get_job_result", "Aufgabenergebnis", Read, true, false, "Ergebnis einer abgeschlossenen Aufgabe.", obj(props(vec![("jobId", int("jobId", 1, i64::MAX))]), &["jobId"]), t_job_status),
        def("wait_for_job", "Auf Aufgabe warten", Read, true, false, "Wartet mit Fortschrittsmeldungen auf das Ende einer Aufgabe.", obj(props(vec![("jobId", int("jobId", 1, i64::MAX)), ("timeoutSeconds", int("Maximale Wartezeit (Standard 300)", 1, 3600))]), &["jobId"]), t_wait_job),
        def("cancel_job", "Aufgabe abbrechen", Edit, false, false, "Bricht eine laufende Aufgabe ab; begonnene Änderungen werden zurückgerollt.", obj(props(vec![("jobId", int("jobId", 1, i64::MAX))]), &["jobId"]), t_cancel_job),
        // ---- history
        def("get_change_history", "Änderungsverlauf", Read, true, false, "Rückgängig machbare Änderungen: Variantenänderungen, Korrekturen, Builder-Läufe.", none(), t_history),
        def("preview_undo", "Rückgängig planen", Read, true, false, "Plan zum Rückgängigmachen einer Änderung aus get_change_history.", obj(props(vec![("backupDir", s("backupDir aus get_change_history"))]), &["backupDir"]), t_preview_undo),
        def("undo_operation", "Rückgängig machen", Edit, false, false, "Führt einen Plan aus preview_undo aus.", apply_props(), t_undo),
        def("apply_plan", "Plan ausführen", Edit, false, true, "Führt einen beliebigen bestätigten Plan aus (planId + confirmationToken). Destruktive Pläne brauchen Erweiterten Zugriff.", apply_props(), t_apply_plan),
    ]
    .into_iter()
    .chain([def("safe_sync","Safe Sync",McpPermission::Full,true,false,
        "Ohne linkId Verknüpfungen lesen. status prüft die Integrität, probe plant einen Kompatibilitätstest und stage plant den Upload neben die Resource. Änderungen nur nach apply_plan. Aktivierung separat beim Serverstart.",
        obj(json!({"linkId":s("Verknüpfung"),"action":en("Aktion",&["status","probe","stage"])}),&[]),
        |ctx,a|{
          let e=&ctx.server.engine;
          let Some(id)=a_str(a,"linkId") else{return ok(e.sync_links().map_err(err)?)};
          let project=e.current().map_err(err)?;
          let link=clothing_core::sync::find(&project.root,id).map_err(err)?;
          let action=a_str(a,"action").unwrap_or("status");
          let probe=action=="probe";
          let report=if probe{None}else{Some(clothing_core::deploy::plan(&link,&[],&clothing_core::jobs::JobCtx::detached())?)};
          if action=="status"{return ok(report)}
          let digest=report.as_ref().map(|p|p.digest.clone()).unwrap_or_default();
          plan_reply(ctx,"safe_sync",true,PlanPayload::SafeSync(project.root.display().to_string(),id.into(),digest,probe),json!({"action":action,"target":link.remote,"plan":report}),&[],"apply_plan")
        })])
    .chain(inspector_defs())
    .map(|mut t| {
        // restoring a backup is the only full-only preview consumer; all apply tools check per plan
        if t.name == "preview_restore_backup" {
            t.level = Full;
        }
        t
    })
    .collect()
}
