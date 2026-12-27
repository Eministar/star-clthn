use super::{AppState, State, Value};
use mcp_server::inspector;
#[tauri::command]
pub(super) fn inspector_control(
    s: State<'_, AppState>,
    action: String,
    input: Option<Value>,
) -> Result<Value, String> {
    match action.as_str() {
        "start" => inspector::start(),
        "stop" => inspector::stop(),
        "status" => Ok(inspector::status()),
        "image" => {
            inspector::image(input.as_ref().and_then(Value::as_str).ok_or("id")?).map(Value::String)
        }
        "queue" => inspector::submit(
            &s.engine,
            inspector::plan(&s.engine, input.ok_or("input")?)?,
        ),
        _ => Err("Unknown inspector action".into()),
    }
}
