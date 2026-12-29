//! Audit log of MCP sessions and tool calls (JSON lines, rotated at 5 MB).
//! Stays local; argument values are shortened, tokens are never logged.

use clothing_core::settings::McpPermission;
use serde_json::{json, Value};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

const MAX_BYTES: u64 = 5 * 1024 * 1024;

pub struct Audit {
    path: PathBuf,
    lock: Mutex<()>,
}

fn shorten(v: &Value) -> Value {
    match v {
        Value::String(s) if s.chars().count() > 300 => {
            Value::String(format!("{}…", s.chars().take(300).collect::<String>()))
        }
        Value::Array(a) if a.len() > 20 => {
            let mut v: Vec<Value> = a.iter().take(20).map(shorten).collect();
            v.push(Value::String(format!("… +{}", a.len() - 20)));
            Value::Array(v)
        }
        Value::Array(a) => Value::Array(a.iter().map(shorten).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, v)| {
                    let hidden = k.to_ascii_lowercase().contains("token");
                    (
                        k.clone(),
                        if hidden {
                            Value::String("***".into())
                        } else {
                            shorten(v)
                        },
                    )
                })
                .collect(),
        ),
        _ => v.clone(),
    }
}

impl Audit {
    pub fn new(dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&dir);
        Self {
            path: dir.join("audit.jsonl"),
            lock: Mutex::new(()),
        }
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    fn write(&self, v: Value) {
        let _g = self.lock.lock().unwrap();
        if std::fs::metadata(&self.path)
            .map(|m| m.len() > MAX_BYTES)
            .unwrap_or(false)
        {
            let _ = std::fs::rename(&self.path, self.path.with_extension("jsonl.1"));
        }
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
        {
            let _ = writeln!(f, "{v}");
        }
    }

    pub fn event(
        &self,
        event: &str,
        transport: &str,
        session: &str,
        client: Option<&str>,
        detail: &str,
    ) {
        self.write(json!({
            "ts": chrono::Utc::now().to_rfc3339(),
            "pid": std::process::id(),
            "event": event,
            "transport": transport,
            "session": &session[..session.len().min(8)],
            "client": client,
            "detail": detail,
        }));
    }

    /// A tool begins. Only for the live window, `tail` leaves it out.
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        &self,
        transport: &str,
        session: &str,
        client: Option<&str>,
        tool: &crate::tools::ToolDef,
        args: &Value,
        project: Option<&std::path::Path>,
        call: &str,
    ) {
        self.write(json!({
            "ts": chrono::Utc::now().to_rfc3339(),
            "pid": std::process::id(),
            "event": "tool_start",
            "transport": transport,
            "session": &session[..session.len().min(8)],
            "client": client,
            "tool": tool.name,
            "title": tool.title,
            "args": shorten(args),
            "project": project,
            "call": call,
        }));
    }

    #[allow(clippy::too_many_arguments)]
    pub fn call(
        &self,
        transport: &str,
        session: &str,
        client: Option<&str>,
        tool: &str,
        level: McpPermission,
        args: &Value,
        error: Option<&str>,
        ms: u64,
        call: &str,
    ) {
        self.write(json!({
            "ts": chrono::Utc::now().to_rfc3339(),
            "pid": std::process::id(),
            "event": "tool_call",
            "transport": transport,
            "session": &session[..session.len().min(8)],
            "client": client,
            "tool": tool,
            "level": level,
            "ok": error.is_none(),
            "error": error,
            "ms": ms,
            "args": shorten(args),
            "call": call,
        }));
    }

    /// Last `n` entries, newest first.
    pub fn tail(&self, n: usize) -> Vec<Value> {
        self.recent(n, |v| v["event"] != "tool_start")
    }

    /// Everything the live window shows, newest first.
    pub fn live(&self, n: usize) -> Vec<Value> {
        self.recent(n, |_| true)
    }

    fn recent(&self, n: usize, keep: fn(&Value) -> bool) -> Vec<Value> {
        let _g = self.lock.lock().unwrap();
        let text = std::fs::read_to_string(&self.path).unwrap_or_default();
        let mut v: Vec<Value> = text
            .lines()
            .rev()
            .filter_map(|l| serde_json::from_str(l).ok())
            .filter(keep)
            .take(n)
            .collect();
        if v.len() < n {
            if let Ok(old) = std::fs::read_to_string(self.path.with_extension("jsonl.1")) {
                v.extend(
                    old.lines()
                        .rev()
                        .filter_map(|l| serde_json::from_str(l).ok())
                        .filter(keep)
                        .take(n - v.len()),
                );
            }
        }
        v
    }
}
