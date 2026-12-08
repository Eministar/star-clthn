//! stdio transport: newline-delimited JSON-RPC on stdin/stdout. Requests run
//! on their own threads, so a long tool call does not block `ping` or
//! cancellation. Nothing else may be written to stdout.

use crate::McpServer;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::sync::{Arc, Mutex};

pub fn serve<Rd: BufRead, W: Write + Send + 'static>(server: Arc<McpServer>, input: Rd, output: W) {
    let out = Arc::new(Mutex::new(output));
    let session = server.open_session("stdio");
    let send = {
        let out = out.clone();
        move |v: Value| {
            let mut o = out.lock().unwrap();
            let _ = writeln!(o, "{v}");
            let _ = o.flush();
        }
    };
    let send = Arc::new(send);
    let mut handles = Vec::new();
    for line in input.lines() {
        let Ok(line) = line else { break };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => {
                send(
                    json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": format!("Parse error: {e}") } }),
                );
                continue;
            }
        };
        let msgs = match msg {
            Value::Array(a) => a,
            v => vec![v],
        };
        for m in msgs {
            let is_request = m.get("method").is_some() && m.get("id").is_some();
            let threaded =
                is_request && m.get("method").and_then(Value::as_str) == Some("tools/call");
            let (server, send, session) = (server.clone(), send.clone(), session.clone());
            let work = move || {
                let notify = |v: Value| send(v);
                if let Some(resp) = server.handle(&session, &m, &notify) {
                    send(resp);
                }
            };
            if threaded {
                handles.push(std::thread::spawn(work));
            } else {
                work();
            }
        }
        handles.retain(|h| !h.is_finished());
    }
    for h in handles {
        let _ = h.join();
    }
    server.close_session(&session);
}
