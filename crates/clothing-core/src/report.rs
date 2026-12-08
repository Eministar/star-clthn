//! Build reports for a project: JSON (complete), CSV (one row per issue) and
//! HTML (self-contained page, no external resources).
//!
//! The report only states what the analysis found. It is not proof that a
//! resource works in FiveM; every report says so.

use crate::error::{CoreError, Result};
use crate::fsutil;
use crate::project::{Project, ProjectInfo};
use rusqlite::Connection;
use serde::Serialize;
use std::path::Path;

pub const DISCLAIMER: &str =
    "Technisch analysiert, aber nicht im Spiel getestet. Ein fehlerfreier Bericht ist keine bestätigte FiveM-Kompatibilität.";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportSource {
    pub resource_name: String,
    pub root_path: String,
    pub manifest_kind: String,
    pub files: i64,
    pub items: i64,
    pub bytes: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportIssue {
    pub severity: i64,
    pub code: String,
    pub message: String,
    pub suggestion: String,
    pub files: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub tool: String,
    pub version: String,
    pub generated_at: String,
    pub disclaimer: String,
    pub project: ProjectInfo,
    pub sources: Vec<ReportSource>,
    /// (format, textures, bytes)
    pub texture_formats: Vec<(String, i64, i64)>,
    /// (slot, items)
    pub slots: Vec<(String, i64)>,
    pub issues: Vec<ReportIssue>,
}

const SEVERITY: [&str; 5] = ["Kritisch", "Fehler", "Warnung", "Optimierung", "Info"];

pub fn build_report(project: &Project) -> Result<Report> {
    let conn = project.conn()?;
    build(&conn, project.info()?)
}

fn build(conn: &Connection, info: ProjectInfo) -> Result<Report> {
    let mut st = conn.prepare(
        "SELECT s.resource_name, s.root_path, s.manifest_kind,
                (SELECT COUNT(*) FROM files f WHERE f.source_id = s.id),
                (SELECT COUNT(*) FROM items i WHERE i.source_id = s.id),
                (SELECT COALESCE(SUM(size), 0) FROM files f WHERE f.source_id = s.id)
         FROM sources s ORDER BY s.resource_name",
    )?;
    let sources = st
        .query_map([], |r| {
            Ok(ReportSource {
                resource_name: r.get(0)?,
                root_path: r.get(1)?,
                manifest_kind: r.get(2)?,
                files: r.get(3)?,
                items: r.get(4)?,
                bytes: r.get(5)?,
            })
        })?
        .collect::<std::result::Result<_, _>>()?;
    let mut st = conn.prepare("SELECT format, COUNT(*), COALESCE(SUM(data_size), 0) FROM ytd_textures GROUP BY format ORDER BY 2 DESC")?;
    let texture_formats = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<std::result::Result<_, _>>()?;
    let mut st = conn
        .prepare("SELECT slot_code, COUNT(*) FROM items GROUP BY slot_code ORDER BY slot_code")?;
    let slots = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<std::result::Result<_, _>>()?;
    let mut st = conn.prepare("SELECT severity, code, message, suggestion, file_ids FROM issues ORDER BY severity, code, id")?;
    let raw: Vec<(i64, String, String, String, String)> = st
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<std::result::Result<_, _>>()?;
    let mut fst = conn.prepare("SELECT rel_path FROM files WHERE id = ?1")?;
    let mut issues = Vec::with_capacity(raw.len());
    for (severity, code, message, suggestion, ids) in raw {
        let ids: Vec<i64> = serde_json::from_str(&ids).unwrap_or_default();
        let files = ids
            .iter()
            .filter_map(|id| fst.query_row([id], |r| r.get::<_, String>(0)).ok())
            .collect();
        issues.push(ReportIssue {
            severity,
            code,
            message,
            suggestion,
            files,
        });
    }
    Ok(Report {
        tool: "STAR Clothing Manager".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        generated_at: chrono::Local::now().to_rfc3339(),
        disclaimer: DISCLAIMER.into(),
        project: info,
        sources,
        texture_formats,
        slots,
        issues,
    })
}

fn csv_field(s: &str) -> String {
    // also neutralise spreadsheet formulas
    let s = if s.starts_with(['=', '+', '-', '@']) {
        format!("'{s}")
    } else {
        s.to_string()
    };
    if s.contains([',', ';', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

pub fn to_csv(r: &Report) -> String {
    let mut out = String::from("\u{feff}severity,code,message,suggestion,files\r\n");
    for i in &r.issues {
        let row = [
            SEVERITY.get(i.severity as usize).copied().unwrap_or("?"),
            &i.code,
            &i.message,
            &i.suggestion,
            &i.files.join(" | "),
        ];
        out.push_str(
            &row.iter()
                .map(|f| csv_field(f))
                .collect::<Vec<_>>()
                .join(","),
        );
        out.push_str("\r\n");
    }
    out
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn bytes(n: i64) -> String {
    let n = n.max(0) as f64;
    if n < 1024.0 * 1024.0 {
        format!("{:.0} KB", n / 1024.0)
    } else if n < 1024.0 * 1024.0 * 1024.0 {
        format!("{:.1} MB", n / 1048576.0)
    } else {
        format!("{:.2} GB", n / 1073741824.0)
    }
}

pub fn to_html(r: &Report) -> String {
    let p = &r.project;
    let mut h = String::new();
    h.push_str("<!DOCTYPE html><html lang=\"de\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\">");
    h.push_str(&format!("<title>Bericht – {}</title>", esc(&p.name)));
    h.push_str(
        "<style>body{font:14px/1.5 system-ui,sans-serif;margin:2rem auto;max-width:1100px;padding:0 1rem;color:#1b1b1b}\
         h1{font-size:1.6rem;margin-bottom:.2rem}h2{font-size:1.15rem;margin-top:2rem}.muted{color:#666}\
         table{border-collapse:collapse;width:100%;font-size:13px}th,td{text-align:left;padding:4px 8px;border-bottom:1px solid #ddd;vertical-align:top}\
         th{background:#f4f4f4}.note{background:#fff4ce;border:1px solid #e6d28a;padding:8px 12px;border-radius:4px}\
         .grid{display:grid;grid-template-columns:repeat(5,1fr);gap:8px}.tile{border:1px solid #ddd;border-radius:4px;padding:8px}\
         .tile b{display:block;font-size:1.3rem}.s0{color:#a4262c}.s1{color:#c50f1f}.s2{color:#8a5a00}.s3{color:#0f6cbd}.s4{color:#555}\
         code{font-size:12px;word-break:break-all}@media(prefers-color-scheme:dark){body{background:#1f1f1f;color:#eee}th{background:#2b2b2b}\
         .note{background:#3d3410;border-color:#6b5a1a}.muted{color:#aaa}th,td,.tile{border-color:#444}}</style></head><body>",
    );
    h.push_str(&format!("<h1>{}</h1>", esc(&p.name)));
    h.push_str(&format!(
        "<div class=\"muted\">{} {} · erstellt {}</div>",
        esc(&r.tool),
        esc(&r.version),
        esc(&r.generated_at)
    ));
    h.push_str(&format!("<p class=\"note\">{}</p>", esc(&r.disclaimer)));
    h.push_str("<div class=\"grid\">");
    for (i, n) in p.issues.iter().enumerate() {
        h.push_str(&format!(
            "<div class=\"tile\"><span class=\"s{i}\">{}</span><b>{n}</b></div>",
            SEVERITY[i]
        ));
    }
    h.push_str("</div>");
    h.push_str(&format!(
        "<h2>Überblick</h2><table><tr><th>Quellen</th><td>{}</td><th>Dateien</th><td>{}</td><th>Kleidungsstücke</th><td>{}</td><th>Größe</th><td>{}</td></tr></table>",
        p.sources, p.files, p.items, bytes(p.indexed_bytes)
    ));
    h.push_str("<h2>Quellen</h2><table><tr><th>Ressource</th><th>Manifest</th><th>Dateien</th><th>Kleidung</th><th>Größe</th><th>Pfad</th></tr>");
    for s in &r.sources {
        h.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td><code>{}</code></td></tr>",
            esc(&s.resource_name),
            esc(&s.manifest_kind),
            s.files,
            s.items,
            bytes(s.bytes),
            esc(&s.root_path)
        ));
    }
    h.push_str("</table><h2>Texturformate</h2><table><tr><th>Format</th><th>Texturen</th><th>Daten</th></tr>");
    for (f, n, b) in &r.texture_formats {
        h.push_str(&format!(
            "<tr><td>{}</td><td>{n}</td><td>{}</td></tr>",
            esc(f),
            bytes(*b)
        ));
    }
    h.push_str("</table><h2>Slots</h2><table><tr><th>Slot</th><th>Kleidungsstücke</th></tr>");
    for (s, n) in &r.slots {
        h.push_str(&format!("<tr><td>{}</td><td>{n}</td></tr>", esc(s)));
    }
    h.push_str(&format!("</table><h2>Hinweise ({})</h2>", r.issues.len()));
    if r.issues.is_empty() {
        h.push_str("<p>Keine Hinweise.</p>");
    } else {
        h.push_str("<table><tr><th>Schwere</th><th>Code</th><th>Meldung</th><th>Lösung</th><th>Dateien</th></tr>");
        for i in &r.issues {
            h.push_str(&format!(
                "<tr><td class=\"s{}\">{}</td><td><code>{}</code></td><td>{}</td><td>{}</td><td><code>{}</code></td></tr>",
                i.severity,
                SEVERITY.get(i.severity as usize).copied().unwrap_or("?"),
                esc(&i.code),
                esc(&i.message),
                esc(&i.suggestion),
                i.files.iter().map(|f| esc(f)).collect::<Vec<_>>().join("<br>")
            ));
        }
        h.push_str("</table>");
    }
    h.push_str("</body></html>");
    h
}

/// Write the report; the format follows the extension (.json, .csv, .html).
pub fn write_report(r: &Report, path: &Path) -> Result<()> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let data = match ext.as_str() {
        "json" => serde_json::to_vec_pretty(r)?,
        "csv" => to_csv(r).into_bytes(),
        "html" | "htm" => to_html(r).into_bytes(),
        _ => {
            return Err(CoreError::Invalid(
                "Bericht als .json, .csv oder .html speichern".into(),
            ))
        }
    };
    fsutil::write_atomic(path, &data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_and_html_escape() {
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("=cmd()"), "'=cmd()");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(esc("<script>&'"), "&lt;script&gt;&amp;&#39;");
    }

    #[test]
    fn report_of_empty_project() {
        let tmp = tempfile::tempdir().unwrap();
        let p = Project::create(tmp.path(), "Leer <x>").unwrap();
        let r = build_report(&p).unwrap();
        assert!(r.issues.is_empty());
        let html = to_html(&r);
        assert!(html.contains("Leer &lt;x&gt;") && !html.contains("<x>"));
        assert!(html.contains("nicht im Spiel getestet"));
        for ext in ["json", "csv", "html"] {
            let f = tmp.path().join(format!("r.{ext}"));
            write_report(&r, &f).unwrap();
            assert!(f.metadata().unwrap().len() > 10);
        }
        assert!(write_report(&r, &tmp.path().join("r.txt")).is_err());
    }
}
