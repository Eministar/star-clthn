//! Merge / add-texture integration tests on synthetic packs (no game files needed).

use clothing_core::jobs::JobCtx;
use clothing_core::merge::{self, ItemMode};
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
    build(&[Spec { name, width: 64, height: 64, format: TextureFormat::Dxt1, levels: 1 }])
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
            let rel = e.path().strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            (rel, blake3::hash(&fs::read(e.path()).unwrap()).to_hex().to_string())
        })
        .collect();
    v.sort();
    v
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
    write(&target.join("fxmanifest.lua"), b"fx_version 'cerulean'\ngame 'gta5'\n");
    // male
    let mut m = PedVariationInfo::new_empty("mp_m_tgt").unwrap();
    m.add_drawable(11, &[0, 0], 1, false).unwrap();
    m.add_drawable(11, &[1], 1, false).unwrap();
    m.add_prop(0, 1).unwrap();
    write(&target.join("stream/mp_m_freemode_01_mp_m_tgt.ymt"), &m.to_bytes().unwrap());
    let md = target.join("stream/mp_m_freemode_01_mp_m_tgt");
    for (n, d) in [("jbib_000_u.ydd", ydd(1)), ("jbib_001_r.ydd", ydd(2))] {
        write(&md.join(format!("mp_m_freemode_01_mp_m_tgt^{n}")), &d);
    }
    for n in ["jbib_diff_000_a_uni", "jbib_diff_000_b_uni", "jbib_diff_001_a_whi"] {
        write(&md.join(format!("mp_m_freemode_01_mp_m_tgt^{n}.ytd")), &ytd(n));
    }
    let pd = target.join("stream/mp_m_freemode_01_p_mp_m_tgt");
    write(&pd.join("mp_m_freemode_01_p_mp_m_tgt^p_head_000.ydd"), &ydd(3));
    write(&pd.join("mp_m_freemode_01_p_mp_m_tgt^p_head_diff_000_a.ytd"), &ytd("ph"));
    // female
    let mut f = PedVariationInfo::new_empty("mp_f_tgt").unwrap();
    f.add_drawable(6, &[0], 1, false).unwrap();
    write(&target.join("stream/mp_f_freemode_01_mp_f_tgt.ymt"), &f.to_bytes().unwrap());
    let fd = target.join("stream/mp_f_freemode_01_mp_f_tgt");
    write(&fd.join("mp_f_freemode_01_mp_f_tgt^feet_000_u.ydd"), &ydd(4));
    write(&fd.join("mp_f_freemode_01_mp_f_tgt^feet_diff_000_a_uni.ytd"), &ytd("f"));

    // source pack (loose files, different collection name)
    let s = source.join("stream");
    write(&s.join("mp_m_freemode_01_src^jbib_000_u.ydd"), &ydd(10));
    write(&s.join("mp_m_freemode_01_src^jbib_diff_000_a_uni.ytd"), &ytd("s1"));
    write(&s.join("mp_m_freemode_01_src^jbib_diff_000_b_whi.ytd"), &ytd("s2"));
    write(&s.join("mp_m_freemode_01_src^lowr_003_r.ydd"), &ydd(11));
    write(&s.join("mp_m_freemode_01_src^lowr_diff_003_c_whi.ytd"), &ytd("s3"));
    write(&s.join("mp_m_freemode_01_p_src^p_head_000.ydd"), &ydd(12));
    write(&s.join("mp_m_freemode_01_p_src^p_head_diff_000_a.ytd"), &ytd("s4"));
    write(&s.join("mp_f_freemode_01_src^feet_000_u.ydd"), &ydd(13));
    write(&s.join("mp_f_freemode_01_src^feet_diff_000_a_uni.ytd"), &ytd("s5"));
    let backups = root.join("backups");
    Fixture { _tmp: tmp, root, target, source, backups }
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
    assert_eq!((jbib.new_drawable, jbib.tex_ids.clone(), jbib.mode), (2, vec![0, 1], ItemMode::New));
    let lowr = plan.items.iter().find(|i| i.slot_code == "lowr").unwrap();
    assert_eq!(lowr.new_drawable, 0);
    assert_eq!(lowr.tex_ids, vec![1]);
    // letter c is renumbered to a, race drawable variant kept
    let names: Vec<String> = lowr.files.iter().map(|f| Path::new(&f.to).file_name().unwrap().to_string_lossy().to_string()).collect();
    assert!(names.contains(&"mp_m_freemode_01_mp_m_tgt^lowr_000_r.ydd".to_string()), "{names:?}");
    assert!(names.contains(&"mp_m_freemode_01_mp_m_tgt^lowr_diff_000_a_whi.ytd".to_string()), "{names:?}");
    let prop = plan.items.iter().find(|i| i.kind == SlotKind::Prop).unwrap();
    assert_eq!(prop.new_drawable, 1);
    assert!(prop.files[0].to.contains("mp_m_freemode_01_p_mp_m_tgt"));
    let feet = plan.items.iter().find(|i| i.gender == Gender::Female).unwrap();
    assert_eq!(feet.new_drawable, 1);

    let r = merge::execute_merge(&plan, &fx.backups, &JobCtx::detached()).unwrap();
    assert_eq!(r.files_written, 9);
    assert_eq!(r.ymts_updated.len(), 2);
    assert_eq!(snapshot(&fx.source), src_before, "source untouched");
    let m = fx.ymt(&fx.male_ymt());
    assert_eq!(m.drawable_count(11), 3);
    assert_eq!(m.drawable(11, 2).unwrap().textures.iter().map(|t| t[0]).collect::<Vec<_>>(), vec![0, 1]);
    assert_eq!(m.drawable(4, 0).unwrap().textures[0][0], 1);
    assert_eq!(m.prop_count(0), 2);
    assert_eq!(fx.ymt(&fx.target.join("stream/mp_f_freemode_01_mp_f_tgt.ymt")).drawable_count(6), 2);
    assert!(fx.male_dir().join("mp_m_freemode_01_mp_m_tgt^jbib_diff_002_b_whi.ytd").exists());

    // next plan continues numbering
    let again = merge::plan_merge(&fx.source, &fx.target).unwrap();
    assert_eq!(again.items.iter().find(|i| i.slot_code == "jbib").unwrap().new_drawable, 3);

    // undo restores the target byte for byte
    let hist = merge::merge_history(&fx.backups);
    assert_eq!(hist.len(), 1);
    let u = merge::undo_merge(Path::new(&hist[0].backup_dir)).unwrap();
    assert_eq!(u.removed, 9);
    assert!(u.kept_modified.is_empty());
    assert_eq!(snapshot(&fx.target), tgt_before);
    assert!(merge::merge_history(&fx.backups).is_empty());
    assert!(merge::undo_merge(Path::new(&hist[0].backup_dir)).is_err(), "double undo");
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
    assert!(p2.errors.iter().any(|e| e.contains("existiert")), "{:?}", p2.errors);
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
    let p2 = merge::plan_merge(&fx.source, &fx.target).unwrap();
    merge::execute_merge(&p2, &fx.backups, &JobCtx::detached()).unwrap();
    let hist = merge::merge_history(&fx.backups);
    assert_eq!(hist.len(), 2);
    let (newer, older) = (&hist[0], &hist[1]);
    assert!(merge::undo_merge(Path::new(&older.backup_dir)).is_err(), "older first must be refused");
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
    let plan = merge::plan_add_textures(&fx.target, Gender::Male, SlotKind::Component, 11, 1, &[t1.clone(), t2.clone()]).unwrap();
    assert!(plan.errors.is_empty(), "{:?}", plan.errors);
    let it = &plan.items[0];
    assert_eq!((it.mode, it.first_texture, it.tex_ids.clone()), (ItemMode::AddTextures, 1, vec![1, 1]));
    let names: Vec<String> = it.files.iter().map(|f| Path::new(&f.to).file_name().unwrap().to_string_lossy().to_string()).collect();
    assert_eq!(
        names,
        vec!["mp_m_freemode_01_mp_m_tgt^jbib_diff_001_b_whi.ytd", "mp_m_freemode_01_mp_m_tgt^jbib_diff_001_c_whi.ytd"]
    );
    merge::execute_merge(&plan, &fx.backups, &JobCtx::detached()).unwrap();
    let m = fx.ymt(&fx.male_ymt());
    assert_eq!(m.drawable(11, 1).unwrap().textures.iter().map(|t| t[0]).collect::<Vec<_>>(), vec![1, 1, 1]);
    assert_eq!(m.drawable(11, 0).unwrap().textures.len(), 2, "other drawable unchanged");

    // prop: p_head_000 gets b (no race suffix)
    let pp = merge::plan_add_textures(&fx.target, Gender::Male, SlotKind::Prop, 0, 0, std::slice::from_ref(&t1)).unwrap();
    assert!(pp.errors.is_empty(), "{:?}", pp.errors);
    assert!(pp.items[0].files[0].to.ends_with("mp_m_freemode_01_p_mp_m_tgt^p_head_diff_000_b.ytd"));
    merge::execute_merge(&pp, &fx.backups, &JobCtx::detached()).unwrap();
    assert_eq!(fx.ymt(&fx.male_ymt()).prop_texture_count(0, 0), Some(2));

    // errors: missing drawable, not a ytd, too many textures
    let e = merge::plan_add_textures(&fx.target, Gender::Male, SlotKind::Component, 11, 9, std::slice::from_ref(&t1)).unwrap();
    assert!(!e.errors.is_empty());
    let bad = fx.root.join("new/bad.ytd");
    write(&bad, b"not a texture");
    let e = merge::plan_add_textures(&fx.target, Gender::Male, SlotKind::Component, 11, 0, &[bad]).unwrap();
    assert!(!e.errors.is_empty());
    let many: Vec<PathBuf> = (0..25).map(|_| t1.clone()).collect();
    let e = merge::plan_add_textures(&fx.target, Gender::Male, SlotKind::Component, 11, 0, &many).unwrap();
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
