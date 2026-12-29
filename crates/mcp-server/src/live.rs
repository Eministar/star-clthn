//! The live window: the user watches what the assistant does. It is an instance
//! of the desktop app of its own (`--mcp-view`), so it works the same for the
//! in-app endpoint and for a headless server. The steps come from the audit log,
//! design work is handed over as files in the MCP data folder.

use crate::{CallCtx, McpServer};
use clothing_core::locks;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

/// Held by the open window.
pub const LOCK: &str = "mcp-view";
/// Includes the start of the window. Clients usually give up after a minute.
const WAIT: Duration = Duration::from_secs(55);

fn folder(mcp_dir: &Path) -> PathBuf {
    mcp_dir.join("live")
}

impl McpServer {
    /// The desktop executable that shows the live window.
    pub fn set_viewer(&self, exe: PathBuf) {
        let _ = self.viewer.set(exe);
    }

    /// Opens the window once per session, so closing it is respected. `needed`: the work happens in it.
    pub(crate) fn show_live(&self, session: &str, needed: bool) -> Result<(), String> {
        let Some(exe) = self.viewer.get() else {
            return if needed {
                Err("Das Gestalten braucht das Live-Fenster der Desktop-App. Den MCP-Server über die Desktop-App (--mcp-stdio oder HTTP) starten.".into())
            } else {
                Ok(())
            };
        };
        let first = self.shown.lock().unwrap().insert(session.to_string());
        if !needed && !(first && self.engine.settings().mcp.live_view) {
            return Ok(());
        }
        // Serialises parallel calls. A window that is still starting does not hold its lock yet.
        let mut started = self.viewer_started.lock().unwrap();
        if started.is_some_and(|t| t.elapsed() < Duration::from_secs(10))
            || locks::is_locked(&self.engine.paths().data_dir, LOCK)
        {
            return Ok(());
        }
        Command::new(exe)
            .arg("--mcp-view")
            .arg("--data-dir")
            .arg(&self.engine.paths().data_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Das Live-Fenster konnte nicht geöffnet werden: {e}"))?;
        *started = Some(Instant::now());
        Ok(())
    }
}

/// Hands a design to the window and waits for the result.
pub(crate) fn design(ctx: &CallCtx, mut request: Value) -> Result<Value, String> {
    let dir = folder(&ctx.server.engine.paths().mcp_dir());
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let id = uuid::Uuid::new_v4().simple().to_string();
    request["id"] = json!(id);
    let ask = dir.join(format!("{id}.request"));
    let answer = dir.join(format!("{id}.answer"));
    clothing_core::fsutil::write_atomic(&ask, request.to_string().as_bytes()).map_err(|e| e.to_string())?;
    let result = (|| {
        ctx.server.show_live(&ctx.session, true)?;
        let start = Instant::now();
        while start.elapsed() < WAIT {
            if ctx.cancelled() {
                return Err("Abgebrochen".into());
            }
            if let Ok(text) = std::fs::read_to_string(&answer) {
                let v: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
                return match v["error"].as_str() {
                    Some(e) => Err(e.into()),
                    None => Ok(v),
                };
            }
            ctx.progress(start.elapsed().as_secs(), WAIT.as_secs(), "Das Live-Fenster gestaltet");
            std::thread::sleep(Duration::from_millis(150));
        }
        Err("Das Live-Fenster hat nicht geantwortet. Ist es noch offen? Dann bitte noch einmal versuchen.".into())
    })();
    let _ = std::fs::remove_file(&ask);
    let _ = std::fs::remove_file(&answer);
    result
}

/// Window side: the oldest waiting design. Taking it removes it.
pub fn take_request(mcp_dir: &Path) -> Option<Value> {
    let mut waiting: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(folder(mcp_dir))
        .ok()?
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "request"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    waiting.sort();
    for (written, path) in waiting {
        let text = std::fs::read_to_string(&path).ok();
        let _ = std::fs::remove_file(&path);
        // Left behind by a server that was killed.
        if written.elapsed().unwrap_or_default() < WAIT {
            return serde_json::from_str(&text?).ok();
        }
    }
    None
}

/// Window side: the result of a design.
pub fn give_answer(mcp_dir: &Path, id: &str, answer: &Value) -> Result<(), String> {
    if id.is_empty() || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("id".into());
    }
    let path = folder(mcp_dir).join(format!("{id}.answer"));
    clothing_core::fsutil::write_atomic(&path, answer.to_string().as_bytes()).map_err(|e| e.to_string())
}

/// The calling program waits until its pipes close, so the window must not inherit them.
#[cfg(windows)]
pub(crate) fn keep_pipes_private() {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    extern "system" {
        fn SetHandleInformation(handle: *mut std::ffi::c_void, mask: u32, flags: u32) -> i32;
    }
    for h in [
        std::io::stdin().as_raw_handle(),
        std::io::stdout().as_raw_handle(),
        std::io::stderr().as_raw_handle(),
    ] {
        // SAFETY: the standard handles stay open for the life of the process; 1 = HANDLE_FLAG_INHERIT.
        unsafe { SetHandleInformation(h.cast(), 1, 0) };
    }
}
#[cfg(not(windows))]
pub(crate) fn keep_pipes_private() {}
