//! Integration tests: import a synthetic resource tree, check grouping and validation.

use clothing_core::catalog::{self, ItemFilter, TextureFilter, TextureSort};
use clothing_core::import;
use clothing_core::jobs::JobCtx;
use clothing_core::project::Project;
use clothing_core::validate::{self, ValidationOptions};
use gta_formats::rsc7::Resource;
use gta_formats::ytd::synthetic::{build, Spec};
use gta_formats::TextureFormat;
use std::fs;
use std::path::Path;

fn ydd() -> Vec<u8> {
    Resource::build_single_page(165, &[0u8; 256], &[0u8; 64]).unwrap()
}

fn ytd(w: u16, h: u16, fmt: TextureFormat, levels: u8) -> Vec<u8> {
    build(&[Spec {
        name: "tex",
        width: w,
        height: h,
        format: fmt,
        levels,
    }])
}

fn write(p: &Path, data: &[u8]) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, data).unwrap();
}

fn codes(conn: &rusqlite::Connection) -> Vec<String> {
    let mut st = conn
        .prepare("SELECT code FROM issues ORDER BY code")
        .unwrap();
    st.query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect()
}

#[test]
fn import_group_validate_reimport() {
    let tmp = tempfile::tempdir().unwrap();
    let packs = tmp.path().join("packs");
    let a = packs.join("[clothing]").join("pack_a");
    let b = packs.join("pack_b");
    let p = "mp_m_freemode_01_coll";
    write(
        &a.join("fxmanifest.lua"),
        b"fx_version 'cerulean'\ngame 'gta5'\ndata_file 'SHOP_PED_APPAREL_META_FILE' 'mp_m_freemode_01_coll.meta'\n",
    );
    let s = a.join("stream");
    // jbib 000: model + textures a, b, d (c missing)
    write(&s.join(format!("{p}^jbib_000_u.ydd")), &ydd());
    for l in ['a', 'b', 'd'] {
        write(
            &s.join(format!("{p}^jbib_diff_000_{l}_uni.ytd")),
            &ytd(1024, 1024, TextureFormat::Dxt5, 11),
        );
    }
    // jbib 001: model without textures
    write(&s.join(format!("{p}^jbib_001_u.ydd")), &ydd());
    // jbib 002: textures without model; oversized, no mips
    write(
        &s.join(format!("{p}^jbib_diff_002_a_uni.ytd")),
        &ytd(4096, 4096, TextureFormat::Dxt1, 1),
    );
    // damaged file, bad name, non canonical name
    write(
        &s.join(format!("{p}^lowr_000_u.ydd")),
        b"garbage that is not a resource",
    );
    write(
        &s.join(format!("{p}^lowr_diff_000_a_uni.ytd")),
        &ytd(512, 512, TextureFormat::A8R8G8B8, 10),
    );
    let mut truncated = ydd();
    truncated.truncate(24);
    write(&s.join(format!("{p}^hand_000_u.ydd")), &truncated);
    write(&s.join("whatever_000.ydd"), &ydd());
    write(&s.join("MP_M_FREEMODE_01_COLL^FEET_1_U.ydd"), &ydd());
    write(
        &s.join(format!("{p}^feet_diff_001_a_uni.ytd")),
        &ytd(512, 512, TextureFormat::Dxt1, 10),
    );
    // pack_b: loose folder streaming the same file name as pack_a -> conflict
    write(
        &b.join("stream").join(format!("{p}^jbib_000_u.ydd")),
        &ydd(),
    );
    write(
        &b.join("stream")
            .join(format!("{p}^jbib_diff_000_a_uni.ytd")),
        &ytd(1000, 1000, TextureFormat::Dxt5, 1),
    );

    let proj = Project::create(&tmp.path().join("projects"), "Test").unwrap();
    let ctx = JobCtx::detached();
    let r = import::import_paths(&proj, std::slice::from_ref(&packs), 4, &ctx).unwrap();
    assert_eq!(
        r.sources, 2,
        "pack_a (manifest) and pack_b (loose folder with stream/): {r:?}"
    );
    assert_eq!(r.files_seen, 14);
    assert_eq!(r.damaged_files, 2);

    let conn = proj.conn().unwrap();
    let items = catalog::list_items(&conn, &ItemFilter::default(), 0, 100).unwrap();
    // pack_a: jbib0, jbib1, jbib2, lowr0, hand0, feet1 ; pack_b: jbib0
    assert_eq!(items.total, 7, "{:#?}", items.rows);
    let jbib0 = items
        .rows
        .iter()
        .find(|i| i.slot_code == "jbib" && i.drawable == 0 && i.texture_count == 3)
        .unwrap();
    assert_eq!(jbib0.gender.as_deref(), Some("male"));
    assert_eq!(jbib0.collection, "coll");

    let filtered = catalog::list_items(
        &conn,
        &ItemFilter {
            search: Some("feet_001".into()),
            ..Default::default()
        },
        0,
        10,
    )
    .unwrap();
    assert_eq!(filtered.total, 1);

    let summary = validate::run(
        &mut proj.conn().unwrap(),
        &ValidationOptions::default(),
        &ctx,
    )
    .unwrap();
    assert!(summary.total > 0);
    let c = codes(&conn);
    for expected in [
        "DAMAGED_FILE",
        "UNREADABLE_RESOURCE",
        "INVALID_NAME",
        "NON_CANONICAL_NAME",
        "MISSING_TEXTURES",
        "MISSING_MODEL",
        "TEXTURE_GAP",
        "RESOURCE_CONFLICT",
        "OVERSIZED_TEXTURE",
        "UNCOMPRESSED_TEXTURE",
        "MISSING_MIPMAPS",
        "NPOT_TEXTURE",
        "MISSING_YMT",
        "MISSING_DEPENDENCY",
        "NO_MANIFEST",
    ] {
        assert!(
            c.iter().any(|x| x == expected),
            "missing {expected} in {c:?}"
        );
    }

    let detail = catalog::get_item(&conn, jbib0.id).unwrap();
    assert_eq!(detail.drawables.len(), 1);
    assert_eq!(detail.variations.len(), 3);
    assert_eq!(detail.variations[0].textures[0].width, 1024);
    assert!(detail.issues.iter().any(|i| i.code == "TEXTURE_GAP"));

    let tex = catalog::list_textures(
        &conn,
        &TextureFilter {
            problem: Some("oversized".into()),
            ..Default::default()
        },
        0,
        10,
    )
    .unwrap();
    assert_eq!(tex.total, 1);

    for (sort, measure) in [
        (
            TextureSort::ResolutionDesc,
            (|t: &catalog::TextureRow| t.width.max(t.height)) as fn(&catalog::TextureRow) -> i64,
        ),
        (TextureSort::MemoryDesc, |t| t.data_size.unwrap_or(-1)),
        (TextureSort::FileSizeDesc, |t| t.file_size),
    ] {
        let filter = TextureFilter {
            sort,
            ..Default::default()
        };
        let head = catalog::list_textures(&conn, &filter, 0, 2).unwrap();
        let tail = catalog::list_textures(&conn, &filter, 2, 20).unwrap();
        let rows: Vec<_> = head.rows.into_iter().chain(tail.rows).collect();
        assert_eq!(rows.len(), head.total as usize);
        assert!(rows
            .windows(2)
            .all(|pair| measure(&pair[0]) >= measure(&pair[1])));
        let ids: std::collections::HashSet<_> = rows.iter().map(|t| t.texture_id).collect();
        assert_eq!(
            ids.len(),
            rows.len(),
            "no duplicate rows across page boundaries"
        );
    }

    let groups=catalog::resource_groups(&conn,jbib0.source_id).unwrap();
    assert!(!groups.is_empty());
    for g in groups {
        let group=catalog::list_items(&conn,&ItemFilter{source_id:Some(jbib0.source_id),collection:Some(g.collection),gender:Some(g.gender),kind:Some(g.kind),slot_code:Some(g.slot_code),order:Some("textures".into()),..Default::default()},0,10).unwrap();
        assert_eq!(group.total,g.items);
    }
    // Labels survive re-grouping
    catalog::set_item_label(&conn, jbib0.id, Some("Police vest")).unwrap();

    use clothing_core::organization;
    let mut annotation=organization::get(&conn,jbib0.id).unwrap();
    annotation.tags=vec!["Police".into(),"police".into(),"FIB".into()];
    annotation.favorite=true;
    let written=organization::save(&conn,vec![(jbib0.id,annotation.clone())]).unwrap();
    assert_eq!(written[0].tags.len(),2);
    let mut update=written[0].clone();
    update.favorite=false;
    assert!(organization::save(&conn,vec![(jbib0.id,update),(jbib0.id,annotation)]).is_err());
    // Incremental re-import: nothing changed
    let r2 = import::import_paths(&proj, std::slice::from_ref(&packs), 4, &ctx).unwrap();
    assert_eq!(r2.files_unchanged, 14);
    assert_eq!(r2.files_processed, 0);
    let labelled = catalog::list_items(
        &conn,
        &ItemFilter {
            search: Some("Police".into()),
            ..Default::default()
        },
        0,
        10,
    )
    .unwrap();
    assert_eq!(labelled.total, 1);
    let tagged=catalog::list_items(&conn,&ItemFilter{ search:Some("favorite:true tag:FIB tag:police edited:7d".into()),..Default::default()},0,10).unwrap();
    assert_eq!(tagged.total,1);
    assert_eq!(tagged.rows[0].id,labelled.rows[0].id);

    // Remove a file → removed from index
    fs::remove_file(s.join("whatever_000.ydd")).unwrap();
    let r3 = import::import_paths(&proj, std::slice::from_ref(&packs), 2, &ctx).unwrap();
    assert_eq!(r3.files_removed, 1);

    // Original files were never modified
    assert_eq!(
        fs::read(s.join(format!("{p}^lowr_000_u.ydd"))).unwrap(),
        b"garbage that is not a resource"
    );
}

#[test]
fn single_file_import_and_cancel() {
    let tmp = tempfile::tempdir().unwrap();
    let f = tmp
        .path()
        .join("in")
        .join("mp_f_freemode_01_x^uppr_diff_003_a_uni.ytd");
    write(&f, &ytd(256, 256, TextureFormat::Dxt1, 9));
    let proj = Project::create(&tmp.path().join("p"), "Single").unwrap();
    let r = import::import_paths(&proj, &[f], 1, &JobCtx::detached()).unwrap();
    assert_eq!(r.files_processed, 1);
    let conn = proj.conn().unwrap();
    let items = catalog::list_items(
        &conn,
        &ItemFilter {
            gender: Some("female".into()),
            ..Default::default()
        },
        0,
        10,
    )
    .unwrap();
    assert_eq!(items.total, 1);
    assert_eq!(items.rows[0].slot_code, "uppr");
}

#[test]
fn export_complete_resources_without_overwrite_or_stale_assets() {
    use clothing_core::archive::export;
    use std::io::Read;
    let tmp=tempfile::tempdir().unwrap();
    let pack=tmp.path().join("test_pack");
    let manifest=pack.join("fxmanifest.lua");
    write(&manifest,b"fx_version 'cerulean'");
    let rel="stream/mp_f_freemode_01_demo^feet_000_u.ydd";
    let model=pack.join(rel);
    let bytes=ydd();
    write(&model,&bytes);
    let project=Project::create(tmp.path(),"project").unwrap();
    import::import_paths(&project,std::slice::from_ref(&pack),1,&JobCtx::detached()).unwrap();
    let ids=[catalog::list_sources(&project.conn().unwrap()).unwrap()[0].id];
    let out=tmp.path().join("pack.zip");
    assert_eq!(export(&project,&ids,&out).unwrap(),2);
    assert!(export(&project,&ids,&out).is_err());
    let mut zip=zip::ZipArchive::new(fs::File::open(&out).unwrap()).unwrap();
    let mut actual=vec![];
    zip.by_name(&format!("test_pack/{rel}")).unwrap().read_to_end(&mut actual).unwrap();
    assert_eq!(actual,bytes);
    let next=tmp.path().join("next.zip");
    write(&model,b"changed");
    assert!(export(&project,&ids,&next).is_err());
    assert!(!next.exists());
    write(&model,&bytes);
    write(&manifest,b"changed");
    assert!(export(&project,&ids,&next).is_err());
    write(&manifest,b"fx_version 'cerulean'");
    write(&pack.join("private.txt"),b"ignore");
    assert!(export(&project,&ids,&next).is_err());
    assert!(!next.exists());
}

/// Importing a pack and a folder inside it (in either order) must not list items twice.
#[test]
fn overlapping_folders_do_not_duplicate_items() {
    let tmp = tempfile::tempdir().unwrap();
    let pack = tmp.path().join("pack");
    let stream = pack.join("stream");
    let p = "mp_m_freemode_01_coll";
    write(&stream.join(format!("{p}^jbib_000_u.ydd")), &ydd());
    write(
        &stream.join(format!("{p}^jbib_diff_000_a_uni.ytd")),
        &ytd(512, 512, TextureFormat::Dxt5, 10),
    );
    let ctx = JobCtx::detached();
    for (name, first, second) in [
        ("inner-first", &stream, &pack),
        ("outer-first", &pack, &stream),
    ] {
        let proj = Project::create(&tmp.path().join("projects"), name).unwrap();
        import::import_paths(&proj, std::slice::from_ref(first), 2, &ctx).unwrap();
        let conn = proj.conn().unwrap();
        conn.execute("UPDATE items SET label = 'Weste'", [])
            .unwrap();
        let r = import::import_paths(&proj, std::slice::from_ref(second), 2, &ctx).unwrap();
        assert_eq!(r.items, 1, "{name}");
        let items = catalog::list_items(&conn, &ItemFilter::default(), 0, 10).unwrap();
        assert_eq!(items.rows[0].label.as_deref(), Some("Weste"), "{name}");
        assert_eq!(items.rows[0].texture_count, 1, "{name}");
        let sources: i64 = conn
            .query_row("SELECT COUNT(*) FROM sources", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sources, 1, "{name}");
    }
}
