//! Reproducible import benchmark with a synthetic clothing pack.
//!
//! ```text
//! cargo run --release -p clothing-core --example bench_import -- <drawables> <textures-per-drawable> [workers]
//! cargo run --release -p clothing-core --example bench_import -- 10000 10
//! cargo run --release -p clothing-core --example bench_import -- 10000 10 8 --preview
//! ```
//!
//! Generates `<drawables>` .ydd files and `<drawables * textures>` .ytd files
//! (small synthetic resources), imports them into a fresh project, validates,
//! re-imports (incremental) and runs paged queries. Prints timings.
//! Synthetic files are small, so this measures indexing overhead (walk, hash,
//! parse, SQLite), not raw disk throughput for 100 GB of real assets.

use clothing_core::catalog::{self, ItemFilter};
use clothing_core::import;
use clothing_core::jobs::JobCtx;
use clothing_core::project::Project;
use clothing_core::{settings::AppPaths, Engine};
use clothing_core::validate::{self, ValidationOptions};
use gta_formats::naming::COMPONENT_CODES;
use gta_formats::rsc7::Resource;
use gta_formats::ytd::synthetic::{build, Spec};
use gta_formats::TextureFormat;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let drawables: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(2000);
    let textures: usize = args
        .get(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(5)
        .clamp(1, 26);
    let workers: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(0);
    let preview = args.iter().any(|arg| arg == "--preview");
    let workers = if workers == 0 {
        clothing_core::settings::Settings::default().effective_workers()
    } else {
        workers
    };

    let tmp = tempfile::tempdir().expect("tempdir");
    let stream = tmp.path().join("pack").join("stream");
    std::fs::create_dir_all(&stream).unwrap();
    std::fs::write(
        tmp.path().join("pack").join("fxmanifest.lua"),
        "fx_version 'cerulean'\ngame 'gta5'\n",
    )
    .unwrap();

    let t = Instant::now();
    let ydd = if preview {
        let (system, mut graphics) = rage_formats::ydd::tests::minimal_ydr_sections(true);
        for (i, value) in [-1.0f32, 0., -1., 1., 0., -1., 0., 0., 1.].iter().enumerate() {
            graphics[i * 4..i * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        Resource::build_single_page(165, &system, &graphics).unwrap()
    } else {
        Resource::build_single_page(165, &[0u8; 512], &[0u8; 512]).unwrap()
    };
    let ytd = build(&[Spec {
        name: "t",
        width: 512,
        height: 512,
        format: TextureFormat::Dxt5,
        levels: 10,
    }]);
    for i in 0..drawables {
        let slot = COMPONENT_CODES[1 + i % 11];
        let d = i / 11;
        let g = if i % 2 == 0 {
            "mp_m_freemode_01_bench"
        } else {
            "mp_f_freemode_01_bench"
        };
        std::fs::write(stream.join(format!("{g}^{slot}_{d:03}_u.ydd")), &ydd).unwrap();
        for l in 0..textures {
            let letter = (b'a' + l as u8) as char;
            std::fs::write(
                stream.join(format!("{g}^{slot}_diff_{d:03}_{letter}_uni.ytd")),
                &ytd,
            )
            .unwrap();
        }
    }
    let files = drawables * (1 + textures);
    println!("generated {files} files in {:.2?}", t.elapsed());

    let proj = Project::create(tmp.path(), "bench").unwrap();
    let ctx = JobCtx::detached();

    let t = Instant::now();
    let r = import::import_paths(&proj, &[tmp.path().join("pack")], workers, &ctx).unwrap();
    let el = t.elapsed();
    println!(
        "initial import ({workers} workers): {:.2?}  ({:.0} files/s, {} items)",
        el,
        files as f64 / el.as_secs_f64(),
        r.items
    );

    let t = Instant::now();
    let s = validate::run(
        &mut proj.conn().unwrap(),
        &ValidationOptions::default(),
        &ctx,
    )
    .unwrap();
    println!("validation: {:.2?} ({} issues)", t.elapsed(), s.total);

    let t = Instant::now();
    let r = import::import_paths(&proj, &[tmp.path().join("pack")], workers, &ctx).unwrap();
    println!(
        "incremental re-import (no changes): {:.2?} ({} unchanged)",
        t.elapsed(),
        r.files_unchanged
    );

    let conn = proj.conn().unwrap();
    let t = Instant::now();
    let p = catalog::list_items(
        &conn,
        &ItemFilter::default(),
        (drawables as i64 / 2).max(0),
        100,
    )
    .unwrap();
    println!(
        "paged item query (offset {}, 100 rows of {}): {:.2?}",
        drawables / 2,
        p.total,
        t.elapsed()
    );
    let t = Instant::now();
    let p = catalog::list_items(
        &conn,
        &ItemFilter {
            search: Some("jbib_01".into()),
            ..Default::default()
        },
        0,
        100,
    )
    .unwrap();
    println!("search query ({} hits): {:.2?}", p.total, t.elapsed());
    println!(
        "database size: {} MB",
        std::fs::metadata(proj.db_path()).unwrap().len() / 1_048_576
    );

    if preview {
        let engine = std::sync::Arc::new(Engine::new(AppPaths::at(tmp.path().join("preview-data"))));
        engine.open_project(proj.root.to_str().unwrap()).unwrap();
        let project_id = engine.current().unwrap().manifest().id.clone();
        let source: i64 = conn.query_row("SELECT id FROM sources ORDER BY id LIMIT 1", [], |row| row.get(0)).unwrap();
        let start = Instant::now();
        let job = engine.start_streaming(&project_id, source, None).unwrap();
        let report = engine.jobs.wait(job).unwrap();
        let summary = report.result.expect("Streaming analysis failed");
        println!("streaming: {} items, {} incomplete in {:.2?}", summary["items"],summary["incomplete"],start.elapsed());
        let page = engine.list_items(&ItemFilter::default(), drawables as i64 / 2, 40).unwrap();
        for mode in ["model", "texture"] {
            let start = Instant::now();
            for item in &page.rows {
                let thumb = engine.clothing_thumbnail(item.id, None, mode, true, 32).unwrap();
                assert_eq!(thumb.kind, mode);
            }
            println!("{mode}: {} cold thumbnails in {:.2?}", page.rows.len(), start.elapsed());
            let start = Instant::now();
            for item in &page.rows {
                engine.clothing_thumbnail(item.id, None, mode, false, 32).unwrap();
            }
            println!("{mode}: {} cached thumbnails in {:.2?}", page.rows.len(), start.elapsed());
        }
    }
}
