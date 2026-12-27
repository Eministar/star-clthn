use super::{map, AppState, Res};
use clothing_core::error::ErrorDto;
use std::path::PathBuf;
use tauri::{Emitter, Manager, State};

#[tauri::command]
pub(crate) async fn open_clothing_preview(
    app: tauri::AppHandle,
    s: State<'_, AppState>,
    item_id: i64,
) -> Res<()> {
    let project = map(s.engine.current())?;
    let fragment = format!("clothing-preview/{}/{item_id}", project.manifest().id);
    if let Some(window) = app.get_webview_window("clothing-preview") {
        let err = |e: tauri::Error| ErrorDto {
            code: "preview".into(),
            message: e.to_string(),
        };
        let mut url = window.url().map_err(err)?;
        url.set_fragment(Some(&fragment));
        window.navigate(url).map_err(err)?;
        return window.set_focus().map_err(err);
    }
    tauri::WebviewWindowBuilder::new(
        &app,
        "clothing-preview",
        tauri::WebviewUrl::App(format!("index.html#{fragment}").into()),
    )
    .title("STAR Clothing Manager · Preview")
    .inner_size(960.0, 760.0)
    .min_inner_size(420.0, 420.0)
    .build()
    .map_err(|e| ErrorDto {
        code: "preview".into(),
        message: e.to_string(),
    })?;
    Ok(())
}

pub(super) async fn preview_task<T: Send + 'static>(
    task: impl FnOnce() -> clothing_core::Result<T> + Send + 'static,
) -> Res<T> {
    static WORKERS: std::sync::OnceLock<tokio::sync::Semaphore> = std::sync::OnceLock::new();
    let permit = WORKERS
        .get_or_init(|| tokio::sync::Semaphore::new(3))
        .acquire()
        .await
        .map_err(|e| ErrorDto {
            code: "preview".into(),
            message: e.to_string(),
        })?;
    let result = tauri::async_runtime::spawn_blocking(task).await;
    drop(permit);
    map(result.map_err(|e| ErrorDto {
        code: "preview".into(),
        message: e.to_string(),
    })?)
}

#[tauri::command]
pub(crate) async fn clothing_texture_view(
    s: State<'_, AppState>,
    file_id: i64,
    index: usize,
    mip: u8,
    channel: String,
    edge: Option<u32>,
    output: Option<String>,
) -> Res<String> {
    let e = s.engine.clone();
    preview_task(move || {
        let path = e.file_path(file_id)?;
        let preview = clothing_core::inspect::texture_view(
            std::path::Path::new(&path),
            index,
            mip,
            &channel,
            edge,
        )?;
        if let Some(output) = output {
            clothing_core::fsutil::write_atomic(std::path::Path::new(&output), &preview.png)?;
            return Ok(String::new());
        }
        Ok(clothing_core::preview::data_url(&preview.png))
    })
    .await
}

#[tauri::command]
pub(crate) async fn clothing_texture_metadata(
    s: State<'_, AppState>,
    file_id: i64,
) -> Res<Vec<clothing_core::catalog::InnerTexture>> {
    let e = s.engine.clone();
    preview_task(move || {
        let path = e.file_path(file_id)?;
        clothing_core::preview::texture_metadata(std::path::Path::new(&path))
    })
    .await
}

#[tauri::command]
pub(crate) async fn clothing_model_info(
    s: State<'_, AppState>,
    file_id: i64,
) -> Res<Vec<clothing_core::preview::DrawableInfo>> {
    let e = s.engine.clone();
    preview_task(move || e.model_info(file_id)).await
}

#[tauri::command]
pub(crate) async fn clothing_model_geometry(
    s: State<'_, AppState>,
    file_id: i64,
    drawable: usize,
    lod: String,
) -> Res<clothing_core::preview::Geometry> {
    let e = s.engine.clone();
    preview_task(move || e.model_geometry(file_id, drawable, Some(&lod))).await
}

#[tauri::command]
pub(crate) async fn clothing_model_textures(
    s: State<'_, AppState>,
    file_id: i64,
    drawable: usize,
    variant: Option<i64>,
    edge: Option<u32>,
) -> Res<clothing_core::preview::ModelTextures> {
    let e = s.engine.clone();
    preview_task(move || e.model_textures(file_id, drawable, variant, edge.unwrap_or(1024))).await
}

#[tauri::command]
pub(crate) async fn clothing_thumbnail(
    s: State<'_, AppState>,
    item_id: i64,
    variant: Option<i64>,
    mode: String,
) -> Res<serde_json::Value> {
    let e = s.engine.clone();
    preview_task(move || {
        let image = e.clothing_thumbnail(item_id, variant, &mode, false, e.settings().thumbnail_cache_mib)?;
        Ok(serde_json::json!({ "url": clothing_core::preview::data_url(&image.png), "kind": image.kind }))
    })
    .await
}

#[tauri::command]
pub(crate) async fn regenerate_thumbnails(
    app: tauri::AppHandle,
    s: State<'_, AppState>,
) -> Res<()> {
    let e = s.engine.clone();
    preview_task(move || e.invalidate_thumbnails()).await?;
    let _ = app.emit("preview-assets-changed", ());
    Ok(())
}

#[tauri::command]
pub(crate) async fn save_preview_png(path: String, png: Vec<u8>) -> Res<()> {
    preview_task(move || {
        if png.len() > 32 * 1024 * 1024 || !png.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(clothing_core::error::CoreError::Invalid(
                "Ungültiges PNG.".into(),
            ));
        }
        clothing_core::fsutil::write_atomic(std::path::Path::new(&path), &png)
    })
    .await
}

/// Marketing profiles and templates, shared by all projects.
#[tauri::command]
pub(crate) async fn marketing_read(s: State<'_, AppState>) -> Res<serde_json::Value> {
    let path = s.engine.paths().data_dir.join("marketing.json");
    preview_task(move || {
        if !path.exists() {
            return Ok(serde_json::Value::Null);
        }
        clothing_core::fsutil::read_json(&path)
    })
    .await
}

#[tauri::command]
pub(crate) async fn marketing_save(
    s: State<'_, AppState>,
    document: serde_json::Value,
) -> Res<()> {
    let path = s.engine.paths().data_dir.join("marketing.json");
    preview_task(move || clothing_core::fsutil::write_json_atomic(&path, &document)).await
}

#[tauri::command]
pub(crate) async fn ymt_compare(
    left: PathBuf,
    right: PathBuf,
) -> Res<clothing_core::inspect::YmtComparison> {
    preview_task(move || clothing_core::inspect::ymt_compare(&left, &right)).await
}

#[tauri::command]
pub(crate) async fn ymt_convert(path: PathBuf, out: PathBuf) -> Res<&'static str> {
    preview_task(move || clothing_core::inspect::ymt_convert(&path, &out)).await
}

#[tauri::command]
pub(crate) async fn marketing_export(dir: String, name: String, image: String) -> Res<String> {
    preview_task(move || {
        let path = clothing_core::fsutil::write_new_image(std::path::Path::new(&dir), &name, &image)?;
        Ok(path.display().to_string())
    })
    .await
}

#[tauri::command]
pub(crate) async fn static_crossings(s:State<'_,AppState>,ids:Vec<i64>,path:Option<String>,body:Option<Body>)->Res<clothing_core::preview::clipping::Report>{
 let engine=s.engine.clone();
 let report=preview_task(move||{
 let parts=body.map(|b|engine.freemode(&b.gender,b.appearance,&b.exclude)).transpose()?.unwrap_or_default();
 engine.crossings_with_body(&ids,parts)
 }).await?;
 if let Some(path)=path{super::write_json_new(path,&report)?;}
 Ok(report)
}

#[derive(serde::Deserialize)]
pub(crate) struct Body{gender:String,#[serde(flatten)] appearance:clothing_core::preview::freemode::Appearance,exclude:Vec<String>}
#[tauri::command]
pub(crate) async fn freemode_skeleton(s:State<'_,AppState>,gender:String)->Res<Vec<clothing_core::preview::freemode::Joint>> {
    let e=s.engine.clone();
    preview_task(move||e.freemode_skeleton(&gender)).await
}
#[tauri::command]
pub(crate) async fn freemode(s:State<'_,AppState>,body:Body)->Res<Vec<clothing_core::preview::freemode::BodyPart>>{
 let e=s.engine.clone();
 preview_task(move||e.freemode(&body.gender,body.appearance,&body.exclude)).await
}
