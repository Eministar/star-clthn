//! Variant management on a synthetic pack: reorder, delete, duplicate, add, undo.

use clothing_core::jobs::JobCtx;
use clothing_core::shopmeta::{self, ShopItem};
use clothing_core::txn;
use clothing_core::variants::{self, IndexChange, VariantRequest, VariantSource, VariantTarget};
use gta_formats::naming::{Gender, SlotKind};
use gta_formats::ymt::PedVariationInfo;
use gta_formats::ytd::synthetic::{build, Spec};
use gta_formats::TextureFormat;
use std::fs;
use std::path::{Path, PathBuf};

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

struct Fx {
    _tmp: tempfile::TempDir,
    pack: PathBuf,
    ymt: PathBuf,
    dir: PathBuf,
    pdir: PathBuf,
    shop: PathBuf,
    backups: PathBuf,
    extra: PathBuf,
}

const P: &str = "mp_m_freemode_01_mp_m_tgt";

fn fixture() -> Fx {
    let tmp = tempfile::tempdir().unwrap();
    let pack = tmp.path().join("pack");
    write(
        &pack.join("fxmanifest.lua"),
        b"fx_version 'cerulean'\ngame 'gta5'\n",
    );
    let mut m = PedVariationInfo::new_empty("mp_m_tgt").unwrap();
    m.add_drawable(11, &[0, 1, 0], 1, false).unwrap(); // a uni, b whi, c uni
    m.add_prop(0, 2).unwrap();
    let ymt = pack.join(format!("stream/{P}.ymt"));
    write(&ymt, &m.to_bytes().unwrap());
    let dir = pack.join(format!("stream/{P}"));
    write(&dir.join(format!("{P}^jbib_000_u.ydd")), b"model");
    for n in ["a_uni", "b_whi", "c_uni"] {
        write(&dir.join(format!("{P}^jbib_diff_000_{n}.ytd")), &ytd(n));
    }
    let pdir = pack.join("stream/mp_m_freemode_01_p_mp_m_tgt");
    for n in ["a", "b"] {
        write(
            &pdir.join(format!(
                "mp_m_freemode_01_p_mp_m_tgt^p_head_diff_000_{n}.ytd"
            )),
            &ytd(&format!("p{n}")),
        );
    }
    let items: Vec<ShopItem> = (0..3)
        .map(|t| ShopItem {
            kind: SlotKind::Component,
            slot_index: 11,
            local_index: 0,
            texture: t,
        })
        .chain((0..2).map(|t| ShopItem {
            kind: SlotKind::Prop,
            slot_index: 0,
            local_index: 0,
            texture: t,
        }))
        .collect();
    let shop = pack.join("mp_m_freemode_01_mp_m_tgt_shop.meta");
    write(
        &shop,
        shopmeta::generate(Gender::Male, "mp_m_tgt", &items).as_bytes(),
    );
    let extra = tmp.path().join("incoming/new_texture.ytd");
    write(&extra, &ytd("new"));
    Fx {
        pack,
        ymt,
        dir,
        pdir,
        shop,
        backups: tmp.path().join("bk"),
        extra,
        _tmp: tmp,
    }
}

fn target(fx: &Fx, kind: SlotKind, slot: u8) -> VariantTarget {
    VariantTarget {
        ymt_path: fx.ymt.display().to_string(),
        kind,
        slot_index: slot,
        drawable: 0,
    }
}
fn ex(c: char) -> VariantSource {
    VariantSource::Existing { letter: c }
}

#[test]
fn info_lists_variants() {
    let fx = fixture();
    let i = variants::variant_info(&target(&fx, SlotKind::Component, 11)).unwrap();
    assert!(i.problems.is_empty(), "{:?}", i.problems);
    assert_eq!(i.variants.len(), 3);
    assert_eq!(i.variants[1].race.as_deref(), Some("whi"));
    assert_eq!(i.free, 23);
    assert_eq!(i.variants[0].width, 64);
    assert!(i.shop_meta.is_some());
}

#[test]
fn reorder_delete_duplicate_add_and_undo() {
    let fx = fixture();
    let before = snapshot(&fx.pack);
    let a = fs::read(fx.dir.join(format!("{P}^jbib_diff_000_a_uni.ytd"))).unwrap();
    let c = fs::read(fx.dir.join(format!("{P}^jbib_diff_000_c_uni.ytd"))).unwrap();
    let req = VariantRequest {
        target: target(&fx, SlotKind::Component, 11),
        items: vec![
            ex('c'),
            ex('a'),
            VariantSource::File {
                path: fx.extra.display().to_string(),
            },
            ex('a'),
        ],
    };
    let (plan, _) = variants::plan(&req).unwrap();
    assert!(plan.errors.is_empty(), "{:?}", plan.errors);
    assert_eq!(
        plan.index_changes,
        vec![
            IndexChange {
                old: 'a',
                new: Some('b')
            },
            IndexChange {
                old: 'b',
                new: None
            },
            IndexChange {
                old: 'c',
                new: Some('a')
            }
        ]
    );
    assert!(plan.warnings[0].contains("Texturindizes"));
    let r = variants::execute(
        &plan,
        serde_json::json!({}),
        &fx.backups,
        &JobCtx::detached(),
    )
    .unwrap();
    assert_eq!(r.deleted, 1);
    let f = |l: &str| fs::read(fx.dir.join(format!("{P}^jbib_diff_000_{l}.ytd"))).unwrap();
    assert_eq!(f("a_uni"), c);
    assert_eq!(f("b_uni"), a);
    assert_eq!(f("c_uni"), ytd("new"));
    assert_eq!(f("d_uni"), a);
    assert!(!fx.dir.join(format!("{P}^jbib_diff_000_b_whi.ytd")).exists());
    let y = PedVariationInfo::parse(&fs::read(&fx.ymt).unwrap()).unwrap();
    assert_eq!(
        y.drawable(11, 0)
            .unwrap()
            .textures
            .iter()
            .map(|t| t[0])
            .collect::<Vec<_>>(),
        vec![0, 0, 0, 0]
    );
    let shop = fs::read_to_string(&fx.shop).unwrap();
    assert_eq!(shop.matches("PV_COMP_JBIB").count(), 4);
    assert_eq!(shop.matches("<Item>").count(), 6);
    // the edited pack is consistent again
    assert!(
        variants::variant_info(&target(&fx, SlotKind::Component, 11))
            .unwrap()
            .problems
            .is_empty()
    );

    let u = txn::undo(Path::new(&r.backup_dir)).unwrap();
    assert!(u.skipped.is_empty(), "{:?}", u.skipped);
    assert_eq!(snapshot(&fx.pack), before);
}

#[test]
fn prop_swap() {
    let fx = fixture();
    let req = VariantRequest {
        target: target(&fx, SlotKind::Prop, 0),
        items: vec![ex('b'), ex('a')],
    };
    let (plan, _) = variants::plan(&req).unwrap();
    assert!(plan.errors.is_empty(), "{:?}", plan.errors);
    variants::execute(
        &plan,
        serde_json::json!({}),
        &fx.backups,
        &JobCtx::detached(),
    )
    .unwrap();
    let a = fs::read(
        fx.pdir
            .join("mp_m_freemode_01_p_mp_m_tgt^p_head_diff_000_a.ytd"),
    )
    .unwrap();
    assert_eq!(a, ytd("pb"));
    let y = PedVariationInfo::parse(&fs::read(&fx.ymt).unwrap()).unwrap();
    let t = y.prop_textures(0, 0).unwrap();
    assert_eq!((t[0][8], t[1][8]), (0, 1));
}

#[test]
fn rejects_invalid_requests() {
    let fx = fixture();
    let t = target(&fx, SlotKind::Component, 11);
    let errs = |items: Vec<VariantSource>| {
        variants::plan(&VariantRequest {
            target: t.clone(),
            items,
        })
        .unwrap()
        .0
        .errors
    };
    assert!(!errs(vec![]).is_empty());
    assert!(!errs(vec![ex('z')]).is_empty());
    assert!(
        !errs(vec![ex('a'), ex('b'), ex('c')]).is_empty(),
        "no change"
    );
    assert!(!errs((0..27).map(|_| ex('a')).collect()).is_empty());
    assert!(!errs(vec![VariantSource::File {
        path: fx.pack.join("fxmanifest.lua").display().to_string()
    }])
    .is_empty());
    // removing the last only keeps a: allowed, b and c removed
    let (p, _) = variants::plan(&VariantRequest {
        target: t,
        items: vec![ex('a')],
    })
    .unwrap();
    assert!(p.errors.is_empty());
    assert_eq!(p.index_changes.len(), 2);
}

#[test]
fn xml_ymt_stays_xml() {
    let fx = fixture();
    let read = || PedVariationInfo::parse(&fs::read(&fx.ymt).unwrap()).unwrap();
    fs::write(&fx.ymt, read().to_xml()).unwrap();
    let req = VariantRequest {
        target: target(&fx, SlotKind::Component, 11),
        items: vec![ex('b'), ex('a')],
    };
    let (plan, _) = variants::plan(&req).unwrap();
    assert!(plan.errors.is_empty(), "{:?}", plan.errors);
    variants::execute(&plan, serde_json::json!({}), &fx.backups, &JobCtx::detached()).unwrap();
    let y = read();
    assert!(y.xml);
    let races: Vec<u8> = y.drawable(11, 0).unwrap().textures.iter().map(|t| t[0]).collect();
    assert_eq!(races, [1, 0]);
}

#[test]
fn stale_plan_is_refused() {
    let fx = fixture();
    let req = VariantRequest {
        target: target(&fx, SlotKind::Component, 11),
        items: vec![ex('b'), ex('a'), ex('c')],
    };
    let (plan, _) = variants::plan(&req).unwrap();
    fs::write(
        fx.dir.join(format!("{P}^jbib_diff_000_a_uni.ytd")),
        ytd("changed"),
    )
    .unwrap();
    assert!(variants::execute(
        &plan,
        serde_json::json!({}),
        &fx.backups,
        &JobCtx::detached()
    )
    .is_err());
    assert!(fx.dir.join(format!("{P}^jbib_diff_000_b_whi.ytd")).exists());
}

#[test]
fn variant_with_foreign_diffuse_slot_is_blocked() {
    let fx = fixture();
    write(&fx.extra, &ytd("teef_diff_010_a_uni"));
    let req = VariantRequest {
        target: target(&fx, SlotKind::Component, 11),
        items: vec![VariantSource::File {
            path: fx.extra.display().to_string(),
        }],
    };
    let (plan, _) = variants::plan(&req).unwrap();
    assert!(plan
        .errors
        .iter()
        .any(|e| e.contains("teef") && e.contains("jbib")));
}
