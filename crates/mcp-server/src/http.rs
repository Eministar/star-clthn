//! Streamable HTTP transport (MCP 2025-03-26 / 2025-06-18).
//!
//! - `POST /mcp` with one JSON-RPC message (or a batch). Requests are answered
//!   with `application/json`, or with a `text/event-stream` when the client
//!   accepts it and asked for progress (`_meta.progressToken`).
//! - `Mcp-Session-Id` is issued on `initialize` and required afterwards.
//! - `DELETE /mcp` ends a session; `GET /mcp` is not offered (405).
//! - Binds to 127.0.0.1 unless network access is enabled (token required then).
//! - Browser `Origin`s other than localhost are refused (DNS rebinding).

use crate::McpServer;
use serde_json::{json, Value};
use std::io::Read;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use tiny_http::{Header, Method, Response, StatusCode};

const MAX_BODY: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct HttpConfig {
    pub port: u16,
    pub allow_network: bool,
    /// Required bearer token (always required with network access).
    pub token: Option<String>,
}

pub struct HttpServer {
    server: Arc<tiny_http::Server>,
    thread: Option<std::thread::JoinHandle<()>>,
    pub addr: SocketAddr,
    pub requests: Arc<AtomicU64>,
    pub started_at: String,
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).unwrap()
}

fn json_response(status: u16, v: &Value) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_data(v.to_string().into_bytes())
        .with_status_code(StatusCode(status))
        .with_header(header("Content-Type", "application/json"))
}

fn plain(status: u16, msg: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    json_response(
        status,
        &json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32000, "message": msg } }),
    )
}

fn get_header(req: &tiny_http::Request, name: &str) -> Option<String> {
    req.headers()
        .iter()
        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str().to_string())
}

fn is_local_origin(origin: &str) -> bool {
    let host = origin.split("://").nth(1).unwrap_or(origin);
    let host = host.split('/').next().unwrap_or("");
    let host = if host.starts_with('[') {
        host.split(']').next().unwrap_or("").trim_start_matches('[')
    } else {
        host.split(':').next().unwrap_or("")
    };
    matches!(host, "localhost" | "127.0.0.1" | "::1") || host.ends_with(".localhost")
}

/// `Read` over a channel of byte chunks (for SSE responses).
struct ChannelReader {
    rx: mpsc::Receiver<Vec<u8>>,
    buf: Vec<u8>,
    pos: usize,
}

impl Read for ChannelReader {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if self.pos >= self.buf.len() {
            match self.rx.recv() {
                Ok(b) => {
                    self.buf = b;
                    self.pos = 0;
                }
                Err(_) => return Ok(0),
            }
        }
        let n = out.len().min(self.buf.len() - self.pos);
        out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

impl HttpServer {
    pub fn start(mcp: Arc<McpServer>, cfg: HttpConfig) -> Result<Self, String> {
        if cfg.allow_network && cfg.token.as_deref().map(str::is_empty).unwrap_or(true) {
            return Err("Netzwerkzugriff nur mit Zugriffstoken".into());
        }
        let ip = if cfg.allow_network {
            "0.0.0.0"
        } else {
            "127.0.0.1"
        };
        // tiny_http releases its listener on a separate thread after stop().
        let mut retries = 0;
        let server = loop {
            match tiny_http::Server::http(format!("{ip}:{}", cfg.port)) {
                Ok(server) => break server,
                Err(e) if retries < 6 && e.downcast_ref::<std::io::Error>()
                    .is_some_and(|x| x.kind() == std::io::ErrorKind::AddrInUse) => {
                    std::thread::sleep(std::time::Duration::from_millis(5 << retries));
                    retries += 1;
                }
                Err(e) => return Err(format!("Port {} kann nicht geöffnet werden: {e}", cfg.port)),
            }
        };
        let addr = server.server_addr().to_ip().ok_or("keine IP-Adresse")?;
        let server = Arc::new(server);
        let requests = Arc::new(AtomicU64::new(0));
        let (srv, req_count) = (server.clone(), requests.clone());
        let thread = std::thread::Builder::new()
            .name("mcp-http".into())
            .spawn(move || {
                for req in srv.incoming_requests() {
                    req_count.fetch_add(1, Ordering::Relaxed);
                    let (mcp, cfg) = (mcp.clone(), cfg.clone());
                    std::thread::spawn(move || handle(&mcp, &cfg, req));
                }
            })
            .map_err(|e| e.to_string())?;
        tracing::info!(%addr, "MCP HTTP server listening");
        Ok(Self {
            server,
            thread: Some(thread),
            addr,
            requests,
            started_at: chrono::Utc::now().to_rfc3339(),
        })
    }

    pub fn url(&self) -> String {
        let host = if self.addr.ip().is_unspecified() {
            "127.0.0.1".to_string()
        } else {
            self.addr.ip().to_string()
        };
        format!("http://{host}:{}/mcp", self.addr.port())
    }

    pub fn stop(mut self) {
        self.server.unblock();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for HttpServer {
    fn drop(&mut self) {
        self.server.unblock();
    }
}

fn handle(mcp: &Arc<McpServer>, cfg: &HttpConfig, mut req: tiny_http::Request) {
    let url = req
        .url()
        .split('?')
        .next()
        .unwrap_or("")
        .trim_end_matches('/')
        .to_string();
    if url == "/health" {
        let _ = req.respond(json_response(200, &json!({ "ok": true, "server": crate::SERVER_NAME, "version": env!("CARGO_PKG_VERSION") })));
        return;
    }
    if url != "/mcp" {
        let _ = req.respond(plain(404, "Not found – MCP endpoint is /mcp"));
        return;
    }
    let token_required = cfg.token.as_deref().map(|t| !t.is_empty()).unwrap_or(false);
    if let Some(origin) = get_header(&req, "Origin") {
        if !is_local_origin(&origin) && !token_required {
            let _ = req.respond(plain(403, "Origin not allowed"));
            return;
        }
    }
    if token_required {
        let want = format!("Bearer {}", cfg.token.as_deref().unwrap_or(""));
        if get_header(&req, "Authorization").as_deref() != Some(want.as_str()) {
            let _ = req.respond(
                plain(
                    401,
                    "Unauthorized: Authorization: Bearer <token> erforderlich",
                )
                .with_header(header("WWW-Authenticate", "Bearer")),
            );
            return;
        }
    }
    let session = get_header(&req, "Mcp-Session-Id");
    match req.method() {
        Method::Post => {}
        Method::Delete => {
            match session {
                Some(s) if mcp.has_session(&s) => {
                    mcp.close_session(&s);
                    let _ = req.respond(Response::empty(200));
                }
                _ => {
                    let _ = req.respond(plain(404, "Unknown session"));
                }
            }
            return;
        }
        Method::Get => {
            let _ = req.respond(Response::empty(405).with_header(header("Allow", "POST, DELETE")));
            return;
        }
        _ => {
            let _ = req.respond(Response::empty(405).with_header(header("Allow", "POST, DELETE")));
            return;
        }
    }
    let mut body = Vec::new();
    if req
        .as_reader()
        .take(MAX_BODY + 1)
        .read_to_end(&mut body)
        .is_err()
        || body.len() as u64 > MAX_BODY
    {
        let _ = req.respond(plain(413, "Request too large"));
        return;
    }
    let msg: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => {
            let _ = req.respond(json_response(400, &json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": format!("Parse error: {e}") } })));
            return;
        }
    };
    let msgs: Vec<Value> = match msg {
        Value::Array(a) => a,
        v => vec![v],
    };
    let is_init = msgs
        .iter()
        .any(|m| m.get("method").and_then(Value::as_str) == Some("initialize"));
    let session = if is_init {
        mcp.open_session("http")
    } else {
        match session {
            Some(s) if mcp.has_session(&s) => s,
            Some(_) => {
                let _ = req.respond(plain(
                    404,
                    "Unknown or expired session – please initialize again",
                ));
                return;
            }
            None => {
                let _ = req.respond(plain(400, "Bad Request: Mcp-Session-Id header required"));
                return;
            }
        }
    };
    let requests: Vec<&Value> = msgs
        .iter()
        .filter(|m| m.get("method").is_some() && m.get("id").is_some())
        .collect();
    if requests.is_empty() {
        for m in &msgs {
            mcp.handle(&session, m, &|_| {});
        }
        let _ = req.respond(Response::empty(202).with_header(header("Mcp-Session-Id", &session)));
        return;
    }
    let accepts_sse = get_header(&req, "Accept")
        .map(|a| a.contains("text/event-stream"))
        .unwrap_or(false);
    let wants_progress = msgs
        .iter()
        .any(|m| m.pointer("/params/_meta/progressToken").is_some());
    if accepts_sse && wants_progress && msgs.len() == 1 {
        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        let (mcp2, session2, m) = (mcp.clone(), session.clone(), msgs[0].clone());
        std::thread::spawn(move || {
            let send = |v: &Value| {
                let _ = tx.send(format!("event: message\ndata: {v}\n\n").into_bytes());
            };
            let notify = |v: Value| send(&v);
            if let Some(r) = mcp2.handle(&session2, &m, &notify) {
                send(&r);
            }
        });
        let resp = Response::new(
            StatusCode(200),
            vec![
                header("Content-Type", "text/event-stream"),
                header("Cache-Control", "no-cache"),
                header("Mcp-Session-Id", &session),
            ],
            ChannelReader {
                rx,
                buf: Vec::new(),
                pos: 0,
            },
            None,
            None,
        );
        let _ = req.respond(resp);
        return;
    }
    let mut out: Vec<Value> = Vec::new();
    for m in &msgs {
        if let Some(r) = mcp.handle(&session, m, &|_| {}) {
            out.push(r);
        }
    }
    let body = if out.len() == 1 && msgs.len() == 1 {
        out.remove(0)
    } else {
        Value::Array(out)
    };
    let _ = req.respond(json_response(200, &body).with_header(header("Mcp-Session-Id", &session)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins() {
        assert!(is_local_origin("http://localhost:5173"));
        assert!(is_local_origin("http://127.0.0.1"));
        assert!(is_local_origin("http://[::1]:8080"));
        assert!(!is_local_origin("https://evil.example"));
        assert!(!is_local_origin("http://localhost.evil.example"));
    }
}
