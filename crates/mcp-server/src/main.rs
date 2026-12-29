//! `star-mcp` – headless MCP server.
//!
//! ```text
//! star-mcp                      stdio (for Claude Code, Codex, Cursor, …)
//! star-mcp --http [--port N]    Streamable HTTP on 127.0.0.1
//! star-mcp --project <dir>      open this project at start
//! star-mcp --data-dir <dir>     use another data folder (tests)
//! ```
//! The desktop app offers the same with `star-clothing-manager.exe --mcp-stdio`.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(mcp_server::run_cli(&args, None));
}
