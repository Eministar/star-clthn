use super::{preview::preview_task, AppState, Res, State};
use clothing_core::texstudio::layers;

#[tauri::command]
pub(crate) async fn layer_read(s: State<'_, AppState>, key: String) -> Res<serde_json::Value> {
    let engine = s.engine.clone();
    preview_task(move || layers::read(&engine, &key)).await
}
#[tauri::command]
pub(crate) async fn layer_save(
    s: State<'_, AppState>,
    key: String,
    revision: i64,
    document: String,
) -> Res<i64> {
    let engine = s.engine.clone();
    preview_task(move || layers::save(&engine, &key, revision, &document)).await
}
