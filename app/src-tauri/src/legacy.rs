//! Explicit desktop-only trust boundary. No DLL selection through MCP or project data.
use super::{AppState, Res, State};
#[tauri::command]
pub(crate) fn legacy_status(s: State<AppState>) -> serde_json::Value {
    serde_json::json!({"available":cfg!(legacy_bridge),"count":s.engine.legacy_count().ok()})
}
#[tauri::command]
pub(crate) async fn index_game(
    app: tauri::AppHandle,
    s: State<'_, AppState>,
) -> Res<Option<usize>> {
    #[cfg(not(legacy_bridge))]
    {
        let _ = (app, s);
        super::map(Err(clothing_core::CoreError::Invalid(
            "Build without CodeWalker adapter".into(),
        )))
    }
    #[cfg(legacy_bridge)]
    {
        use tauri_plugin_dialog::DialogExt;
        let e = s.engine.clone();
        super::preview::preview_task(move || {
            let library = app
                .dialog()
                .file()
                .set_title("Select trusted CodeWalker.Core.dll")
                .add_filter("CodeWalker.Core.dll", &["dll"])
                .blocking_pick_file();
            let Some(file) = library else { return Ok(None) };
            let file = file
                .into_path()
                .map_err(|e| clothing_core::CoreError::Invalid(e.to_string()))?;
            build_index(&e, &file).map(Some)
        })
        .await
    }
}

#[cfg(legacy_bridge)]
fn build_index(
    engine: &clothing_core::Engine,
    library: &std::path::Path,
) -> clothing_core::Result<usize> {
    use clothing_core::CoreError;
    use std::{os::windows::process::CommandExt, process::Command};
    let invalid = |s: &str| CoreError::Invalid(s.to_owned());
    if !library.is_absolute()
        || library.to_string_lossy().starts_with(r"\\")
        || !library
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("CodeWalker.Core.dll"))
    {
        return Err(invalid("Select local CodeWalker.Core.dll"));
    }
    let root = clothing_core::settings::gta_installation(engine.settings().gta_dir.as_deref())
        .ok_or_else(|| invalid("GTA V Legacy"))?;
    let dir = tempfile::tempdir().map_err(|e| invalid(&e.to_string()))?;
    for (name, bytes) in [
        (
            "Index.dll",
            include_bytes!(concat!(env!("OUT_DIR"), "/Index.dll")).as_slice(),
        ),
        (
            "Index.runtimeconfig.json",
            include_bytes!(concat!(env!("OUT_DIR"), "/Index.runtimeconfig.json")).as_slice(),
        ),
    ] {
        let file = dir.path().join(name);
        std::fs::write(&file, bytes).map_err(|e| CoreError::io(&file, e))?;
    }
    let host = std::path::PathBuf::from(
        std::env::var_os("ProgramFiles").ok_or_else(|| invalid("Program Files"))?,
    )
    .join("dotnet/dotnet.exe");
    let output = Command::new(host)
        .creation_flags(0x08000000)
        .current_dir(dir.path())
        .arg("Index.dll")
        .arg(&root)
        .arg(library)
        .output()
        .map_err(|e| invalid(&format!(".NET 8: {e}")))?;
    if !output.status.success() {
        return Err(invalid(&format!(
            "CodeWalker: {}",
            String::from_utf8_lossy(&output.stderr)
                .chars()
                .take(400)
                .collect::<String>()
        )));
    }
    engine.register_legacy(&root.join("x64v.rpf"), &output.stdout)
}
#[cfg(all(test, legacy_bridge))]
#[test]
#[ignore = "local CodeWalker and Steam only"]
fn local_index() {
    let tmp = tempfile::tempdir().unwrap();
    let engine = clothing_core::Engine::new(clothing_core::settings::AppPaths::at(tmp.path()));
    let n = build_index(
        &engine,
        std::path::Path::new(&std::env::var_os("STAR_CW_DLL").unwrap()),
    )
    .unwrap();
    assert_eq!(engine.legacy_count().unwrap(), n);
    for g in ["male", "female"] {
        assert_eq!(engine.freemode(g, Default::default(), &[]).unwrap().len(), 6);
    }
}
