//! Prints the MCP tool reference as a Markdown table (used for docs/MCP.md).
//! `cargo run -p mcp-server --example tool_reference`

fn main() {
    println!("| Werkzeug | Stufe | Art | Beschreibung | Parameter (* = Pflicht) |");
    println!("|---|---|---|---|---|");
    for t in mcp_server::tools::all() {
        let kind = if t.destructive {
            "destruktiv"
        } else if t.read_only {
            "lesend"
        } else {
            "ändernd"
        };
        let required: Vec<&str> = t.input_schema["required"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str()).collect())
            .unwrap_or_default();
        let params = t.input_schema["properties"]
            .as_object()
            .map(|o| {
                o.keys()
                    .map(|k| {
                        let star = if required.contains(&k.as_str()) {
                            "*"
                        } else {
                            ""
                        };
                        format!("`{k}`{star}")
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        println!(
            "| `{}` | {} | {} | {} | {} |",
            t.name,
            mcp_server::level_name(t.level),
            kind,
            t.description.replace('|', "\\|"),
            params
        );
    }
}
