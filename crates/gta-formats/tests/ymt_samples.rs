//! Roundtrip tests against real YMT files that are NOT part of the repository.
//! Set `YMT_SAMPLES` to a folder with binary ped YMTs to run them:
//!   $env:YMT_SAMPLES="C:\path\to\ymts"; cargo test -p gta-formats --test ymt_samples -- --nocapture

use gta_formats::meta::Meta;
use gta_formats::ymt::PedVariationInfo;

fn samples() -> Vec<std::path::PathBuf> {
    let Ok(dir) = std::env::var("YMT_SAMPLES") else {
        eprintln!("YMT_SAMPLES not set – skipping");
        return Vec::new();
    };
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().map(|e| e == "ymt").unwrap_or(false))
        .collect()
}

#[test]
fn roundtrip_blocks_identical() {
    for p in samples() {
        let bytes = std::fs::read(&p).unwrap();
        let Ok(orig) = Meta::parse(&bytes) else {
            eprintln!("{}: not a binary meta, skipped", p.display());
            continue;
        };
        let info = PedVariationInfo::parse(&bytes).unwrap();
        let written = info.to_bytes().unwrap();
        let again = Meta::parse(&written).unwrap();
        assert_eq!(orig.blocks.len(), again.blocks.len(), "{}", p.display());
        for (a, b) in orig.blocks.iter().zip(&again.blocks) {
            assert_eq!(a.struct_hash, b.struct_hash);
            assert!(
                a.data == b.data,
                "{}: block 0x{:08X} differs",
                p.display(),
                a.struct_hash
            );
        }
        assert_eq!(orig.name, again.name);
        assert_eq!(
            info.dlc_name_hash(),
            gta_formats::meta::joaat(&orig.name),
            "dlcName hash"
        );
        let info2 = PedVariationInfo::parse(&written).unwrap();
        assert_eq!(info.summary(), info2.summary());
        eprintln!(
            "{}: {} blocks identical, {:?}",
            p.display(),
            orig.blocks.len(),
            info.summary().components
        );
    }
}

#[test]
fn xml_roundtrip_identical() {
    for p in samples() {
        let y = match PedVariationInfo::parse(&std::fs::read(&p).unwrap()) {
            Ok(y) => y,
            Err(e) => {
                eprintln!("{}: skipped, {e}", p.display());
                continue;
            }
        };
        let mut again = PedVariationInfo::parse(y.to_xml().as_bytes()).unwrap();
        assert_eq!(again.values(), y.values(), "{}", p.display());
        assert!(again.to_xml() == y.to_xml(), "{}", p.display());
        if y.xml {
            continue;
        }
        again.xml = false;
        let blocks = |y: &PedVariationInfo| Meta::parse(&y.to_bytes().unwrap()).unwrap().blocks;
        let (a, b) = (blocks(&y), blocks(&again));
        assert_eq!(a.len(), b.len(), "{}", p.display());
        for (a, b) in a.iter().zip(&b) {
            assert_eq!(a.struct_hash, b.struct_hash);
            assert!(a.data == b.data, "{}: 0x{:08X}", p.display(), a.struct_hash);
        }
    }
}

#[test]
fn append_drawable_and_prop() {
    for p in samples() {
        let bytes = std::fs::read(&p).unwrap();
        let Ok(mut info) = PedVariationInfo::parse(&bytes) else {
            continue;
        };
        let before = info.drawable_count(11);
        let total_before: usize = info.comp_infos.len();
        let idx = info.add_drawable(11, &[0, 0, 1], 1, false).unwrap();
        assert_eq!(idx, before);
        let pidx = info.add_prop(0, 2).unwrap();
        let written = info.to_bytes().unwrap();
        let re = PedVariationInfo::parse(&written).unwrap();
        assert_eq!(re.drawable_count(11), before + 1);
        assert_eq!(re.drawable(11, idx).unwrap().textures.len(), 3);
        assert_eq!(re.drawable(11, idx).unwrap().textures[2][0], 1, "race id");
        assert_eq!(re.comp_infos.len(), total_before + 1);
        assert_eq!(re.prop_count(0), pidx + 1);
        // compInfos stay sorted by (component, drawable)
        let keys: Vec<(u8, u8)> = re.comp_infos.iter().map(|c| (c[44], c[45])).collect();
        let mut sorted = keys.clone();
        sorted.sort();
        assert_eq!(keys, sorted);
        // existing drawables unchanged
        for d in 0..before {
            assert_eq!(re.drawable(11, d), info.drawable(11, d));
        }
    }
}

#[test]
fn append_textures_to_existing() {
    for p in samples() {
        let bytes = std::fs::read(&p).unwrap();
        let Ok(mut info) = PedVariationInfo::parse(&bytes) else {
            continue;
        };
        let orig = info.clone();
        let n = info.drawable(11, 0).unwrap().textures.len();
        assert_eq!(info.add_textures(11, 0, &[0, 1]).unwrap(), n);
        assert!(info.add_textures(11, 0, &[0; 27]).is_err());
        assert!(info.add_textures(11, 9999, &[0]).is_err());
        let prop = info
            .anchors
            .first()
            .filter(|a| !a.props.is_empty())
            .map(|a| a.anchor_id() as u8);
        let prop_before = prop.and_then(|a| info.prop_texture_count(a, 0));
        if let (Some(a), Some(pb)) = (prop, prop_before) {
            if pb < 26 {
                assert_eq!(info.add_prop_textures(a, 0, 1).unwrap(), pb);
            }
        }
        let re = PedVariationInfo::parse(&info.to_bytes().unwrap()).unwrap();
        let d = re.drawable(11, 0).unwrap();
        assert_eq!(d.textures.len(), n + 2);
        assert_eq!(d.textures[n][0], 0);
        assert_eq!(d.textures[n + 1][0], 1);
        assert_eq!(d.textures[n][1], d.textures[n - 1][1]);
        assert_eq!(re.comp_infos, orig.comp_infos);
        for i in 1..orig.drawable_count(11) {
            assert_eq!(re.drawable(11, i), orig.drawable(11, i));
        }
        if let (Some(a), Some(pb)) = (prop, prop_before) {
            if pb < 26 {
                assert_eq!(re.prop_texture_count(a, 0), Some(pb + 1));
                let anchor = re
                    .anchors
                    .iter()
                    .find(|x| x.anchor_id() == a as u32)
                    .unwrap();
                assert_eq!(anchor.props[0] as usize, pb + 1);
            }
        }
    }
}

#[test]
fn schema_matches_real_files() {
    let generated = gta_formats::ymt_schema::ped_variation_prefix();
    for p in samples() {
        let bytes = std::fs::read(&p).unwrap();
        let Ok(m) = Meta::parse(&bytes) else { continue };
        let real = m.prefix();
        assert_eq!(real.len(), generated.len(), "{}", p.display());
        // Header fields written per file (root, blocks ptr, name ptr, block count) and the page count are masked.
        let masked = |b: &[u8]| {
            let mut v = b.to_vec();
            for r in [0x1C..0x20, 0x30..0x40, 0x4C..0x4E, 0x78..0x7A] {
                v[r].fill(0);
            }
            v
        };
        let (a, b) = (masked(real), masked(&generated));
        if let Some(i) = (0..a.len()).find(|&i| a[i] != b[i]) {
            panic!(
                "{}: schema differs at 0x{i:X}: real {:02X?} generated {:02X?}",
                p.display(),
                &a[i..(i + 16).min(a.len())],
                &b[i..(i + 16).min(b.len())]
            );
        }
        let info = PedVariationInfo::parse(&bytes).unwrap();
        eprintln!(
            "root flags {:02X?} propInfo {:02X?}",
            &info.root[0..4],
            &info.root[64..72]
        );
    }
}

#[test]
fn num_avail_props_is_prop_count() {
    for p in samples() {
        let bytes = std::fs::read(&p).unwrap();
        let Ok(mut info) = PedVariationInfo::parse(&bytes) else {
            continue;
        };
        assert_eq!(info.root[64] as usize, info.prop_metas.len());
        info.add_prop(1, 2).unwrap();
        let re = PedVariationInfo::parse(&info.to_bytes().unwrap()).unwrap();
        assert_eq!(re.root[64] as usize, re.prop_metas.len());
    }
}

/// Rebuild each real file from an empty YMT and compare everything except
/// per-drawable CComponentInfo payload (audio/expression data copied from a template).
#[test]
fn rebuild_from_scratch_matches() {
    for p in samples() {
        let bytes = std::fs::read(&p).unwrap();
        let Ok(orig) = PedVariationInfo::parse(&bytes) else {
            continue;
        };
        let mut y = PedVariationInfo::new_empty(orig.dlc_name()).unwrap();
        for (cid, n, _) in orig.summary().components {
            for i in 0..n {
                let d = orig.drawable(cid, i).unwrap();
                let ids: Vec<u8> = d.textures.iter().map(|t| t[0]).collect();
                assert_eq!(
                    y.add_drawable(cid, &ids, d.prop_mask(), d.owns_cloth())
                        .unwrap(),
                    i
                );
            }
        }
        for a in &orig.anchors {
            for &tex in &a.props {
                y.add_prop(a.anchor_id() as u8, tex as usize).unwrap();
            }
        }
        let re = PedVariationInfo::parse(&y.to_bytes().unwrap()).unwrap();
        assert_eq!(re.avail_comp, orig.avail_comp, "availComp");
        assert_eq!(re.root[..4], orig.root[..4], "flags");
        assert_eq!(re.root[64], orig.root[64], "numAvailProps");
        assert_eq!(re.dlc_name_hash(), orig.dlc_name_hash());
        for (a, b) in re.components.iter().zip(&orig.components) {
            assert_eq!(a.raw[0], b.raw[0], "numAvailTex");
            assert_eq!(a.drawables, b.drawables);
        }
        assert_eq!(re.comp_infos, orig.comp_infos, "compInfos");
        assert_eq!(re.anchors, orig.anchors);
        assert_eq!(re.prop_metas.len(), orig.prop_metas.len());
        for (a, b) in re.prop_metas.iter().zip(&orig.prop_metas) {
            assert_eq!(a.textures, b.textures, "prop textures");
            assert_eq!(a.raw[..24], b.raw[..24]);
            assert_eq!(a.raw[40..], b.raw[40..]);
            assert_eq!((a.anchor(), a.prop_id()), (b.anchor(), b.prop_id()));
        }
        // How much of CComponentInfo / CPedPropMetaData differs from real data?
        let ci_diff = re
            .comp_infos
            .iter()
            .zip(&orig.comp_infos)
            .filter(|(a, b)| a != b)
            .count();
        let pm_diff = re
            .prop_metas
            .iter()
            .zip(&orig.prop_metas)
            .filter(|(a, b)| a.raw != b.raw)
            .count();
        eprintln!(
            "{}: rebuilt; compInfo differs {ci_diff}/{}, propMeta raw differs {pm_diff}",
            p.display(),
            re.comp_infos.len()
        );
        if let Some((a, b)) = re
            .comp_infos
            .iter()
            .zip(&orig.comp_infos)
            .find(|(a, b)| a != b)
        {
            eprintln!("  built {:02X?}\n  real  {:02X?}", a, b);
        }
        if let Some((a, b)) = re
            .prop_metas
            .iter()
            .zip(&orig.prop_metas)
            .find(|(a, b)| a.raw != b.raw)
        {
            eprintln!("  built {:02X?}\n  real  {:02X?}", a.raw, b.raw);
        }
    }
}
