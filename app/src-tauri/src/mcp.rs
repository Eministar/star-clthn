//! MCP integration of the desktop app: the in-app Streamable HTTP endpoint,
//! status/diagnostics for the MCP page and client configuration snippets.
//! The protocol and all tools live in the `mcp-server` crate.

use clothing_core::error::ErrorDto;
use clothing_core::settings::McpPermission;
use clothing_core::Engine;
use mcp_server::http::{HttpConfig, HttpServer};
use mcp_server::McpServer;
use serde::Serialize;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const SERVER_KEY: &str = "star-clothing";

pub struct McpHost {
    pub server: Arc<McpServer>,
    http: Mutex<Option<(HttpServer, HttpConfig)>>,
    last_error: Mutex<Option<String>>,
}

fn http_config(engine: &Engine) -> Option<HttpConfig> {
    let s = engine.settings().mcp;
    s.http_enabled.then(|| HttpConfig {
        port: s.port,
        allow_network: s.allow_network,
        token: (s.require_token || s.allow_network)
            .then(|| s.token.clone())
            .filter(|t| !t.is_empty()),
    })
}

fn same(a: &HttpConfig, b: &HttpConfig) -> bool {
    a.port == b.port && a.allow_network == b.allow_network && a.token == b.token
}

impl McpHost {
    pub fn new(engine: Arc<Engine>) -> Self {
        Self {
            server: McpServer::new(engine, "app"),
            http: Mutex::new(None),
            last_error: Mutex::new(None),
        }
    }

    /// Start, stop or restart the HTTP endpoint so it matches the settings.
    pub fn apply_settings(&self) {
        let want = http_config(&self.server.engine);
        let mut cur = self.http.lock().unwrap();
        if let (Some(w), Some((_, c))) = (&want, cur.as_ref()) {
            if same(w, c) {
                return;
            }
        }
        if let Some((h, _)) = cur.take() {
            h.stop();
            self.server.audit.event("http_stop", "http", "", None, "");
        }
        *self.last_error.lock().unwrap() = None;
        if let Some(cfg) = want {
            match HttpServer::start(self.server.clone(), cfg.clone()) {
                Ok(h) => {
                    self.server
                        .audit
                        .event("http_start", "http", "", None, &h.url());
                    *cur = Some((h, cfg));
                }
                Err(e) => {
                    tracing::warn!(error = %e, "MCP HTTP server not started");
                    self.server.audit.event("http_error", "http", "", None, &e);
                    *self.last_error.lock().unwrap() = Some(e);
                }
            }
        }
    }

    pub fn url(&self) -> Option<String> {
        self.http.lock().unwrap().as_ref().map(|(h, _)| h.url())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpStatus {
    enabled: bool,
    running: bool,
    url: Option<String>,
    port: u16,
    error: Option<String>,
    permission: McpPermission,
    allow_network: bool,
    require_token: bool,
    has_token: bool,
    requests: u64,
    started_at: Option<String>,
    sessions: Vec<mcp_server::SessionInfo>,
    tool_count: usize,
    tools_by_level: Value,
    exe_path: String,
    audit_path: String,
    log_path: String,
    protocol_versions: Vec<&'static str>,
    allowed_roots: Vec<String>,
}

pub fn status(h: &McpHost) -> McpStatus {
    let s = h.server.engine.settings().mcp;
    let http = h.http.lock().unwrap();
    let (running, url, requests, started_at) = match http.as_ref() {
        Some((srv, _)) => (
            true,
            Some(srv.url()),
            srv.requests.load(Ordering::Relaxed),
            Some(srv.started_at.clone()),
        ),
        None => (false, None, 0, None),
    };
    let defs = h.server.tool_defs();
    let count = |l: McpPermission| defs.iter().filter(|d| d.level == l).count();
    McpStatus {
        enabled: s.http_enabled,
        running,
        url,
        port: s.port,
        error: h.last_error.lock().unwrap().clone(),
        permission: s.permission,
        allow_network: s.allow_network,
        require_token: s.require_token || s.allow_network,
        has_token: !s.token.is_empty(),
        requests,
        started_at,
        sessions: h.server.sessions(),
        tool_count: defs.len(),
        tools_by_level: json!({
            "read": count(McpPermission::Read),
            "edit": count(McpPermission::Edit),
            "full": count(McpPermission::Full),
        }),
        exe_path: exe_path(),
        audit_path: h.server.audit.path().display().to_string(),
        log_path: h.server.engine.paths().logs_dir().display().to_string(),
        protocol_versions: mcp_server::SUPPORTED_VERSIONS.to_vec(),
        allowed_roots: mcp_server::tools::allowed_roots(&h.server.engine)
            .into_iter()
            .map(|p| p.display().to_string())
            .collect(),
    }
}

pub fn tools(h: &McpHost) -> Vec<Value> {
    let allowed = h.server.permission();
    h.server
        .tool_defs()
        .iter()
        .map(|d| {
            json!({
                "name": d.name,
                "title": d.title,
                "description": d.description,
                "level": d.level,
                "readOnly": d.read_only,
                "destructive": d.destructive,
                "available": d.level <= allowed,
            })
        })
        .collect()
}

pub fn exe_path() -> String {
    std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_default()
}

/// New random access token (2 × UUIDv4 = 244 random bits), stored in the settings.
pub fn generate_token(engine: &Engine) -> Result<String, ErrorDto> {
    let token = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let mut s = engine.settings();
    s.mcp.token = token.clone();
    engine.update_settings(s).map_err(|e| ErrorDto::from(&e))?;
    Ok(token)
}

// ---- connection tests -------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestStep {
    name: String,
    ok: bool,
    detail: String,
    ms: u64,
}

fn step(steps: &mut Vec<TestStep>, name: &str, f: impl FnOnce() -> Result<String, String>) -> bool {
    let t = std::time::Instant::now();
    let r = f();
    let ok = r.is_ok();
    steps.push(TestStep {
        name: name.into(),
        ok,
        detail: r.unwrap_or_else(|e| e),
        ms: t.elapsed().as_millis() as u64,
    });
    ok
}

/// Status, lower-case headers, body.
type HttpReply = (u16, Vec<(String, String)>, String);

/// Minimal HTTP/1.1 request against our own endpoint (no external client).
fn http_request(
    port: u16,
    method: &str,
    path: &str,
    headers: &[(&str, String)],
    body: &str,
) -> Result<HttpReply, String> {
    let addr = format!("127.0.0.1:{port}");
    let mut s = TcpStream::connect_timeout(
        &addr.parse().map_err(|e| format!("{e}"))?,
        Duration::from_secs(3),
    )
    .map_err(|e| format!("Verbindung zu {addr} fehlgeschlagen: {e}"))?;
    s.set_read_timeout(Some(Duration::from_secs(15))).ok();
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, rest) = text
        .split_once("\r\n\r\n")
        .ok_or("ungültige HTTP-Antwort")?;
    let mut lines = head.lines();
    let status: u16 = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse().ok())
        .ok_or("ungültige Statuszeile")?;
    let hdrs: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    let chunked = hdrs
        .iter()
        .any(|(k, v)| k == "transfer-encoding" && v.eq_ignore_ascii_case("chunked"));
    let body = if chunked {
        dechunk(rest)
    } else {
        rest.to_string()
    };
    Ok((status, hdrs, body))
}

fn dechunk(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some((size, after)) = rest.split_once("\r\n") {
        let n = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
        if n == 0 || after.len() < n {
            break;
        }
        out.push_str(&after[..n]);
        rest = after[n..].trim_start_matches("\r\n");
    }
    out
}

/// Tests the running HTTP endpoint like a real client would:
/// health → initialize → initialized → tools/list → diagnose_connection → DELETE.
pub fn test_http(h: &McpHost) -> Vec<TestStep> {
    let mut steps = Vec::new();
    let cfg = h.http.lock().unwrap().as_ref().map(|(_, c)| c.clone());
    let Some(cfg) = cfg else {
        steps.push(TestStep {
            name: "Server".into(),
            ok: false,
            detail: h
                .last_error
                .lock()
                .unwrap()
                .clone()
                .unwrap_or_else(|| "HTTP-Endpunkt ist ausgeschaltet.".into()),
            ms: 0,
        });
        return steps;
    };
    let port = cfg.port;
    let mut auth: Vec<(&str, String)> = vec![
        ("Content-Type", "application/json".into()),
        ("Accept", "application/json, text/event-stream".into()),
    ];
    if let Some(t) = &cfg.token {
        auth.push(("Authorization", format!("Bearer {t}")));
    }
    if !step(&mut steps, "GET /health", || {
        let (st, _, body) = http_request(port, "GET", "/health", &[], "")?;
        (st == 200)
            .then(|| body.clone())
            .ok_or(format!("HTTP {st}: {body}"))
    }) {
        return steps;
    }
    if cfg.token.is_some() {
        step(&mut steps, "Zugriff ohne Token wird abgelehnt", || {
            let (st, _, _) = http_request(
                port,
                "POST",
                "/mcp",
                &auth[..2],
                r#"{"jsonrpc":"2.0","id":0,"method":"ping"}"#,
            )?;
            (st == 401)
                .then(|| "HTTP 401".to_string())
                .ok_or(format!("HTTP {st} statt 401"))
        });
    }
    // Without a token, the Origin check is the protection against DNS rebinding.
    // With a token, the token takes that role (network clients have other origins).
    if cfg.token.is_none() {
        step(&mut steps, "Fremder Origin wird abgelehnt", || {
            let mut hs = auth.clone();
            hs.push(("Origin", "https://example.com".into()));
            let (st, _, _) = http_request(
                port,
                "POST",
                "/mcp",
                &hs,
                r#"{"jsonrpc":"2.0","id":0,"method":"ping"}"#,
            )?;
            (st == 403)
                .then(|| "HTTP 403".to_string())
                .ok_or(format!("HTTP {st} statt 403"))
        });
    }
    let mut session = String::new();
    let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "protocolVersion": mcp_server::LATEST_VERSION,
        "capabilities": {},
        "clientInfo": {"name": "star-selftest", "version": env!("CARGO_PKG_VERSION")}
    }});
    if !step(&mut steps, "initialize", || {
        let (st, hs, body) = http_request(port, "POST", "/mcp", &auth, &init.to_string())?;
        if st != 200 {
            return Err(format!("HTTP {st}: {body}"));
        }
        session = hs
            .iter()
            .find(|(k, _)| k == "mcp-session-id")
            .map(|(_, v)| v.clone())
            .ok_or("keine Mcp-Session-Id")?;
        let v: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        Ok(format!(
            "Protokoll {} · Server {} {}",
            v["result"]["protocolVersion"].as_str().unwrap_or("?"),
            v["result"]["serverInfo"]["name"].as_str().unwrap_or("?"),
            v["result"]["serverInfo"]["version"].as_str().unwrap_or("?")
        ))
    }) {
        return steps;
    }
    let mut with_session = auth.clone();
    with_session.push(("Mcp-Session-Id", session.clone()));
    with_session.push(("MCP-Protocol-Version", mcp_server::LATEST_VERSION.into()));
    step(&mut steps, "notifications/initialized", || {
        let (st, _, body) = http_request(
            port,
            "POST",
            "/mcp",
            &with_session,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        )?;
        (st == 202)
            .then(|| "HTTP 202".to_string())
            .ok_or(format!("HTTP {st}: {body}"))
    });
    step(&mut steps, "tools/list", || {
        let (st, _, body) = http_request(
            port,
            "POST",
            "/mcp",
            &with_session,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        )?;
        let v: Value = serde_json::from_str(&body).map_err(|e| format!("HTTP {st}: {e}"))?;
        let n = v["result"]["tools"]
            .as_array()
            .map(Vec::len)
            .ok_or(format!("HTTP {st}: {body}"))?;
        Ok(format!("{n} Werkzeuge sichtbar"))
    });
    step(&mut steps, "tools/call diagnose_connection", || {
        let (st, _, body) = http_request(
            port,
            "POST",
            "/mcp",
            &with_session,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"diagnose_connection","arguments":{}}}"#,
        )?;
        let v: Value = serde_json::from_str(&body).map_err(|e| format!("HTTP {st}: {e}"))?;
        if v["result"]["isError"].as_bool().unwrap_or(true) {
            return Err(body);
        }
        let sc = &v["result"]["structuredContent"];
        Ok(format!(
            "Berechtigung {} · Projekt {}",
            sc["permission"].as_str().unwrap_or("?"),
            sc["project"]["name"].as_str().unwrap_or("keins geöffnet")
        ))
    });
    step(&mut steps, "Sitzung beenden (DELETE)", || {
        let (st, _, _) = http_request(port, "DELETE", "/mcp", &with_session, "")?;
        (st == 200 || st == 204)
            .then(|| format!("HTTP {st}"))
            .ok_or(format!("HTTP {st}"))
    });
    steps
}

/// Starts this executable as a headless stdio server (exactly what a client
/// configured with `--mcp-stdio` does) and talks to it.
pub fn test_stdio() -> Vec<TestStep> {
    let mut steps = Vec::new();
    let exe = exe_path();
    let mut child = None;
    if !step(&mut steps, "Prozess starten", || {
        let c = std::process::Command::new(&exe)
            .arg("--mcp-stdio")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| format!("{exe}: {e}"))?;
        let pid = c.id();
        child = Some(c);
        Ok(format!("{exe} --mcp-stdio (PID {pid})"))
    }) {
        return steps;
    }
    let mut c = child.unwrap();
    let mut stdin = c.stdin.take().unwrap();
    let stdout = c.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut send = |v: Value| -> Result<(), String> {
        writeln!(stdin, "{v}").map_err(|e| e.to_string())?;
        stdin.flush().map_err(|e| e.to_string())
    };
    let recv = |id: i64| -> Result<Value, String> {
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            let line = rx
                .recv_timeout(left)
                .map_err(|_| "keine Antwort innerhalb von 20 s".to_string())?;
            let v: Value = serde_json::from_str(&line).map_err(|e| format!("{e}: {line}"))?;
            if v["id"] == json!(id) {
                return Ok(v);
            }
        }
    };
    let ok_init = step(&mut steps, "initialize", || {
        send(
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "protocolVersion": mcp_server::LATEST_VERSION, "capabilities": {},
            "clientInfo": {"name": "star-selftest", "version": env!("CARGO_PKG_VERSION")}}}),
        )?;
        let v = recv(1)?;
        send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
        Ok(format!(
            "Protokoll {}",
            v["result"]["protocolVersion"].as_str().unwrap_or("?")
        ))
    });
    if ok_init {
        step(&mut steps, "tools/list", || {
            send(json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}))?;
            let v = recv(2)?;
            let n = v["result"]["tools"]
                .as_array()
                .map(Vec::len)
                .ok_or(v.to_string())?;
            Ok(format!("{n} Werkzeuge sichtbar"))
        });
    }
    drop(send);
    let _ = c.kill();
    let _ = c.wait();
    steps
}

// ---- client configuration snippets ----------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientConfig {
    id: &'static str,
    name: &'static str,
    transport: &'static str,
    /// Where the snippet goes (file path or "Terminal").
    target: String,
    language: &'static str,
    snippet: String,
    note: String,
}

#[cfg(windows)]
const CLAUDE_DESKTOP: &str = r"%APPDATA%\Claude\claude_desktop_config.json";
#[cfg(not(windows))]
const CLAUDE_DESKTOP: &str = "~/Library/Application Support/Claude/claude_desktop_config.json";
const SHELL: &str = if cfg!(windows) { "powershell" } else { "bash" };

/// Path in the notation of this system.
fn native(p: &str) -> String {
    if cfg!(windows) {
        p.replace('/', "\\")
    } else {
        p.into()
    }
}

fn home_file(p: &str) -> String {
    native(&format!("{}/{p}", if cfg!(windows) { "%USERPROFILE%" } else { "~" }))
}

fn toml_str(s: &str) -> String {
    // literal string: no escapes needed for Windows paths
    if s.contains('\'') {
        serde_json::to_string(s).unwrap()
    } else {
        format!("'{s}'")
    }
}

fn pretty(v: Value) -> String {
    serde_json::to_string_pretty(&v).unwrap()
}

/// Ready-to-use configuration for the supported clients.
/// The token is never inserted – the snippet contains `<TOKEN>`.
pub fn client_configs(h: &McpHost) -> Vec<ClientConfig> {
    let exe = exe_path();
    let s = h.server.engine.settings().mcp;
    let url = h
        .url()
        .unwrap_or_else(|| format!("http://127.0.0.1:{}/mcp", s.port));
    let token = s.require_token || s.allow_network;
    let bearer = "Bearer <TOKEN>";
    let exe_q = serde_json::to_string(&exe).unwrap();
    let stdio_json = json!({ "command": exe, "args": ["--mcp-stdio"] });
    let mut v = Vec::new();

    // Claude Code
    v.push(ClientConfig {
        id: "claude-code",
        name: "Claude Code",
        transport: "stdio",
        target: "Terminal".into(),
        language: SHELL,
        snippet: format!("claude mcp add --transport stdio --scope user {SERVER_KEY} -- {exe_q} --mcp-stdio"),
        note: "Startet die App ohne Fenster als MCP-Server, sobald Claude Code ihn braucht. Alternativ in .mcp.json des Projekts eintragen.".into(),
    });
    v.push(ClientConfig {
        id: "claude-code",
        name: "Claude Code",
        transport: "http",
        target: "Terminal".into(),
        language: SHELL,
        snippet: if token {
            format!("claude mcp add --transport http --scope user {SERVER_KEY} {url} --header \"Authorization: {bearer}\"")
        } else {
            format!("claude mcp add --transport http --scope user {SERVER_KEY} {url}")
        },
        note: "Verbindet sich mit der laufenden App (HTTP-Endpunkt muss eingeschaltet sein).".into(),
    });
    // Claude Desktop
    v.push(ClientConfig {
        id: "claude-desktop",
        name: "Claude Desktop",
        transport: "stdio",
        target: CLAUDE_DESKTOP.into(),
        language: "json",
        snippet: pretty(json!({ "mcpServers": { SERVER_KEY: stdio_json } })),
        note: "Eintrag in „mcpServers“ ergänzen und Claude Desktop neu starten.".into(),
    });
    // Cursor
    v.push(ClientConfig {
        id: "cursor",
        name: "Cursor",
        transport: "stdio",
        target: home_file(".cursor/mcp.json"),
        language: "json",
        snippet: pretty(json!({ "mcpServers": { SERVER_KEY: stdio_json } })),
        note: "Global für alle Projekte; alternativ .cursor/mcp.json im Projektordner.".into(),
    });
    let mut cursor_http = json!({ "url": url });
    if token {
        cursor_http["headers"] = json!({ "Authorization": bearer });
    }
    v.push(ClientConfig {
        id: "cursor",
        name: "Cursor",
        transport: "http",
        target: home_file(".cursor/mcp.json"),
        language: "json",
        snippet: pretty(json!({ "mcpServers": { SERVER_KEY: cursor_http } })),
        note: "Verbindet sich mit der laufenden App.".into(),
    });
    // VS Code
    v.push(ClientConfig {
        id: "vscode",
        name: "VS Code",
        transport: "stdio",
        target: native(".vscode/mcp.json"),
        language: "json",
        snippet: pretty(json!({ "servers": { SERVER_KEY: { "type": "stdio", "command": exe, "args": ["--mcp-stdio"] } } })),
        note: "Im Arbeitsbereich oder über „MCP: Open User Configuration“.".into(),
    });
    let mut vs_http = json!({ "type": "http", "url": url });
    if token {
        vs_http["headers"] = json!({ "Authorization": bearer });
    }
    v.push(ClientConfig {
        id: "vscode",
        name: "VS Code",
        transport: "http",
        target: native(".vscode/mcp.json"),
        language: "json",
        snippet: pretty(json!({ "servers": { SERVER_KEY: vs_http } })),
        note: "Verbindet sich mit der laufenden App.".into(),
    });
    // Codex
    v.push(ClientConfig {
        id: "codex",
        name: "Codex",
        transport: "stdio",
        target: home_file(".codex/config.toml"),
        language: "toml",
        snippet: format!(
            "[mcp_servers.{key}]\ncommand = {cmd}\nargs = [\"--mcp-stdio\"]\nstartup_timeout_sec = 30\n",
            key = SERVER_KEY.replace('-', "_"),
            cmd = toml_str(&exe)
        ),
        note: format!("Alternativ im Terminal: codex mcp add {} -- {exe_q} --mcp-stdio", SERVER_KEY.replace('-', "_")),
    });
    v.push(ClientConfig {
        id: "codex",
        name: "Codex",
        transport: "http",
        target: home_file(".codex/config.toml"),
        language: "toml",
        snippet: if token {
            format!(
                "[mcp_servers.{}]\nurl = \"{url}\"\nbearer_token_env_var = \"STAR_MCP_TOKEN\"\n",
                SERVER_KEY.replace('-', "_")
            )
        } else {
            format!(
                "[mcp_servers.{}]\nurl = \"{url}\"\n",
                SERVER_KEY.replace('-', "_")
            )
        },
        note: if token {
            "Token als Umgebungsvariable STAR_MCP_TOKEN setzen.".into()
        } else {
            "Verbindet sich mit der laufenden App.".into()
        },
    });
    // Gemini CLI
    v.push(ClientConfig {
        id: "gemini",
        name: "Gemini CLI",
        transport: "stdio",
        target: home_file(".gemini/settings.json"),
        language: "json",
        snippet: pretty(json!({ "mcpServers": { SERVER_KEY: { "command": exe, "args": ["--mcp-stdio"], "timeout": 600000 } } })),
        note: "Eintrag in „mcpServers“ ergänzen.".into(),
    });
    let mut gem_http = json!({ "httpUrl": url, "timeout": 600000 });
    if token {
        gem_http["headers"] = json!({ "Authorization": bearer });
    }
    v.push(ClientConfig {
        id: "gemini",
        name: "Gemini CLI",
        transport: "http",
        target: home_file(".gemini/settings.json"),
        language: "json",
        snippet: pretty(json!({ "mcpServers": { SERVER_KEY: gem_http } })),
        note: "Verbindet sich mit der laufenden App.".into(),
    });
    v
}

pub fn audit_tail(h: &McpHost, lines: usize) -> Vec<Value> {
    h.server.audit.tail(lines.clamp(1, 2000))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clothing_core::settings::AppPaths;

    fn host(port: u16, token: bool) -> (McpHost, std::path::PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("star-mcp-app-{}", uuid::Uuid::new_v4().simple()));
        let engine = Arc::new(Engine::new(AppPaths::at(&dir)));
        let mut s = engine.settings();
        s.mcp.http_enabled = true;
        s.mcp.port = port;
        engine.update_settings(s).unwrap();
        let h = McpHost::new(engine.clone());
        if token {
            generate_token(&engine).unwrap();
            let mut s = engine.settings();
            s.mcp.require_token = true;
            engine.update_settings(s).unwrap();
        }
        (h, dir)
    }

    #[test]
    fn settings_drive_http_and_selftest_passes() {
        let (h, dir) = host(47931, false);
        h.apply_settings();
        assert!(status(&h).running, "{:?}", status(&h).error);
        let steps = test_http(&h);
        assert!(
            steps.iter().all(|s| s.ok),
            "{}",
            serde_json::to_string_pretty(&steps).unwrap()
        );
        assert!(steps.iter().any(|s| s.name == "tools/list"));

        // token required → restart with token, unauthenticated request refused
        let mut s = h.server.engine.settings();
        s.mcp.require_token = true;
        h.server.engine.update_settings(s).unwrap();
        generate_token(&h.server.engine).unwrap();
        h.apply_settings();
        let steps = test_http(&h);
        assert!(
            steps.iter().all(|s| s.ok),
            "{}",
            serde_json::to_string_pretty(&steps).unwrap()
        );
        assert!(steps.iter().any(|s| s.name.contains("ohne Token")));

        // switching off stops the endpoint
        let mut s = h.server.engine.settings();
        s.mcp.http_enabled = false;
        h.server.engine.update_settings(s).unwrap();
        h.apply_settings();
        assert!(!status(&h).running);
        assert!(http_request(47931, "GET", "/health", &[], "").is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn port_in_use_is_reported() {
        let _blocker = std::net::TcpListener::bind("127.0.0.1:47932").unwrap();
        let (h, dir) = host(47932, false);
        h.apply_settings();
        let st = status(&h);
        assert!(!st.running);
        assert!(st.error.unwrap().contains("47932"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn client_configs_never_contain_the_token() {
        let (h, dir) = host(47933, true);
        let token = h.server.engine.settings().mcp.token;
        assert!(!token.is_empty());
        let cfgs = client_configs(&h);
        for id in [
            "claude-code",
            "claude-desktop",
            "cursor",
            "vscode",
            "codex",
            "gemini",
        ] {
            assert!(cfgs.iter().any(|c| c.id == id), "{id}");
        }
        for c in &cfgs {
            assert!(!c.snippet.contains(&token));
            if c.language == "json" {
                serde_json::from_str::<Value>(&c.snippet).unwrap();
            }
            if c.transport == "http" && c.id != "codex" {
                assert!(c.snippet.contains("<TOKEN>"), "{}", c.snippet);
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
