//! MCP server for STAR Clothing Manager.
//!
//! One transport-independent server ([`McpServer`]) on top of the same core
//! engine the desktop app uses; two transports: stdio ([`stdio`]) and
//! Streamable HTTP ([`http`]). Every tool maps onto existing engine/core
//! functions – there is no second implementation of business logic.
//!
//! Safety model:
//! - Permission levels read / edit / full (settings, changeable only in the app).
//! - Every write goes through *plan → preview → confirmation → execution →
//!   validation*: a preview tool returns a `planId` and a `confirmationToken`;
//!   only the matching token executes that exact plan, and the core re-plans
//!   and refuses if files changed in between.
//! - Paths are limited to the projects folder, the open project's sources and
//!   folders released in the app.
//! - Every tool call is written to an audit log.

pub mod audit;
pub mod http;
pub mod inspector;
pub mod live;
pub mod schema;
pub mod stdio;
pub mod tools;

use clothing_core::settings::McpPermission;
use clothing_core::Engine;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub const SERVER_NAME: &str = "star-clothing-manager";
pub const SUPPORTED_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];
pub const LATEST_VERSION: &str = "2025-06-18";

pub const INSTRUCTIONS: &str = "STAR Clothing Manager: GTA V / FiveM clothing packs (YDD models, YTD textures, YMT metadata).\n\
Typical flow: get_project (or list_projects + open_project) → list_clothing / search_clothing → get_clothing → get_texture_preview.\n\
Every change is planned first: preview_* tools return planId + confirmationToken and a summary; show the summary to the user, then call the matching apply tool (apply_plan, fix_errors, apply_variant_change, append_clothing_pack, undo_operation) with both values.\n\
To put logos, images or text on clothing use design_clothing: the user watches it live on the 3D model, and it returns pictures to check.\n\
Long tasks return a jobId; use wait_for_job / get_job_status / cancel_job.\n\
Results are only technically validated – nothing here confirms in-game (FiveM) compatibility.";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub id: String,
    pub transport: String,
    pub client_name: Option<String>,
    pub client_version: Option<String>,
    pub protocol_version: String,
    pub started_at: String,
    pub last_seen: String,
    pub calls: u64,
}

/// A plan waiting for confirmation.
pub struct StoredPlan {
    pub id: String,
    pub token: String,
    pub kind: String,
    pub destructive: bool,
    pub created: Instant,
    pub payload: tools::PlanPayload,
}

const PLAN_TTL_SECS: u64 = 30 * 60;
const MAX_PLANS: usize = 64;

pub type ActivityHook = Arc<dyn Fn(&str) + Send + Sync>;

pub struct McpServer {
    pub engine: Arc<Engine>,
    pub audit: audit::Audit,
    sessions: Mutex<HashMap<String, SessionInfo>>,
    plans: Mutex<HashMap<String, StoredPlan>>,
    cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
    tools: Vec<tools::ToolDef>,
    on_activity: Mutex<Option<ActivityHook>>,
    viewer: std::sync::OnceLock<std::path::PathBuf>,
    viewer_started: Mutex<Option<Instant>>,
    /// Sessions the live window was opened for.
    shown: Mutex<std::collections::HashSet<String>>,
    /// "app" (inside the desktop app) or "headless"
    pub host: String,
}

/// Context of one request.
pub struct CallCtx<'a> {
    pub server: &'a McpServer,
    pub session: String,
    pub progress_token: Option<Value>,
    pub notify: &'a (dyn Fn(Value) + Sync),
    pub cancel: Arc<AtomicBool>,
}

impl CallCtx<'_> {
    pub fn progress(&self, done: u64, total: u64, message: &str) {
        if let Some(t) = &self.progress_token {
            (self.notify)(json!({
                "jsonrpc": "2.0",
                "method": "notifications/progress",
                "params": { "progressToken": t, "progress": done, "total": total.max(1), "message": message }
            }));
        }
    }
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

fn rpc_error(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn rpc_ok(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

impl McpServer {
    pub fn new(engine: Arc<Engine>, host: &str) -> Arc<Self> {
        let audit = audit::Audit::new(engine.paths().mcp_dir());
        Arc::new(Self {
            engine,
            audit,
            sessions: Mutex::new(HashMap::new()),
            plans: Mutex::new(HashMap::new()),
            cancels: Mutex::new(HashMap::new()),
            tools: tools::all(),
            on_activity: Mutex::new(None),
            viewer: Default::default(),
            viewer_started: Mutex::new(None),
            shown: Default::default(),
            host: host.into(),
        })
    }

    /// Called after state-changing tool calls (the desktop app refreshes its UI).
    pub fn set_activity_hook(&self, f: ActivityHook) {
        *self.on_activity.lock().unwrap() = Some(f);
    }
    pub(crate) fn activity(&self, what: &str) {
        if let Some(f) = self.on_activity.lock().unwrap().clone() {
            f(what);
        }
    }

    pub fn permission(&self) -> McpPermission {
        self.engine.settings().mcp.permission
    }

    pub fn tool_defs(&self) -> &[tools::ToolDef] {
        &self.tools
    }

    pub fn sessions(&self) -> Vec<SessionInfo> {
        let mut v: Vec<SessionInfo> = self.sessions.lock().unwrap().values().cloned().collect();
        v.sort_by(|a, b| b.last_seen.cmp(&a.last_seen));
        v
    }

    pub fn open_session(&self, transport: &str) -> String {
        let id = uuid::Uuid::new_v4().simple().to_string();
        let now = chrono::Utc::now().to_rfc3339();
        self.sessions.lock().unwrap().insert(
            id.clone(),
            SessionInfo {
                id: id.clone(),
                transport: transport.into(),
                client_name: None,
                client_version: None,
                protocol_version: LATEST_VERSION.into(),
                started_at: now.clone(),
                last_seen: now,
                calls: 0,
            },
        );
        id
    }

    pub fn has_session(&self, id: &str) -> bool {
        self.sessions.lock().unwrap().contains_key(id)
    }

    pub fn close_session(&self, id: &str) {
        if let Some(s) = self.sessions.lock().unwrap().remove(id) {
            self.audit.event(
                "session_end",
                &s.transport,
                id,
                s.client_name.as_deref(),
                "",
            );
        }
    }

    // ---- plans ---------------------------------------------------------

    pub(crate) fn store_plan(
        &self,
        kind: &str,
        destructive: bool,
        payload: tools::PlanPayload,
    ) -> (String, String) {
        let mut plans = self.plans.lock().unwrap();
        plans.retain(|_, p| p.created.elapsed().as_secs() < PLAN_TTL_SECS);
        while plans.len() >= MAX_PLANS {
            let oldest = plans
                .values()
                .min_by_key(|p| p.created)
                .map(|p| p.id.clone())
                .unwrap();
            plans.remove(&oldest);
        }
        let id = format!("plan_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        let token = uuid::Uuid::new_v4().simple().to_string()[..16].to_string();
        plans.insert(
            id.clone(),
            StoredPlan {
                id: id.clone(),
                token: token.clone(),
                kind: kind.into(),
                destructive,
                created: Instant::now(),
                payload,
            },
        );
        (id, token)
    }

    /// Take a plan for execution (checks token, age and permission).
    pub(crate) fn take_plan(
        &self,
        id: &str,
        token: &str,
        kinds: &[&str],
    ) -> Result<StoredPlan, String> {
        let mut plans = self.plans.lock().unwrap();
        let p = plans.get(id).ok_or_else(|| {
            format!("Plan {id} ist unbekannt oder abgelaufen. Bitte die Vorschau erneut erstellen.")
        })?;
        if p.created.elapsed().as_secs() >= PLAN_TTL_SECS {
            plans.remove(id);
            return Err(
                "Der Plan ist abgelaufen (30 Minuten). Bitte die Vorschau erneut erstellen.".into(),
            );
        }
        if p.token != token {
            return Err("Der Bestätigungscode passt nicht zu diesem Plan.".into());
        }
        if !kinds.is_empty() && !kinds.contains(&p.kind.as_str()) {
            return Err(format!(
                "Plan {id} ist vom Typ {}, dieses Werkzeug führt {} aus.",
                p.kind,
                kinds.join("/")
            ));
        }
        if p.destructive && self.permission() < McpPermission::Full {
            return Err("Dieser Plan enthält destruktive Änderungen (Löschen, Indexänderungen, verlustbehaftete Kompression oder Wiederherstellung). Dafür ist die Berechtigung „Erweiterter Zugriff“ nötig – der Nutzer kann sie in der App unter Integrationen → MCP freigeben.".into());
        }
        Ok(plans.remove(id).unwrap())
    }

    pub(crate) fn with_plan<R>(
        &self,
        id: &str,
        f: impl FnOnce(&StoredPlan) -> R,
    ) -> Result<R, String> {
        let plans = self.plans.lock().unwrap();
        plans
            .get(id)
            .map(f)
            .ok_or_else(|| format!("Plan {id} ist unbekannt oder abgelaufen."))
    }

    // ---- protocol ------------------------------------------------------

    /// Handle one JSON-RPC message. Returns the response for requests,
    /// `None` for notifications and responses. `notify` sends server
    /// notifications (progress) on the same channel.
    pub fn handle(
        &self,
        session: &str,
        msg: &Value,
        notify: &(dyn Fn(Value) + Sync),
    ) -> Option<Value> {
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(Value::as_str);
        if msg.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return Some(rpc_error(
                &id.unwrap_or(Value::Null),
                -32600,
                "Invalid Request: jsonrpc must be \"2.0\"",
            ));
        }
        let Some(method) = method else {
            // a response from the client (we never send requests) – ignore
            return None;
        };
        if let Some(s) = self.sessions.lock().unwrap().get_mut(session) {
            s.last_seen = chrono::Utc::now().to_rfc3339();
        }
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        let Some(id) = id else {
            self.notification(session, method, &params);
            return None;
        };
        let res = match method {
            "initialize" => Ok(self.initialize(session, &params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(self.list_tools()),
            "tools/call" => self.call_tool(session, &id, &params, notify),
            "logging/setLevel" => Ok(json!({})),
            "resources/list" => Ok(json!({ "resources": [] })),
            "resources/templates/list" => Ok(json!({ "resourceTemplates": [] })),
            "prompts/list" => Ok(json!({ "prompts": [] })),
            _ => Err((-32601, format!("Method not found: {method}"))),
        };
        Some(match res {
            Ok(r) => rpc_ok(&id, r),
            Err((code, m)) => rpc_error(&id, code, &m),
        })
    }

    fn notification(&self, _session: &str, method: &str, params: &Value) {
        if method == "notifications/cancelled" {
            if let Some(rid) = params.get("requestId") {
                let key = format!("{_session}:{rid}");
                if let Some(c) = self.cancels.lock().unwrap().get(&key) {
                    c.store(true, Ordering::Relaxed);
                }
            }
        }
    }

    fn initialize(&self, session: &str, params: &Value) -> Value {
        let wanted = params
            .get("protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or(LATEST_VERSION);
        let version = if SUPPORTED_VERSIONS.contains(&wanted) {
            wanted
        } else {
            LATEST_VERSION
        };
        let client = params.get("clientInfo");
        let name = client
            .and_then(|c| c.get("name"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let cver = client
            .and_then(|c| c.get("version"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let transport = {
            let mut s = self.sessions.lock().unwrap();
            let e = s.entry(session.to_string()).or_insert_with(|| SessionInfo {
                id: session.into(),
                transport: "stdio".into(),
                client_name: None,
                client_version: None,
                protocol_version: version.into(),
                started_at: chrono::Utc::now().to_rfc3339(),
                last_seen: chrono::Utc::now().to_rfc3339(),
                calls: 0,
            });
            e.client_name = name.clone();
            e.client_version = cver.clone();
            e.protocol_version = version.into();
            e.transport.clone()
        };
        self.audit.event(
            "session_start",
            &transport,
            session,
            name.as_deref(),
            &format!("{} {version}", cver.unwrap_or_default()),
        );
        json!({
            "protocolVersion": version,
            "capabilities": { "tools": { "listChanged": false }, "logging": {} },
            "serverInfo": { "name": SERVER_NAME, "title": "STAR Clothing Manager", "version": env!("CARGO_PKG_VERSION") },
            "instructions": INSTRUCTIONS,
        })
    }

    fn list_tools(&self) -> Value {
        let level = self.permission();
        let tools: Vec<Value> = self
            .tools
            .iter()
            .filter(|t| t.level <= level)
            .map(|t| {
                json!({
                    "name": t.name,
                    "title": t.title,
                    "description": t.description,
                    "inputSchema": t.input_schema,
                    "annotations": {
                        "title": t.title,
                        "readOnlyHint": t.read_only,
                        "destructiveHint": t.destructive,
                        "idempotentHint": t.read_only,
                        "openWorldHint": false,
                    }
                })
            })
            .collect();
        json!({ "tools": tools })
    }

    fn call_tool(
        &self,
        session: &str,
        id: &Value,
        params: &Value,
        notify: &(dyn Fn(Value) + Sync),
    ) -> Result<Value, (i64, String)> {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or((-32602, "Invalid params: name missing".to_string()))?;
        let tool = self
            .tools
            .iter()
            .find(|t| t.name == name)
            .ok_or_else(|| (-32602, format!("Unknown tool: {name}")))?;
        let args = schema::args_obj(params.get("arguments"));
        let started = Instant::now();
        let client = self.sessions.lock().unwrap().get_mut(session).map(|s| {
            s.calls += 1;
            s.client_name.clone().unwrap_or_default()
        });
        let transport = self
            .sessions
            .lock()
            .unwrap()
            .get(session)
            .map(|s| s.transport.clone())
            .unwrap_or_default();
        let call = uuid::Uuid::new_v4().simple().to_string()[..12].to_string();
        let project = self.engine.current().ok();
        self.audit.start(
            &transport,
            session,
            client.as_deref(),
            tool,
            &args,
            project.as_ref().map(|p| p.root.as_path()),
            &call,
        );
        // The connection check of the app itself is nothing to watch.
        if name != "diagnose_connection" {
            if let Err(e) = self.show_live(session, false) {
                tracing::warn!("{e}");
            }
        }
        let level = self.permission();
        let outcome: Result<tools::ToolOutput, String> = if tool.level > level {
            Err(format!(
                "Das Werkzeug {name} benötigt die Berechtigung „{}“, freigegeben ist „{}“. Der Nutzer kann die Stufe in der App unter Integrationen → MCP ändern.",
                level_name(tool.level),
                level_name(level)
            ))
        } else if let Err(e) = schema::validate(&tool.input_schema, &args, "") {
            Err(format!("Ungültige Argumente: {e}"))
        } else {
            let cancel = Arc::new(AtomicBool::new(false));
            let key = format!("{session}:{id}");
            self.cancels
                .lock()
                .unwrap()
                .insert(key.clone(), cancel.clone());
            let ctx = CallCtx {
                server: self,
                session: session.into(),
                progress_token: params
                    .get("_meta")
                    .and_then(|m| m.get("progressToken"))
                    .cloned(),
                notify,
                cancel,
            };
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                (tool.handler)(&ctx, &args)
            }))
            .unwrap_or_else(|_| Err("Interner Fehler im Werkzeug (siehe Protokoll).".into()));
            self.cancels.lock().unwrap().remove(&key);
            r
        };
        let ms = started.elapsed().as_millis() as u64;
        self.audit.call(
            &transport,
            session,
            client.as_deref(),
            name,
            tool.level,
            &args,
            outcome.as_ref().err().map(String::as_str),
            ms,
            &call,
        );
        if !tool.read_only && outcome.is_ok() {
            self.activity(name);
        }
        Ok(match outcome {
            Ok(out) => out.into_result(),
            Err(e) => json!({ "content": [{ "type": "text", "text": e }], "isError": true }),
        })
    }
}

pub fn level_name(l: McpPermission) -> &'static str {
    match l {
        McpPermission::Read => "Nur Lesen",
        McpPermission::Edit => "Bearbeiten",
        McpPermission::Full => "Erweiterter Zugriff",
    }
}

/// Logging for a stand-alone server: file only (stdout belongs to the protocol).
pub fn init_file_logging(
    paths: &clothing_core::settings::AppPaths,
) -> Option<tracing_appender::non_blocking::WorkerGuard> {
    let dir = paths.logs_dir();
    std::fs::create_dir_all(&dir).ok()?;
    let appender = tracing_appender::rolling::daily(dir, "mcp.log");
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_ansi(false)
        .try_init();
    Some(guard)
}

/// Command line entry for a headless server (used by `star-mcp` and by the
/// desktop executable with `--mcp-stdio`, which is also the `viewer` for the
/// live window). Returns the process exit code.
pub fn run_cli(args: &[String], viewer: Option<std::path::PathBuf>) -> i32 {
    let mut http = false;
    let mut port: Option<u16> = None;
    let mut project: Option<String> = None;
    let mut data_dir: Option<String> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--http" => http = true,
            "--stdio" | "--mcp-stdio" => {}
            "--port" => port = it.next().and_then(|p| p.parse().ok()),
            "--project" => project = it.next().cloned(),
            "--data-dir" => data_dir = it.next().cloned(),
            "--help" | "-h" => {
                eprintln!("star-mcp [--http [--port N]] [--project <dir>] [--data-dir <dir>]");
                return 0;
            }
            other => {
                eprintln!("unknown argument {other}");
                return 2;
            }
        }
    }
    let paths = match data_dir {
        Some(d) => clothing_core::settings::AppPaths::at(d),
        None => clothing_core::settings::AppPaths::default_location(),
    };
    let _guard = init_file_logging(&paths);
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        http,
        "headless MCP server starting"
    );
    let engine = Arc::new(Engine::new(paths));
    if let Some(p) = project {
        if let Err(e) = engine.open_project(&p) {
            eprintln!("Projekt kann nicht geöffnet werden: {e}");
            return 1;
        }
    }
    let server = McpServer::new(engine.clone(), "headless");
    if let Some(exe) = viewer {
        live::keep_pipes_private();
        server.set_viewer(exe);
    }
    if http {
        let s = engine.settings();
        let token = (s.mcp.require_token || s.mcp.allow_network)
            .then(|| s.mcp.token.clone())
            .filter(|t| !t.is_empty());
        let cfg = http::HttpConfig {
            port: port.unwrap_or(s.mcp.port),
            allow_network: s.mcp.allow_network,
            token,
        };
        match http::HttpServer::start(server, cfg) {
            Ok(h) => {
                eprintln!("STAR Clothing Manager MCP: {}", h.url());
                loop {
                    std::thread::park();
                }
            }
            Err(e) => {
                eprintln!("{e}");
                1
            }
        }
    } else {
        let stdin = std::io::stdin();
        stdio::serve(server, stdin.lock(), std::io::stdout());
        0
    }
}
