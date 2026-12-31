//! Merge / add-texture integration tests on synthetic packs (no game files needed).

use clothing_core::jobs::JobCtx;
use clothing_core::merge::{self, ItemMode, MergePlan, MergeRequest, PackOptions, Selection};
use gta_formats::naming::{Gender, SlotKind};
use gta_formats::rsc7::Resource;
use gta_formats::ymt::PedVariationInfo;
use gta_formats::ytd::synthetic::{build, Spec};
use gta_formats::TextureFormat;
use std::fs;
use std::path::{Path, PathBuf};

fn ydd(tag: u8) -> Vec<u8> {
    Resource::build_single_page(165, &[tag; 256], &[0u8; 64]).unwrap()
}
fn ytd(name: &str) -> Vec<u8> {
    build(&[Spec {
        name,
        width: 64,
        height: 64,
        format: TextureFormat::Dxt1,
        levels: 1,
    }])
}
fn write(p: &Path, data: &[u8]) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, data).unwrap();
}

/// Snapshot of every file (relative path, content hash).
fn snapshot(root: &Path) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = walkdir::WalkDir::new(root)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .map(|e| {
            let rel = e
                .path()
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            (
                rel,
                blake3::hash(&fs::read(e.path()).unwrap())
                    .to_hex()
                    .to_string(),
            )
        })
        .collect();
    v.sort();
    v
}

fn no_dedup() -> PackOptions {
    PackOptions {
        skip_duplicates: false,
        ..Default::default()
    }
}

fn plan_pack(
    source: &Path,
    target: &Path,
    selection: Option<Vec<Selection>>,
    options: PackOptions,
    new_resource: bool,
) -> MergePlan {
    merge::plan_request(
        &MergeRequest::Pack {
            sources: vec![source.display().to_string()],
            selection,
            options,
            new_resource,
            genders: Default::default(),
        },
        target,
    )
    .unwrap()
}

struct Fixture {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    target: PathBuf,
    source: PathBuf,
    backups: PathBuf,
}

impl Fixture {
    fn male_ymt(&self) -> PathBuf {
        self.target.join("stream/mp_m_freemode_01_mp_m_tgt.ymt")
    }
    fn male_dir(&self) -> PathBuf {
        self.target.join("stream/mp_m_freemode_01_mp_m_tgt")
    }
    fn ymt(&self, p: &Path) -> PedVariationInfo {
        PedVariationInfo::parse(&fs::read(p).unwrap()).unwrap()
    }
}

/// Target: male jbib 0..1 (+ textures), female feet 0, male p_head 0. Source: male jbib 0 (a uni, b whi),
/// male lowr 3 (race drawable), male p_head 0, female feet 0.
fn fixture() -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    let target = root.join("tgt_pack");
    let source = root.join("incoming");
    write(
        &target.join("fxmanifest.lua"),
        b"fx_version 'cerulean'\ngame 'gta5'\n",
    );
    // male
    let mut m = PedVariationInfo::new_empty("mp_m_tgt").unwrap();
    m.add_drawable(11, &[0, 0], 1, false).unwrap();
    m.add_drawable(11, &[1], 1, false).unwrap();
    m.add_prop(0, 1).unwrap();
    write(
        &target.join("stream/mp_m_freemode_01_mp_m_tgt.ymt"),
        &m.to_bytes().unwrap(),
    );
    let md = target.join("stream/mp_m_freemode_01_mp_m_tgt");
    for (n, d) in [("jbib_000_u.ydd", ydd(1)), ("jbib_001_r.ydd", ydd(2))] {
        write(&md.join(format!("mp_m_freemode_01_mp_m_tgt^{n}")), &d);
    }
    for n in [
        "jbib_diff_000_a_uni",
        "jbib_diff_000_b_uni",
        "jbib_diff_001_a_whi",
    ] {
        write(
            &md.join(format!("mp_m_freemode_01_mp_m_tgt^{n}.ytd")),
            &ytd(n),
        );
    }
    let pd = target.join("stream/mp_m_freemode_01_p_mp_m_tgt");
    write(
        &pd.join("mp_m_freemode_01_p_mp_m_tgt^p_head_000.ydd"),
        &ydd(3),
    );
    write(
        &pd.join("mp_m_freemode_01_p_mp_m_tgt^p_head_diff_000_a.ytd"),
        &ytd("ph"),
    );
    // female
    let mut f = PedVariationInfo::new_empty("mp_f_tgt").unwrap();
    f.add_drawable(6, &[0], 1, false).unwrap();
    write(
        &target.join("stream/mp_f_freemode_01_mp_f_tgt.ymt"),
        &f.to_bytes().unwrap(),
    );
    let fd = target.join("stream/mp_f_freemode_01_mp_f_tgt");
    write(
        &fd.join("mp_f_freemode_01_mp_f_tgt^feet_000_u.ydd"),
        &ydd(4),
    );
    write(
        &fd.join("mp_f_freemode_01_mp_f_tgt^feet_diff_000_a_uni.ytd"),
        &ytd("f"),
    );

    // source pack (loose files, different collection name)
    let s = source.join("stream");
    write(&s.join("mp_m_freemode_01_src^jbib_000_u.ydd"), &ydd(10));
    write(
        &s.join("mp_m_freemode_01_src^jbib_diff_000_a_uni.ytd"),
        &ytd("s1"),
    );
    write(
        &s.join("mp_m_freemode_01_src^jbib_diff_000_b_whi.ytd"),
        &ytd("s2"),
    );
    write(&s.join("mp_m_freemode_01_src^lowr_003_r.ydd"), &ydd(11));
    write(
        &s.join("mp_m_freemode_01_src^lowr_diff_003_c_whi.ytd"),
        &ytd("s3"),
    );
    write(&s.join("mp_m_freemode_01_p_src^p_head_000.ydd"), &ydd(12));
    write(
        &s.join("mp_m_freemode_01_p_src^p_head_diff_000_a.ytd"),
        &ytd("s4"),
    );
    write(&s.join("mp_f_freemode_01_src^feet_000_u.ydd"), &ydd(13));
    write(
        &s.join("mp_f_freemode_01_src^feet_diff_000_a_uni.ytd"),
        &ytd("s5"),
    );
    let backups = root.join("backups");
    Fixture {
        _tmp: tmp,
        root,
        target,
        source,
        backups,
    }
}

#[test]
fn append_pack_end_to_end() {
    let fx = fixture();
    let src_before = snapshot(&fx.source);
    let tgt_before = snapshot(&fx.target);
    let plan = merge::plan_merge(&fx.source, &fx.target).unwrap();
    assert!(plan.errors.is_empty(), "{:?}", plan.errors);
    assert_eq!(plan.items.len(), 4);
    // planning writes nothing
    assert_eq!(snapshot(&fx.target), tgt_before);

    let jbib = plan.items.iter().find(|i| i.slot_code == "jbib").unwrap();
    assert_eq!(
        (jbib.new_drawable, jbib.tex_ids.clone(), jbib.mode),
        (2, vec![0, 1], ItemMode::New)
    );
    let lowr = plan.items.iter().find(|i| i.slot_code == "lowr").unwrap();
    assert_eq!(lowr.new_drawable, 0);
    assert_eq!(lowr.tex_ids, vec![1]);
    // without a source YMT the mask follows the model: 17 loads `_r`, 1 loads `_u`
    assert_eq!((lowr.prop_mask, jbib.prop_mask), (17, 1));
    // letter c is renumbered to a, race drawable variant kept
    let names: Vec<String> = lowr
        .files
        .iter()
        .map(|f| {
            Path::new(&f.to)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .to_string()
        })
        .collect();
    assert!(
        names.contains(&"mp_m_freemode_01_mp_m_tgt^lowr_000_r.ydd".to_string()),
        "{names:?}"
    );
    assert!(
        names.contains(&"mp_m_freemode_01_mp_m_tgt^lowr_diff_000_a_whi.ytd".to_string()),
        "{names:?}"
    );
    let prop = plan
        .items
        .iter()
        .find(|i| i.kind == SlotKind::Prop)
        .unwrap();
    assert_eq!(prop.new_drawable, 1);
    assert!(prop.files[0].to.contains("mp_m_freemode_01_p_mp_m_tgt"));
    let feet = plan
        .items
        .iter()
        .find(|i| i.gender == Gender::Female)
        .unwrap();
    assert_eq!(feet.new_drawable, 1);

    let r = merge::execute_merge(&plan, &fx.backups, &JobCtx::detached()).unwrap();
    assert_eq!(r.files_written, 9);
    assert_eq!(r.ymts_updated.len(), 2);
    assert_eq!(snapshot(&fx.source), src_before, "source untouched");
    let m = fx.ymt(&fx.male_ymt());
    assert_eq!(m.drawable_count(11), 3);
    assert_eq!(
        m.drawable(11, 2)
            .unwrap()
            .textures
            .iter()
            .map(|t| t[0])
            .collect::<Vec<_>>(),
        vec![0, 1]
    );
    assert_eq!(m.drawable(4, 0).unwrap().textures[0][0], 1);
    assert_eq!(m.prop_count(0), 2);
    assert_eq!(
        fx.ymt(&fx.target.join("stream/mp_f_freemode_01_mp_f_tgt.ymt"))
            .drawable_count(6),
        2
    );
    assert!(fx
        .male_dir()
        .join("mp_m_freemode_01_mp_m_tgt^jbib_diff_002_b_whi.ytd")
        .exists());

    // identical models are skipped by default
    let dup = merge::plan_merge(&fx.source, &fx.target).unwrap();
    assert!(dup.items.is_empty());
    assert_eq!(dup.summary.duplicates, 4, "{:?}", dup.warnings);
    // without duplicate check the next plan continues numbering
    let again = plan_pack(&fx.source, &fx.target, None, no_dedup(), false);
    assert_eq!(
        again
            .items
            .iter()
            .find(|i| i.slot_code == "jbib")
            .unwrap()
            .new_drawable,
        3
    );

    // undo restores the target byte for byte
    let hist = merge::merge_history(&fx.backups);
    assert_eq!(hist.len(), 1);
    let u = merge::undo_merge(Path::new(&hist[0].backup_dir)).unwrap();
    assert_eq!(u.removed, 9);
    assert!(u.kept_modified.is_empty());
    assert_eq!(snapshot(&fx.target), tgt_before);
    assert!(merge::merge_history(&fx.backups).is_empty());
    assert!(
        merge::undo_merge(Path::new(&hist[0].backup_dir)).is_err(),
        "double undo"
    );
}

/// An XML target stays XML, gets the same entries as a binary one and can be undone.
#[test]
fn append_to_xml_ymt() {
    let run = |xml: bool| {
        let fx = fixture();
        if xml {
            fs::write(fx.male_ymt(), fx.ymt(&fx.male_ymt()).to_xml()).unwrap();
        }
        let before = snapshot(&fx.target);
        let plan = merge::plan_merge(&fx.source, &fx.target).unwrap();
        assert!(plan.errors.is_empty(), "{:?}", plan.errors);
        let r = merge::execute_merge(&plan, &fx.backups, &JobCtx::detached()).unwrap();
        let y = fx.ymt(&fx.male_ymt());
        assert_eq!(y.xml, xml);
        assert_eq!(y.drawable_count(11), 3);
        merge::undo_merge(Path::new(&r.backup_dir)).unwrap();
        assert_eq!(snapshot(&fx.target), before);
        y.to_xml()
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn stale_plan_is_rejected() {
    let fx = fixture();
    let plan = merge::plan_merge(&fx.source, &fx.target).unwrap();
    // someone else appends a drawable meanwhile
    let mut m = fx.ymt(&fx.male_ymt());
    m.add_drawable(11, &[0], 1, false).unwrap();
    fs::write(fx.male_ymt(), m.to_bytes().unwrap()).unwrap();
    let before = snapshot(&fx.target);
    assert!(merge::execute_merge(&plan, &fx.backups, &JobCtx::detached()).is_err());
    assert_eq!(snapshot(&fx.target), before);
}

#[test]
fn never_overwrites_and_rolls_back() {
    let fx = fixture();
    let plan = merge::plan_merge(&fx.source, &fx.target).unwrap();
    // a file appears at a planned destination after planning
    let victim = PathBuf::from(&plan.items.last().unwrap().files.last().unwrap().to);
    write(&victim, b"user data");
    let before = snapshot(&fx.target);
    assert!(merge::execute_merge(&plan, &fx.backups, &JobCtx::detached()).is_err());
    assert_eq!(snapshot(&fx.target), before, "rolled back, user file kept");
    assert_eq!(fs::read(&victim).unwrap(), b"user data");
    // and a fresh plan reports the conflict
    let p2 = merge::plan_merge(&fx.source, &fx.target).unwrap();
    assert!(
        p2.errors.iter().any(|e| e.contains("existiert")),
        "{:?}",
        p2.errors
    );
}

#[test]
fn cancel_rolls_back() {
    let fx = fixture();
    let before = snapshot(&fx.target);
    let plan = merge::plan_merge(&fx.source, &fx.target).unwrap();
    assert!(merge::execute_merge(&plan, &fx.backups, &JobCtx::cancelled()).is_err());
    assert_eq!(snapshot(&fx.target), before);
    assert!(merge::merge_history(&fx.backups).is_empty());
}

#[test]
fn undo_order_and_modified_files() {
    let fx = fixture();
    let before = snapshot(&fx.target);
    let p1 = merge::plan_merge(&fx.source, &fx.target).unwrap();
    merge::execute_merge(&p1, &fx.backups, &JobCtx::detached()).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let p2 = plan_pack(&fx.source, &fx.target, None, no_dedup(), false);
    merge::execute_merge(&p2, &fx.backups, &JobCtx::detached()).unwrap();
    let hist = merge::merge_history(&fx.backups);
    assert_eq!(hist.len(), 2);
    let (newer, older) = (&hist[0], &hist[1]);
    assert!(
        merge::undo_merge(Path::new(&older.backup_dir)).is_err(),
        "older first must be refused"
    );
    // user edits a file created by the newer merge
    let edited = PathBuf::from(&p2.items[0].files[0].to);
    fs::write(&edited, b"edited by user").unwrap();
    let u = merge::undo_merge(Path::new(&newer.backup_dir)).unwrap();
    assert_eq!(u.kept_modified.len(), 1);
    assert!(edited.exists());
    fs::remove_file(&edited).unwrap();
    merge::undo_merge(Path::new(&older.backup_dir)).unwrap();
    assert_eq!(snapshot(&fx.target), before);
}

#[test]
fn add_textures_component_and_prop() {
    let fx = fixture();
    let before = snapshot(&fx.target);
    let t1 = fx.root.join("new/red.ytd");
    let t2 = fx.root.join("new/blue.ytd");
    write(&t1, &ytd("red"));
    write(&t2, &ytd("blue"));
    // jbib_001 is a "whi" drawable with 1 texture -> new b, c with race id 1
    let plan = merge::plan_add_textures(
        &fx.target,
        Gender::Male,
        SlotKind::Component,
        11,
        1,
        &[t1.clone(), t2.clone()],
    )
    .unwrap();
    assert!(plan.errors.is_empty(), "{:?}", plan.errors);
    let it = &plan.items[0];
    assert_eq!(
        (it.mode, it.first_texture, it.tex_ids.clone()),
        (ItemMode::AddTextures, 1, vec![1, 1])
    );
    let names: Vec<String> = it
        .files
        .iter()
        .map(|f| {
            Path::new(&f.to)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .to_string()
        })
        .collect();
    assert_eq!(
        names,
        vec![
            "mp_m_freemode_01_mp_m_tgt^jbib_diff_001_b_whi.ytd",
            "mp_m_freemode_01_mp_m_tgt^jbib_diff_001_c_whi.ytd"
        ]
    );
    merge::execute_merge(&plan, &fx.backups, &JobCtx::detached()).unwrap();
    let m = fx.ymt(&fx.male_ymt());
    assert_eq!(
        m.drawable(11, 1)
            .unwrap()
            .textures
            .iter()
            .map(|t| t[0])
            .collect::<Vec<_>>(),
        vec![1, 1, 1]
    );
    assert_eq!(
        m.drawable(11, 0).unwrap().textures.len(),
        2,
        "other drawable unchanged"
    );

    // prop: p_head_000 gets b (no race suffix)
    let pp = merge::plan_add_textures(
        &fx.target,
        Gender::Male,
        SlotKind::Prop,
        0,
        0,
        std::slice::from_ref(&t1),
    )
    .unwrap();
    assert!(pp.errors.is_empty(), "{:?}", pp.errors);
    assert!(pp.items[0].files[0]
        .to
        .ends_with("mp_m_freemode_01_p_mp_m_tgt^p_head_diff_000_b.ytd"));
    merge::execute_merge(&pp, &fx.backups, &JobCtx::detached()).unwrap();
    assert_eq!(fx.ymt(&fx.male_ymt()).prop_texture_count(0, 0), Some(2));

    // errors: missing drawable, not a ytd, too many textures
    let e = merge::plan_add_textures(
        &fx.target,
        Gender::Male,
        SlotKind::Component,
        11,
        9,
        std::slice::from_ref(&t1),
    )
    .unwrap();
    assert!(!e.errors.is_empty());
    let bad = fx.root.join("new/bad.ytd");
    write(&bad, b"not a texture");
    let e = merge::plan_add_textures(&fx.target, Gender::Male, SlotKind::Component, 11, 0, &[bad])
        .unwrap();
    assert!(!e.errors.is_empty());
    let many: Vec<PathBuf> = (0..25).map(|_| t1.clone()).collect();
    let e = merge::plan_add_textures(&fx.target, Gender::Male, SlotKind::Component, 11, 0, &many)
        .unwrap();
    assert!(e.errors.iter().any(|x| x.contains("26")), "{:?}", e.errors);

    // undo both (newest first) restores everything
    for h in merge::merge_history(&fx.backups) {
        merge::undo_merge(Path::new(&h.backup_dir)).unwrap();
    }
    assert_eq!(snapshot(&fx.target), before);
}

#[test]
fn rejects_nested_and_missing_folders() {
    let fx = fixture();
    assert!(merge::plan_merge(&fx.target.join("stream"), &fx.target).is_err());
    assert!(merge::plan_merge(&fx.root.join("nope"), &fx.target).is_err());
    let empty = fx.root.join("empty");
    fs::create_dir_all(&empty).unwrap();
    let p = merge::plan_merge(&fx.source, &empty).unwrap();
    assert!(!p.errors.is_empty(), "target without YMT");
}

#[test]
fn new_resource_from_scratch() {
    let fx = fixture();
    let dest = fx.root.join("star_new");
    let plan = plan_pack(&fx.source, &dest, None, PackOptions::default(), true);
    assert!(plan.errors.is_empty(), "{:?}", plan.errors);
    assert!(!dest.exists(), "dry run writes nothing");
    assert!(plan.summary.new_resource);
    let kinds: Vec<(&str, &str)> = plan
        .writes
        .iter()
        .map(|w| (w.kind.as_str(), w.action.as_str()))
        .collect();
    assert_eq!(
        kinds.iter().filter(|k| **k == ("ymt", "create")).count(),
        2,
        "{kinds:?}"
    );
    assert_eq!(
        kinds
            .iter()
            .filter(|k| **k == ("shopMeta", "create"))
            .count(),
        2,
        "{kinds:?}"
    );
    assert!(kinds.contains(&("manifest", "create")));

    merge::execute_merge(&plan, &fx.backups, &JobCtx::detached()).unwrap();
    let manifest = fs::read_to_string(dest.join("fxmanifest.lua")).unwrap();
    assert!(
        manifest.contains(
            "data_file 'SHOP_PED_APPAREL_META_FILE' 'mp_m_freemode_01_mp_m_star_new_shop.meta'"
        ),
        "{manifest}"
    );
    let shop = fs::read_to_string(dest.join("mp_m_freemode_01_mp_m_star_new_shop.meta")).unwrap();
    assert_eq!(merge_shop_dlc(&shop), "mp_m_star_new");
    let m = PedVariationInfo::parse(
        &fs::read(dest.join("stream/mp_m_freemode_01_mp_m_star_new.ymt")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        (m.drawable_count(11), m.drawable_count(4), m.prop_count(0)),
        (1, 1, 1)
    );
    assert_eq!(
        m.drawable(11, 0)
            .unwrap()
            .textures
            .iter()
            .map(|t| t[0])
            .collect::<Vec<_>>(),
        vec![0, 1]
    );
    assert!(dest
        .join("stream/mp_m_freemode_01_mp_m_star_new/mp_m_freemode_01_mp_m_star_new^jbib_000_u.ydd")
        .exists());

    // a second "new" resource into the same, now non-empty, folder is refused
    let again = merge::plan_request(
        &MergeRequest::Pack {
            sources: vec![fx.source.display().to_string()],
            selection: None,
            options: no_dedup(),
            new_resource: true,
            genders: Default::default(),
        },
        &dest,
    );
    assert!(again.is_err() || !again.unwrap().errors.is_empty());

    // undo removes the whole resource again
    let h = merge::merge_history(&fx.backups);
    merge::undo_merge(Path::new(&h[0].backup_dir)).unwrap();
    assert!(!dest.exists() || snapshot(&dest).is_empty());
}

fn merge_shop_dlc(text: &str) -> String {
    clothing_core::shopmeta::dlc_name(text).unwrap()
}

#[test]
fn overflow_into_new_collection() {
    let fx = fixture();
    let before = snapshot(&fx.target);
    // male jbib already has 2 drawables -> with a limit of 2 the new one overflows
    let opts = PackOptions {
        max_per_collection: 2,
        ..Default::default()
    };
    let plan = plan_pack(&fx.source, &fx.target, None, opts, false);
    assert!(plan.errors.is_empty(), "{:?}", plan.errors);
    let jbib = plan.items.iter().find(|i| i.slot_code == "jbib").unwrap();
    assert_eq!(
        (jbib.target_collection.as_str(), jbib.new_drawable),
        ("mp_m_tgt_2", 0)
    );
    let lowr = plan.items.iter().find(|i| i.slot_code == "lowr").unwrap();
    assert_eq!(
        lowr.target_collection, "mp_m_tgt",
        "slot with room stays in the old collection"
    );
    assert_eq!(plan.summary.new_collections, vec!["mp_m_tgt_2".to_string()]);
    assert!(plan
        .writes
        .iter()
        .any(|w| w.kind == "manifest" && w.action == "modify"));

    merge::execute_merge(&plan, &fx.backups, &JobCtx::detached()).unwrap();
    let manifest = fs::read_to_string(fx.target.join("fxmanifest.lua")).unwrap();
    assert!(
        manifest.starts_with("fx_version 'cerulean'\ngame 'gta5'\n"),
        "original lines kept"
    );
    assert!(manifest.contains("'mp_m_freemode_01_mp_m_tgt_2_shop.meta'"));
    let n = PedVariationInfo::parse(
        &fs::read(fx.target.join("stream/mp_m_freemode_01_mp_m_tgt_2.ymt")).unwrap(),
    )
    .unwrap();
    assert_eq!(n.drawable_count(11), 1);
    assert_eq!(
        fx.ymt(&fx.male_ymt()).drawable_count(11),
        2,
        "existing ids unchanged"
    );

    let h = merge::merge_history(&fx.backups);
    let u = merge::undo_merge(Path::new(&h[0].backup_dir)).unwrap();
    assert!(u.kept_modified.is_empty());
    assert_eq!(snapshot(&fx.target), before);
}

#[test]
fn selection_with_letters_and_mapping() {
    let fx = fixture();
    let scan = merge::scan_sources(std::slice::from_ref(&fx.source), Some(&fx.target), &Default::default()).unwrap();
    assert_eq!(scan.items.len(), 4);
    assert!(scan
        .items
        .iter()
        .all(|e| e.problem.is_none() && e.duplicate_of.is_none()));
    let jbib = scan.items.iter().find(|e| e.slot_code == "jbib").unwrap();
    assert_eq!(jbib.key, "male|src|c|jbib|000");
    let sel = vec![Selection {
        key: jbib.key.clone(),
        letters: vec!['b'],
        collection: None,
    }];
    let plan = plan_pack(
        &fx.source,
        &fx.target,
        Some(sel),
        PackOptions::default(),
        false,
    );
    assert!(plan.errors.is_empty(), "{:?}", plan.errors);
    assert_eq!(plan.items.len(), 1);
    let it = &plan.items[0];
    assert_eq!(
        (it.textures, it.tex_ids.clone(), it.texture_map.clone()),
        (1, vec![1], vec![('b', 'a')])
    );
    assert!(it
        .files
        .iter()
        .any(|f| f.to.ends_with("^jbib_diff_002_a_whi.ytd")));

    let rows = merge::id_mapping(&plan);
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (
            rows[0].source_drawable,
            rows[0].source_texture,
            rows[0].target_drawable,
            rows[0].target_texture
        ),
        (0, 'b', 2, 'a')
    );
    let csv = merge::id_mapping_csv(&rows);
    assert!(
        csv.lines().count() == 2 && csv.lines().nth(1).unwrap().contains("jbib"),
        "{csv}"
    );
    let out = fx.root.join("map.csv");
    assert_eq!(merge::export_mapping(&plan, &out).unwrap(), 1);
    assert!(fs::read_to_string(&out).unwrap().contains("mp_m_tgt"));

    // unknown key is an error, not silently ignored
    let bad = vec![Selection {
        key: "male|src|c|jbib|099".into(),
        letters: vec![],
        collection: None,
    }];
    assert!(!plan_pack(
        &fx.source,
        &fx.target,
        Some(bad),
        PackOptions::default(),
        false
    )
    .errors
    .is_empty());
}

#[test]
fn shop_meta_is_appended() {
    let fx = fixture();
    let shop = fx.target.join("mp_m_freemode_01_mp_m_tgt_shop.meta");
    let original = clothing_core::shopmeta::generate(Gender::Male, "mp_m_tgt", &[]);
    write(&shop, original.as_bytes());
    let plan = merge::plan_merge(&fx.source, &fx.target).unwrap();
    assert!(plan.writes.iter().any(|w| w.kind == "shopMeta"
        && w.action == "modify"
        && w.path.ends_with("mp_m_tgt_shop.meta")));
    merge::execute_merge(&plan, &fx.backups, &JobCtx::detached()).unwrap();
    let text = fs::read_to_string(&shop).unwrap();
    // jbib 2 a+b, lowr 0 a, p_head 1 a
    assert_eq!(text.matches("<Item>").count(), 4, "{text}");
    assert!(text.contains("<localDrawableIndex value=\"2\" />"));
    assert!(text.contains("<localPropIndex value=\"1\" />"));
    let h = merge::merge_history(&fx.backups);
    merge::undo_merge(Path::new(&h[0].backup_dir)).unwrap();
    assert_eq!(fs::read_to_string(&shop).unwrap(), original);
}

#[test]
fn shoes_reject_chains_even_if_the_dictionary_was_renamed() {
    let fx = fixture();
    let before = snapshot(&fx.target);
    for (file, inner) in [
        ("teef_diff_000_a_uni.ytd", "custom"),
        ("feet_diff_000_a_uni.ytd", "teef_diff_000_a_uni"),
        ("renamed.ytd", "TEEF_DIFF_004_B_UNI"),
    ] {
        let path = fx.root.join(file);
        write(&path, &ytd(inner));
        let plan = merge::plan_add_textures(
            &fx.target,
            Gender::Female,
            SlotKind::Component,
            6,
            0,
            &[path],
        )
        .unwrap();
        assert!(
            plan.errors
                .iter()
                .any(|e| e.contains("teef") && e.contains("feet")),
            "{:?}",
            plan.errors
        );
        assert!(merge::execute_merge(&plan, &fx.backups, &JobCtx::detached()).is_err());
    }
    assert_eq!(snapshot(&fx.target), before);
}

#[test]
fn same_length_source_change_invalidates_merge_preview() {
    let fx = fixture();
    let before = snapshot(&fx.target);
    let plan = merge::plan_merge(&fx.source, &fx.target).unwrap();
    let source = &plan.items[0]
        .files
        .iter()
        .find(|f| f.role == "drawable")
        .unwrap()
        .from;
    let mut data = fs::read(source).unwrap();
    data[16] ^= 1;
    fs::write(source, data).unwrap();
    assert!(merge::execute_merge(&plan, &fx.backups, &JobCtx::detached()).is_err());
    assert_eq!(snapshot(&fx.target), before);
}

#[test]
fn outfit_rejects_mixed_slots_stale_versions_and_replaced_textures() {
    use clothing_core::{catalog, import, outfits::*, project::Project};
    let fx = fixture();
    let p = Project::create(&fx.root.join("projects"), "Outfit").unwrap();
    let project = p.manifest().id;
    let scan = || {
        import::import_paths(&p, std::slice::from_ref(&fx.target), 2, &JobCtx::detached()).unwrap()
    };
    scan();
    let c = p.conn().unwrap();
    let id = c
        .query_row(
            "SELECT id FROM items WHERE slot_code='jbib' AND drawable=0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let matches = catalog::list_items(
        &c,
        &catalog::ItemFilter {
            search: Some("gender:male type:jbib resource:tgt jbib_diff_000_a_uni.ytd".into()),
            ..Default::default()
        },
        0,
        10,
    )
    .unwrap();
    assert_eq!(matches.total, 1);
    let d = catalog::get_item(&c, id).unwrap();
    let file = &d.variations[0].file;
    let pick = Pick {
        item_id: id,
        variant_id: Some(file.id),
    };
    assert!(preview(&p, "x", &[pick.clone(), pick.clone()]).is_err());
    let o = preview(&p, "Uniform", &[pick]).unwrap();
    let key = write(&p, &project, None, 0, Some(&o)).unwrap();
    assert!(write(&p, &project, Some(&key), 0, None).is_err());
    scan();
    assert_eq!(list(&p).unwrap()[0]["picks"][0]["itemId"].is_number(), true);
    fs::write(&file.abs_path, ytd("replacement_texture_name_longer")).unwrap();
    scan();
    assert!(list(&p).unwrap()[0]["picks"][0].is_null());
    assert!(write(&p, &project, Some(&key), 1, Some(&o)).is_err());
    write(&p, &project, Some(&key), 1, None).unwrap();
    assert!(list(&p).unwrap().is_empty());
}
