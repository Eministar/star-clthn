//! MCP protocol, schema, permission, HTTP and engine integration tests.

use clothing_core::gta_formats::naming::SlotKind;
use clothing_core::gta_formats::ymt::PedVariationInfo;
use clothing_core::gta_formats::ytd_write::{Dictionary, TextureData, USAGE_DIFFUSE};
use clothing_core::gta_formats::TextureFormat;
use clothing_core::settings::{AppPaths, McpPermission};
use clothing_core::Engine;
use mcp_server::McpServer;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn ytd(name: &str) -> Vec<u8> {
    let mut dict = Dictionary::default();
    dict.textures.push(TextureData::new(
        name,
        64,
        64,
        TextureFormat::Dxt1,
        1,
        vec![0; 2048],
        USAGE_DIFFUSE,
    ));
    dict.write_verified().unwrap()
}
fn write(p: &Path, d: &[u8]) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, d).unwrap();
}

const P: &str = "mp_m_freemode_01_mp_m_tgt";

struct Fx {
    tmp: tempfile::TempDir,
    server: Arc<McpServer>,
    pack: PathBuf,
    session: String,
}

fn fixture(level: McpPermission) -> Fx {
    let tmp = tempfile::tempdir().unwrap();
    let pack = tmp.path().join("work").join("pack");
    write(
        &pack.join("fxmanifest.lua"),
        b"fx_version 'cerulean'\ngame 'gta5'\n",
    );
    let mut m = PedVariationInfo::new_empty("mp_m_tgt").unwrap();
    m.add_drawable(11, &[0, 0, 0], 1, false).unwrap();
    write(
        &pack.join(format!("stream/{P}.ymt")),
        &m.to_bytes().unwrap(),
    );
    let d = pack.join(format!("stream/{P}"));
    write(
        &d.join(format!("{P}^jbib_000_u.ydd")),
        &clothing_core::gta_formats::rsc7::Resource::build_single_page(
            165,
            &[1u8; 256],
            &[0u8; 64],
        )
        .unwrap(),
    );
    for l in ["a", "b", "c"] {
        write(&d.join(format!("{P}^jbib_diff_000_{l}_uni.ytd")), &ytd(l));
    }
    write(
        &tmp.path().join("work").join("incoming").join("extra.ytd"),
        &ytd("extra"),
    );
    let engine = Arc::new(Engine::new(AppPaths::at(tmp.path().join("data"))));
    let mut s = engine.settings();
    s.mcp.permission = level;
    s.mcp.allowed_folders = vec![tmp.path().join("work").display().to_string()];
    s.projects_dir = Some(tmp.path().join("projects").display().to_string());
    engine.update_settings(s).unwrap();
    let server = McpServer::new(engine, "test");
    let session = server.open_session("test");
    Fx {
        tmp,
        server,
        pack,
        session,
    }
}

impl Fx {
    fn rpc(&self, method: &str, params: Value) -> Value {
        let msg = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        self.server.handle(&self.session, &msg, &|_| {}).unwrap()
    }
    fn call(&self, tool: &str, args: Value) -> Value {
        self.rpc("tools/call", json!({ "name": tool, "arguments": args }))["result"].clone()
    }
    fn ok(&self, tool: &str, args: Value) -> Value {
        let r = self.call(tool, args.clone());
        assert_eq!(
            r["isError"],
            json!(false),
            "{tool} {args}: {}",
            r["content"][0]["text"]
        );
        r["structuredContent"].clone()
    }
    fn fails(&self, tool: &str, args: Value) -> String {
        let r = self.call(tool, args);
        assert_eq!(r["isError"], json!(true), "expected error: {r}");
        r["content"][0]["text"].as_str().unwrap().to_string()
    }
    fn set_level(&self, l: McpPermission) {
        let mut s = self.server.engine.settings();
        s.mcp.permission = l;
        self.server.engine.update_settings(s).unwrap();
    }
    fn open_with_pack(&self) {
        self.ok("create_project", json!({ "name": "Test" }));
        let r = self.ok(
            "import_clothing",
            json!({ "paths": [self.pack.display().to_string()] }),
        );
        assert_eq!(r["job"]["status"], json!("completed"), "{r}");
    }
    fn item_id(&self) -> i64 {
        let r = self.ok("search_clothing", json!({ "search": "jbib" }));
        r["rows"][0]["id"].as_i64().unwrap()
    }
}

#[test]
fn schemas_are_valid_and_levels_consistent() {
    let fx = fixture(McpPermission::Read);
    let mut names = std::collections::HashSet::new();
    for t in fx.server.tool_defs() {
        assert!(names.insert(t.name), "duplicate tool {}", t.name);
        mcp_server::schema::check_schema(&t.input_schema, t.name).unwrap();
        assert!(
            !t.description.is_empty() && !t.title.is_empty(),
            "{}",
            t.name
        );
        assert!(
            t.name.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
            "{}",
            t.name
        );
        if !t.read_only {
            assert!(
                t.level >= McpPermission::Edit,
                "{} writes but is read level",
                t.name
            );
        }
    }
    assert!(
        fx.server.tool_defs().len() >= 60,
        "{}",
        fx.server.tool_defs().len()
    );
}

#[test]
fn protocol_basics() {
    let fx = fixture(McpPermission::Read);
    let r = fx.rpc("initialize", json!({ "protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": { "name": "test-client", "version": "1" } }));
    assert_eq!(r["result"]["protocolVersion"], json!("2025-03-26"));
    assert_eq!(
        r["result"]["serverInfo"]["name"],
        json!("star-clothing-manager")
    );
    assert!(r["result"]["capabilities"]["tools"].is_object());
    let r = fx.rpc("initialize", json!({ "protocolVersion": "1999-01-01" }));
    assert_eq!(
        r["result"]["protocolVersion"],
        json!(mcp_server::LATEST_VERSION)
    );
    assert!(fx
        .server
        .handle(
            &fx.session,
            &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            &|_| {}
        )
        .is_none());
    assert_eq!(fx.rpc("ping", json!({}))["result"], json!({}));
    assert_eq!(fx.rpc("nope", json!({}))["error"]["code"], json!(-32601));
    assert_eq!(
        fx.rpc("tools/call", json!({ "name": "does_not_exist" }))["error"]["code"],
        json!(-32602)
    );
    let bad = fx
        .server
        .handle(&fx.session, &json!({ "id": 5, "method": "ping" }), &|_| {})
        .unwrap();
    assert_eq!(bad["error"]["code"], json!(-32600));
    // read level lists no write tools
    let tools = fx.rpc("tools/list", json!({}))["result"]["tools"]
        .as_array()
        .unwrap()
        .clone();
    assert!(tools
        .iter()
        .all(|t| t["annotations"]["readOnlyHint"] == json!(true)));
    assert!(tools
        .iter()
        .any(|t| t["name"] == json!("get_texture_preview")));
    assert!(tools
        .iter()
        .all(|t| t["inputSchema"]["type"] == json!("object")));
}

#[test]
fn invalid_arguments_are_explained() {
    let fx = fixture(McpPermission::Read);
    assert!(fx
        .fails("get_clothing", json!({}))
        .contains("Pflichtfeld itemId"));
    assert!(fx
        .fails("get_clothing", json!({ "itemId": "x" }))
        .contains("ganze Zahl"));
    assert!(fx
        .fails("list_clothing", json!({ "limit": 5000 }))
        .contains("höchstens 200"));
    assert!(fx
        .fails("list_clothing", json!({ "gender": "other" }))
        .contains("nicht erlaubt"));
    assert!(fx
        .fails("list_clothing", json!({ "bogus": 1 }))
        .contains("Unbekanntes Feld"));
    assert!(fx.fails("get_project", json!({})).contains("kein Projekt"));
}

#[test]
fn permissions_and_paths() {
    let fx = fixture(McpPermission::Read);
    assert!(fx
        .fails("create_project", json!({ "name": "x" }))
        .contains("Bearbeiten"));
    fx.set_level(McpPermission::Edit);
    fx.open_with_pack();
    // outside the released folders
    let outside = std::env::temp_dir().join("star_mcp_outside_test");
    assert!(fx
        .fails("read_ymt", json!({ "path": outside.display().to_string() }))
        .contains("außerhalb"));
    assert!(fx
        .fails(
            "read_ymt",
            json!({ "path": format!("{}\\..\\x.ymt", fx.pack.display()) })
        )
        .contains(".."));
    assert!(fx
        .fails("read_ymt", json!({ "path": "relative\\x.ymt" }))
        .contains("absoluten"));
    // MCP settings cannot be changed through MCP
    fx.ok("update_project_settings", json!({ "maxTextureSize": 1024 }));
    assert!(fx
        .fails(
            "update_project_settings",
            json!({ "mcp": { "permission": "full" } })
        )
        .contains("Unbekanntes Feld"));
    assert_eq!(fx.server.permission(), McpPermission::Edit);
    // audit log written
    let log = fx.server.audit.tail(200);
    assert!(log
        .iter()
        .any(|e| e["tool"] == json!("create_project") && e["ok"] == json!(true)));
    assert!(log
        .iter()
        .any(|e| e["tool"] == json!("read_ymt") && e["ok"] == json!(false)));
}

#[test]
fn read_tools_and_preview_image() {
    let fx = fixture(McpPermission::Edit);
    fx.open_with_pack();
    let stats = fx.ok("get_project_stats", json!({}));
    assert_eq!(stats["project"]["items"], json!(1));
    let id = fx.item_id();
    let c = fx.ok("get_clothing", json!({ "itemId": id }));
    assert_eq!(c["variants"]["variants"].as_array().unwrap().len(), 3);
    let tex = fx.ok("list_textures", json!({ "limit": 2 }));
    assert_eq!(tex["total"], json!(3));
    assert_eq!(tex["nextOffset"], json!(2));
    let file_id = tex["rows"][0]["fileId"].as_i64().unwrap();
    let r = fx.call(
        "get_texture_preview",
        json!({ "fileId": file_id, "maxEdge": 64 }),
    );
    let img = r["content"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["type"] == json!("image"))
        .unwrap();
    assert_eq!(img["mimeType"], json!("image/png"));
    let png = base64_decode(img["data"].as_str().unwrap());
    assert_eq!(&png[1..4], b"PNG");
    let ymt = fx
        .pack
        .join(format!("stream/{P}.ymt"))
        .display()
        .to_string();
    let y = fx.ok("read_ymt", json!({ "path": ymt }));
    assert_eq!(y["componentCount"], json!(1));
    let xml = format!("{ymt}.xml");
    fx.ok("convert_ymt", json!({ "path": ymt, "outputPath": xml }));
    fx.fails("convert_ymt", json!({ "path": ymt, "outputPath": xml }));
    let c = fx.ok("compare_ymt", json!({ "left": ymt, "right": xml }));
    assert_eq!(c["differences"], json!(0), "{c}");
    std::fs::remove_file(&xml).unwrap();
    let v = fx.ok("validate_ymt", json!({ "path": ymt }));
    assert_eq!(v["problems"], json!([]), "{v}");
    fx.ok("get_errors", json!({ "severity": 3 }));
    fx.ok("find_duplicates", json!({}));
    fx.ok("get_build_report", json!({}));
    fx.ok("get_capabilities", json!({}));
    fx.ok("diagnose_connection", json!({}));
    let r = fx.ok("list_collections", json!({}));
    assert_eq!(
        r["resources"][0]["collections"][0]["collection"],
        json!("mp_m_tgt")
    );
}

fn base64_decode(s: &str) -> Vec<u8> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.decode(s).unwrap()
}

#[test]
fn clothing_preview_tools_return_png_content() {
    let fx = fixture(McpPermission::Edit);
    let (system, mut graphics) = rage_formats::ydd::tests::minimal_ydr_sections(true);
    for (i, v) in [-1.0f32, 0., -1., 1., 0., -1., 0., 0., 1.].iter().enumerate() {
        graphics[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    let bytes = clothing_core::gta_formats::rsc7::Resource::build_single_page(165, &system, &graphics).unwrap();
    write(&fx.pack.join(format!("stream/{P}/{P}^jbib_000_u.ydd")), &bytes);
    fx.open_with_pack();
    fx.set_level(McpPermission::Read);
    let item = fx.item_id();
    let lods = fx.ok("list_model_lods", json!({ "itemId": item }));
    assert_eq!(lods["drawables"][0]["lods"], json!(["high"]));
    let c = fx.ok("get_render_capabilities", json!({}));
    assert_eq!(c["imageFormat"], json!("image/png"));
    let tex = fx.ok("list_textures", json!({ "limit": 2 }));
    let id = tex["rows"][0]["fileId"].clone();
    let assert_images = |tool, args, expected| {
        let response = fx.call(tool, args);
        assert_eq!(response["isError"], false, "{response}");
        let images = response["content"].as_array().unwrap().iter().filter(|x| x["type"] == "image").collect::<Vec<_>>();
        assert_eq!(images.len(), expected);
        for image in images {
            assert!(base64_decode(image["data"].as_str().unwrap()).starts_with(b"\x89PNG"));
        }
    };
    assert_images("render_texture_variation", json!({ "itemId": item, "variantFileId": id, "maxEdge": 64 }), 1);
    assert_images("render_outfit",json!({"picks":[{"itemId":item,"variantId":id}]}),1);
    assert_images("get_model_preview", json!({ "itemId": item, "view": "back", "maxEdge": 64 }), 1);
    assert_images("get_clothing_thumbnail", json!({ "itemId": item, "mode": "model" }), 1);
    assert_images("compare_texture_variations", json!({ "leftFileId": id, "rightFileId": tex["rows"][1]["fileId"], "channel": "alpha" }), 2);
}

#[test]
fn variant_plan_confirmation_and_undo() {
    let fx = fixture(McpPermission::Edit);
    fx.open_with_pack();
    let id = fx.item_id();
    let before = std::fs::read(
        fx.pack
            .join(format!("stream/{P}/{P}^jbib_diff_000_a_uni.ytd")),
    )
    .unwrap();

    // non destructive: append a variant
    let extra = fx
        .tmp
        .path()
        .join("work/incoming/extra.ytd")
        .display()
        .to_string();
    let p = fx.ok(
        "preview_add_texture_variation",
        json!({ "itemId": id, "files": [extra] }),
    );
    assert_eq!(p["destructive"], json!(false));
    let (pid, tok) = (
        p["planId"].as_str().unwrap().to_string(),
        p["confirmationToken"].as_str().unwrap().to_string(),
    );
    assert!(fx
        .fails(
            "apply_variant_change",
            json!({ "planId": pid, "confirmationToken": "wrong" })
        )
        .contains("Bestätigungscode"));
    assert!(fx
        .fails(
            "fix_errors",
            json!({ "planId": pid, "confirmationToken": tok })
        )
        .contains("Typ variants"));
    let r = fx.ok(
        "apply_variant_change",
        json!({ "planId": pid, "confirmationToken": tok }),
    );
    assert_eq!(r["job"]["status"], json!("completed"), "{r}");
    assert!(fx
        .pack
        .join(format!("stream/{P}/{P}^jbib_diff_000_d_uni.ytd"))
        .exists());
    // a plan is used once
    assert!(fx
        .fails(
            "apply_plan",
            json!({ "planId": pid, "confirmationToken": tok })
        )
        .contains("unbekannt"));

    // generated colours are appended, replacing changes an existing index
    let blue = json!([{ "name": "Blau", "hex": "#0000c8" }]);
    let p = fx.ok(
        "preview_generated_variants",
        json!({ "itemId": fx.item_id(), "letters": ["a", "b"], "colors": blue }),
    );
    assert_eq!(p["destructive"], json!(false), "{p}");
    assert_eq!(p["executable"], json!(true), "{p}");
    let p = fx.ok(
        "preview_generated_variants",
        json!({ "itemId": fx.item_id(), "letters": ["a"], "colors": blue, "replace": true }),
    );
    assert_eq!(p["destructive"], json!(true), "{p}");
    assert!(fx
        .fails(
            "preview_generated_variants",
            json!({ "itemId": fx.item_id(), "letters": ["z"], "colors": blue })
        )
        .contains("Variante z"));

    // destructive: delete a variant needs full access
    let p = fx.ok(
        "preview_delete_texture_variation",
        json!({ "itemId": fx.item_id(), "letters": ["a"] }),
    );
    assert_eq!(p["destructive"], json!(true));
    assert_eq!(p["executable"], json!(false));
    let (pid, tok) = (
        p["planId"].as_str().unwrap().to_string(),
        p["confirmationToken"].as_str().unwrap().to_string(),
    );
    assert!(fx
        .fails(
            "apply_variant_change",
            json!({ "planId": pid, "confirmationToken": tok })
        )
        .contains("Erweiterter Zugriff"));
    fx.set_level(McpPermission::Full);
    let r = fx.ok(
        "apply_variant_change",
        json!({ "planId": pid, "confirmationToken": tok }),
    );
    assert_eq!(r["job"]["status"], json!("completed"), "{r}");
    assert_ne!(
        std::fs::read(
            fx.pack
                .join(format!("stream/{P}/{P}^jbib_diff_000_a_uni.ytd"))
        )
        .unwrap(),
        before
    );

    // undo the newest change
    let h = fx.ok("get_change_history", json!({}));
    let dir = h["changes"][0]["backupDir"].as_str().unwrap().to_string();
    let u = fx.ok("preview_undo", json!({ "backupDir": dir }));
    let r = fx.ok(
        "undo_operation",
        json!({ "planId": u["planId"], "confirmationToken": u["confirmationToken"] }),
    );
    assert_eq!(r["job"]["status"], json!("completed"), "{r}");
    assert_eq!(
        std::fs::read(
            fx.pack
                .join(format!("stream/{P}/{P}^jbib_diff_000_a_uni.ytd"))
        )
        .unwrap(),
        before
    );
}

#[test]
fn stale_plan_is_revalidated() {
    let fx = fixture(McpPermission::Full);
    fx.open_with_pack();
    let p = fx.ok(
        "preview_reorder_texture_variations",
        json!({ "itemId": fx.item_id(), "order": ["b", "a", "c"] }),
    );
    std::fs::write(
        fx.pack
            .join(format!("stream/{P}/{P}^jbib_diff_000_a_uni.ytd")),
        ytd("changed"),
    )
    .unwrap();
    let r = fx.ok(
        "apply_plan",
        json!({ "planId": p["planId"], "confirmationToken": p["confirmationToken"] }),
    );
    assert_eq!(r["job"]["status"], json!("failed"), "{r}");
    assert!(r["job"]["error"]
        .as_str()
        .unwrap()
        .contains("seit der Vorschau"));
}

#[test]
fn jobs_parallel_access_and_cancel() {
    let fx = fixture(McpPermission::Edit);
    fx.open_with_pack();
    let r = fx.ok("validate_project", json!({ "wait": false }));
    let job = r["jobId"].as_u64().unwrap();
    // a second index job at the same time is refused instead of interleaving
    let second = fx.call("validate_project", json!({ "wait": false }));
    let finished_fast = fx
        .server
        .engine
        .jobs
        .get(job)
        .map(|j| j.status != clothing_core::jobs::JobStatus::Running)
        .unwrap_or(true);
    if !finished_fast {
        assert_eq!(second["isError"], json!(true));
    }
    fx.ok("cancel_job", json!({ "jobId": job }));
    let w = fx.ok(
        "wait_for_job",
        json!({ "jobId": job, "timeoutSeconds": 30 }),
    );
    assert_eq!(w["finished"], json!(true));
    // concurrent readers
    let s = fx.server.clone();
    let session = fx.session.clone();
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let (s, session) = (s.clone(), session.clone());
            std::thread::spawn(move || {
                let m = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "list_clothing", "arguments": {} } });
                s.handle(&session, &m, &|_| {}).unwrap()["result"]["isError"] == json!(false)
            })
        })
        .collect();
    assert!(threads.into_iter().all(|t| t.join().unwrap()));
    // cross-process lock: a held project lock makes the job fail cleanly
    let p = fx.server.engine.current().unwrap();
    let _g = clothing_core::locks::try_lock(
        &fx.server.engine.paths().data_dir,
        &format!("project:{}", p.root.display()),
        "x",
    )
    .unwrap();
    let r = fx.ok("validate_project", json!({}));
    assert_eq!(r["job"]["status"], json!("failed"));
    assert!(r["job"]["error"]
        .as_str()
        .unwrap()
        .contains("anderen Instanz"));
}

#[test]
fn fix_preview_with_images() {
    let fx = fixture(McpPermission::Edit);
    fx.open_with_pack();
    let p = fx.ok("preview_fixes", json!({ "level": "safe" }));
    assert_eq!(p["executable"], json!(true), "{p}");
    let r = fx.call(
        "compare_fix_preview",
        json!({ "planId": p["planId"], "maxEdge": 64 }),
    );
    assert_eq!(r["isError"], json!(false), "{r}");
    assert_eq!(
        r["content"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["type"] == json!("image"))
            .count(),
        2
    );
    let r = fx.ok(
        "fix_errors",
        json!({ "planId": p["planId"], "confirmationToken": p["confirmationToken"] }),
    );
    assert_eq!(r["job"]["status"], json!("completed"), "{r}");
}

#[test]
fn stdio_transport_roundtrip() {
    let fx = fixture(McpPermission::Read);
    let input = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "t", "version": "0" } } }).to_string(),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string(),
        "this is not json".to_string(),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }).to_string(),
        json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "get_application_info", "arguments": {} } }).to_string(),
    ]
    .join("\n");
    let out = Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
    struct W(Arc<std::sync::Mutex<Vec<u8>>>);
    impl Write for W {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    mcp_server::stdio::serve(
        fx.server.clone(),
        std::io::BufReader::new(input.as_bytes()),
        W(out.clone()),
    );
    let text = String::from_utf8(out.lock().unwrap().clone()).unwrap();
    let msgs: Vec<Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(msgs.len(), 4, "{text}");
    assert!(msgs.iter().any(|m| m["error"]["code"] == json!(-32700)));
    assert!(msgs
        .iter()
        .any(|m| m["id"] == json!(2) && m["result"]["tools"].is_array()));
    assert!(msgs
        .iter()
        .any(|m| m["id"] == json!(3) && m["result"]["structuredContent"]["version"].is_string()));
}

// ---------------------------------------------------------------- HTTP

fn http(
    port: u16,
    method: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> (u16, Vec<(String, String)>, String) {
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let mut req = format!("{method} /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n", body.len());
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes()).unwrap();
    let mut resp = String::new();
    s.read_to_string(&mut resp).unwrap();
    let (head, body) = resp.split_once("\r\n\r\n").unwrap_or((&resp, ""));
    let mut lines = head.lines();
    let status: u16 = lines
        .next()
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let hs = lines
        .filter_map(|l| {
            l.split_once(": ")
                .map(|(a, b)| (a.to_ascii_lowercase(), b.to_string()))
        })
        .collect();
    (status, hs, body.to_string())
}

fn hget<'a>(h: &'a [(String, String)], k: &str) -> Option<&'a str> {
    h.iter().find(|(a, _)| a == k).map(|(_, b)| b.as_str())
}

#[test]
fn http_transport() {
    let fx = fixture(McpPermission::Read);
    let srv = mcp_server::http::HttpServer::start(
        fx.server.clone(),
        mcp_server::http::HttpConfig {
            port: 0,
            allow_network: false,
            token: None,
        },
    )
    .unwrap();
    let port = srv.addr.port();
    assert!(srv.addr.ip().is_loopback());
    let init = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "http-test", "version": "1" } } }).to_string();
    let (st, h, body) = http(
        port,
        "POST",
        &[("Accept", "application/json, text/event-stream")],
        &init,
    );
    assert_eq!(st, 200, "{body}");
    let sid = hget(&h, "mcp-session-id").unwrap().to_string();
    assert!(body.contains("star-clothing-manager"));
    // without session
    let list = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }).to_string();
    assert_eq!(http(port, "POST", &[], &list).0, 400);
    assert_eq!(
        http(port, "POST", &[("Mcp-Session-Id", "unknown")], &list).0,
        404
    );
    let (st, _, body) = http(port, "POST", &[("Mcp-Session-Id", &sid)], &list);
    assert_eq!(st, 200);
    assert!(body.contains("get_texture_preview"));
    // notification → 202
    let n = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string();
    assert_eq!(http(port, "POST", &[("Mcp-Session-Id", &sid)], &n).0, 202);
    // SSE with progress token
    let call = json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "get_application_info", "arguments": {}, "_meta": { "progressToken": "p1" } } }).to_string();
    let (st, h, body) = http(
        port,
        "POST",
        &[
            ("Mcp-Session-Id", &sid),
            ("Accept", "application/json, text/event-stream"),
        ],
        &call,
    );
    assert_eq!(st, 200);
    assert_eq!(hget(&h, "content-type"), Some("text/event-stream"));
    assert!(body.contains("data: {"), "{body}");
    // foreign browser origin
    assert_eq!(
        http(
            port,
            "POST",
            &[("Mcp-Session-Id", &sid), ("Origin", "https://evil.example")],
            &list
        )
        .0,
        403
    );
    assert_eq!(http(port, "GET", &[("Mcp-Session-Id", &sid)], "").0, 405);
    assert_eq!(http(port, "DELETE", &[("Mcp-Session-Id", &sid)], "").0, 200);
    assert_eq!(
        http(port, "POST", &[("Mcp-Session-Id", &sid)], &list).0,
        404
    );
    srv.stop();

    // token required
    let srv = mcp_server::http::HttpServer::start(
        fx.server.clone(),
        mcp_server::http::HttpConfig {
            port: 0,
            allow_network: false,
            token: Some("secret123".into()),
        },
    )
    .unwrap();
    let port = srv.addr.port();
    assert_eq!(http(port, "POST", &[], &init).0, 401);
    assert_eq!(
        http(port, "POST", &[("Authorization", "Bearer wrong")], &init).0,
        401
    );
    assert_eq!(
        http(
            port,
            "POST",
            &[("Authorization", "Bearer secret123")],
            &init
        )
        .0,
        200
    );
    srv.stop();
    assert!(mcp_server::http::HttpServer::start(
        fx.server.clone(),
        mcp_server::http::HttpConfig {
            port: 0,
            allow_network: true,
            token: None
        }
    )
    .is_err());
    let _ = SlotKind::Component;
}

#[test]
fn outfit_requires_confirmed_plan() {
    let fx = fixture(McpPermission::Edit);
    fx.open_with_pack();
    let item = fx.item_id();
    let detail = fx.server.engine.get_item(item).unwrap();
    let variant = detail.variations[0].file.id;
    let plan = fx.ok("preview_outfit", json!({"name":"Uniform","picks":[{"itemId":item,"variantId":variant}]}));
    assert_eq!(fx.ok("list_outfits",json!({}))["outfits"], json!([]));
    let args=json!({"planId":plan["planId"],"confirmationToken":plan["confirmationToken"]});
    fx.ok("create_outfit",args.clone());
    assert_eq!(fx.call("create_outfit",args)["isError"],json!(true));
    assert_eq!(fx.ok("list_outfits",json!({}))["outfits"][0]["document"]["name"],"Uniform");
}

#[test]
fn annotation_round_trip_rejects_stale_revision() {
    let fx = fixture(McpPermission::Edit);
    fx.open_with_pack();
    let item = fx.item_id();
    let mut doc = fx.ok("get_clothing",json!({"itemId":item}))["annotation"].clone();
    doc["favorite"] = json!(true);
    doc["tags"] = json!(["FIB"]);
    let args = json!({"itemId":item,"annotation":doc});
    fx.ok("annotate_clothing",args.clone());
    assert_eq!(fx.call("annotate_clothing",args)["isError"],json!(true));
    assert_eq!(fx.ok("get_clothing",json!({"itemId":item}))["annotation"]["tags"],json!(["FIB"]));
}

#[test]
fn live_window_hand_over() {
    use mcp_server::live;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("live");
    assert!(live::take_request(tmp.path()).is_none());
    write(&dir.join("abc.request"), br#"{"id":"abc"}"#);
    assert_eq!(live::take_request(tmp.path()).unwrap()["id"], "abc");
    assert!(live::take_request(tmp.path()).is_none(), "taken once");
    live::give_answer(tmp.path(), "abc", &json!({ "notes": [] })).unwrap();
    assert!(dir.join("abc.answer").exists());
    assert!(live::give_answer(tmp.path(), "../abc", &json!({})).is_err());

    // Without the desktop app there is no window: a clear answer, and other tools work as before.
    let fx = fixture(McpPermission::Edit);
    fx.ok("create_project", json!({ "name": "Live" }));
    fx.ok("import_clothing", json!({ "paths": [fx.pack], "wait": true }));
    let items = fx.call("list_clothing", json!({}));
    let id = items["structuredContent"]["rows"][0]["id"].as_i64().unwrap();
    let r = fx.call("design_clothing", json!({ "itemId": id, "elements": [{ "kind": "text", "text": "A" }] }));
    assert_eq!(r["isError"], true);
    assert!(r.to_string().contains("Live-Fenster"), "{r}");
    let r = fx.call("design_clothing", json!({ "itemId": id, "elements": [{ "kind": "image", "path": "C:\\Windows\\x.png" }] }));
    assert_eq!(r["isError"], true);
    // The log lists finished tools only, the live window also sees them start.
    assert!(fx.server.audit.tail(50).iter().all(|e| e["event"] != "tool_start"));
    assert!(fx.server.audit.live(50).iter().any(|e| e["event"] == "tool_start" && e["tool"] == "design_clothing"));
}
