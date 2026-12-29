//! Clothing must be recognised however files are named, sorted or packed.
use clothing_core::merge::{self, MergeRequest, PackOptions, SourceEntry};
use clothing_core::expand::expand;
use gta_formats::naming::Gender;
use gta_formats::rsc7::Resource;
use gta_formats::texture_format::TextureFormat;
use gta_formats::ymt::PedVariationInfo;
use gta_formats::ytd::synthetic::{build, Spec};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

fn write(root: &Path, file: &str, data: &[u8]) {
    let p = root.join(file);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, data).unwrap();
}
/// A model that references the texture `inner`; `tag` makes its content unique.
fn ydd(inner: &str, tag: u8) -> Vec<u8> {
    let mut sys = vec![tag; 64];
    sys.extend(b"\0");
    sys.extend(inner.as_bytes());
    sys.extend(b"\0");
    sys.resize(512, 0);
    Resource::build_single_page(165, &sys, &[0u8; 64]).unwrap()
}
fn ytd(inner: &str, size: u16) -> Vec<u8> {
    build(&[Spec { name: inner, width: size, height: size, format: TextureFormat::Dxt1, levels: 1 }])
}
fn scan(sources: &[PathBuf]) -> Vec<SourceEntry> {
    merge::scan_sources(sources, None, &BTreeMap::new()).unwrap().items
}
/// "f lowr_003 ab" per item, "?" for an open gender, "!" for a problem.
fn short(items: &[SourceEntry]) -> Vec<String> {
    let mut v: Vec<String> = items
        .iter()
        .map(|e| {
            let g = if e.needs_gender { "?" } else { &e.gender.as_str()[..1] };
            let letters: String = e.textures.iter().map(|t| t.letter).collect();
            format!("{g} {}_{:03} {letters}{}", e.slot_code, e.drawable, if e.problem.is_some() { "!" } else { "" })
        })
        .collect();
    v.sort();
    v
}
const META: &[u8] = b"<ShopPedApparel><pedName>mp_m_freemode_01</pedName><dlcName>mp_m_trikot</dlcName></ShopPedApparel>";

#[test]
fn renamed_discord_files_merge_with_new_number() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("Neuer Ordner");
    let mut ymt = PedVariationInfo::new_empty("mp_m_trikot").unwrap();
    ymt.add_drawable(11, &[0], 65, false).unwrap();
    write(&src, "13zws3j.ymt", &ymt.to_bytes().unwrap());
    write(&src, "z4db458.meta", META);
    write(&src, "1qz548v.lua", b"files {}");
    // the numbers inside model and texture do not match
    write(&src, "br7xrwr.ydd", &ydd("jbib_diff_017_a_uni", 1));
    write(&src, "r2qhh15.ytd", &ytd("jbib_diff_000_a_uni", 64));
    let sources = vec![src.clone()];
    assert_eq!(short(&scan(&sources)), ["m jbib_017 a"]);

    let target = tmp.path().join("pack");
    let mut t = PedVariationInfo::new_empty("mp_m_tgt").unwrap();
    for _ in 0..5 {
        t.add_drawable(11, &[0], 1, false).unwrap();
    }
    write(&target, "fxmanifest.lua", b"fx_version 'cerulean'\n");
    write(&target, "stream/mp_m_freemode_01_mp_m_tgt.ymt", &t.to_bytes().unwrap());
    let plan = merge::plan_request(
        &MergeRequest::Pack {
            sources: vec![src.display().to_string()],
            selection: None,
            options: PackOptions::default(),
            new_resource: false,
            genders: BTreeMap::new(),
        },
        &target,
    )
    .unwrap();
    assert!(plan.errors.is_empty(), "{:?}", plan.errors);
    assert_eq!((plan.items.len(), plan.items[0].new_drawable, plan.items[0].prop_mask), (1, 5, 65));
    let to: Vec<&str> = plan.items[0].files.iter().map(|f| f.to.rsplit(['/', '\\']).next().unwrap()).collect();
    assert_eq!(to, ["mp_m_freemode_01_mp_m_tgt^jbib_005_u.ydd", "mp_m_freemode_01_mp_m_tgt^jbib_diff_005_a_uni.ytd"]);
    // the pack is found from outside and from inside
    let pack = vec![target.display().to_string()];
    assert_eq!(merge::find_packs(tmp.path()), pack);
    assert_eq!(merge::find_packs(&target.join("stream")), pack);
}

#[test]
fn folders_of_all_kinds() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    // same number for men and women, and again in another pack
    for (dir, tag) in [("Polizei/Herren", 1), ("Polizei/Damen", 2), ("Feuerwehr/male", 3)] {
        write(r, &format!("{dir}/jbib_000_u.ydd"), &ydd("x", tag));
        write(r, &format!("{dir}/jbib_diff_000_a_uni.ytd"), &ytd("a", 64));
    }
    // models and textures in separate folders
    write(r, "mp_f_freemode_01_x/ydd/feet_002_r.ydd", &ydd("x", 4));
    write(r, "mp_f_freemode_01_x/ytd/feet_diff_002_a_whi.ytd", &ytd("a", 64));
    write(r, "mp_f_freemode_01_x/ytd/feet_diff_002_b_whi.ytd", &ytd("b", 128));
    // nothing but folder names
    write(r, "Frauen/Hosen/Blau.ydd", &ydd("x", 5));
    write(r, "Frauen/Hosen/Blau 1.ytd", &ytd("a", 64));
    write(r, "Frauen/Hosen/Blau 2.ytd", &ytd("a", 128));
    // "^" lost, upper case, "_diff_" missing
    write(r, "alles/MP_M_FREEMODE_01_mp_m_top_jbib_jbib_004_U.YDD", &ydd("x", 6));
    write(r, "alles/mp_m_freemode_01_mp_m_top_jbib_jbib_004_a_uni.ytd", &ytd("a", 64));
    // other ped
    write(r, "s_m_y_cop_01^jbib_000_u.ydd", &ydd("x", 7));
    let s = merge::scan_sources(&[r.to_path_buf()], None, &BTreeMap::new()).unwrap();
    assert_eq!(
        short(&s.items),
        ["f feet_002 ab", "f jbib_000 a", "f lowr_000 ab", "m jbib_000 a", "m jbib_000 a", "m jbib_004 a"]
    );
    assert_eq!(s.warnings.len(), 1, "{:?}", s.warnings);
    let mut keys: Vec<_> = s.items.iter().map(|e| &e.key).collect();
    keys.dedup();
    assert_eq!(keys.len(), 6);
}

#[test]
fn copies_colours_and_questions() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    // two packs thrown into one folder, Explorer numbered the second one
    for (mark, tag) in [("", 1), (" (1)", 2)] {
        write(r, &format!("men/lowr_000_u{mark}.ydd"), &ydd("x", tag));
        write(r, &format!("men/lowr_diff_000_a_uni{mark}.ytd"), &ytd("a", 64 * u16::from(tag)));
    }
    // renamed colours, every one is "a" inside
    write(r, "women/q1.ydd", &ydd("accs_diff_003_a_uni", 3));
    for (f, size) in [("q2", 64), ("q3", 128), ("q4", 256)] {
        write(r, &format!("women/{f}.ytd"), &ytd("accs_diff_003_a_uni", size));
    }
    // not possible to know: male or female; which of two textures
    write(r, "x/k1.ydd", &ydd("teef_diff_000_a_uni", 4));
    write(r, "x/k2.ytd", &ytd("teef_diff_000_a_uni", 64));
    write(r, "women/y/a1.ydd", &ydd("feet_diff_000_a_uni", 5));
    write(r, "women/y/a2.ydd", &ydd("feet_diff_000_a_uni", 6));
    write(r, "women/y/a3.ytd", &ytd("feet_diff_000_a_uni", 64));
    let src = [r.to_path_buf()];
    let items = scan(&src);
    assert_eq!(
        short(&items),
        ["? teef_000 a!", "f accs_003 abc", "f feet_000 !", "f feet_000 a!", "m lowr_000 a", "m lowr_000 a"]
    );
    let open = items.iter().find(|e| e.needs_gender).unwrap();
    let answer = BTreeMap::from([(open.model.clone(), Gender::Female)]);
    let items = merge::scan_sources(&src, None, &answer).unwrap().items;
    assert!(short(&items).contains(&"f teef_000 a".to_string()));
}

#[test]
fn archives_in_archives() {
    use std::io::Write;
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    let zip = |entries: &[(&str, &[u8])]| {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (n, d) in entries {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(d).unwrap();
        }
        z.finish().unwrap().into_inner()
    };
    let (m, t) = (ydd("x", 1), ytd("a", 64));
    let inner = zip(&[("jbib_000_u.ydd", &m), ("jbib_diff_000_a_uni.ytd", &t), ("setup.exe", b"MZ")]);
    write(r, "drop/Damen.zip", &zip(&[("Pack/Jacken.ZIP", &inner), ("readme.txt", b"hi")]));
    // 7z made by the same system tool that reads it
    write(r, "raw/male/hand_001_u.ydd", &ydd("x", 2));
    write(r, "raw/male/hand_diff_001_a_uni.ytd", &t);
    let tar = if cfg!(windows) { r"C:\Windows\System32\tar.exe" } else { "/usr/bin/tar" };
    let ok = std::process::Command::new(tar)
        .args(["--format", "7zip", "-cf"])
        .arg(r.join("drop/bags.7z"))
        .arg("-C")
        .arg(r.join("raw"))
        .arg("male")
        .status()
        .unwrap();
    assert!(ok.success());
    let mut rpf = rage_rpf::RpfBuilder::new(rage_rpf::RpfEncryption::Open);
    rpf.add_file("x64/mp_m_freemode_01_dlc/task_000_u.ydd", ydd("x", 3));
    rpf.add_file("x64/mp_m_freemode_01_dlc/task_diff_000_a_uni.ytd", t.clone());
    write(r, "drop/dlc.rpf", &rpf.build(None).unwrap());
    write(r, "drop/kaputt.rar", b"no archive");

    let e = expand(&[r.join("drop")], &r.join("staging")).unwrap();
    assert_eq!(e.warnings.len(), 1, "{:?}", e.warnings);
    let sources: Vec<PathBuf> = e.sources.iter().map(PathBuf::from).collect();
    assert_eq!(short(&scan(&sources)), ["f jbib_000 a", "m hand_001 a", "m task_000 a"]);
    let exe = walkdir::WalkDir::new(r.join("staging")).into_iter().flatten().any(|f| f.path().extension().is_some_and(|x| x == "exe"));
    assert!(!exe, "Only clothing files are unpacked.");
}
