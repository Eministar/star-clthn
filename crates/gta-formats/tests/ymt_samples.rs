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
            assert!(a.data == b.data, "{}: block 0x{:08X} differs", p.display(), a.struct_hash);
        }
        assert_eq!(orig.name, again.name);
        assert_eq!(info.dlc_name_hash(), gta_formats::meta::joaat(&orig.name), "dlcName hash");
        let info2 = PedVariationInfo::parse(&written).unwrap();
        assert_eq!(info.summary(), info2.summary());
        eprintln!("{}: {} blocks identical, {:?}", p.display(), orig.blocks.len(), info.summary().components);
    }
}

#[test]
fn append_drawable_and_prop() {
    for p in samples() {
        let bytes = std::fs::read(&p).unwrap();
        let Ok(mut info) = PedVariationInfo::parse(&bytes) else { continue };
        let before = info.drawable_count(11);
        let total_before: usize = info.comp_infos.len();
        let idx = info.add_drawable(11, 3, 1, false).unwrap();
        assert_eq!(idx, before);
        let pidx = info.add_prop(0, 2).unwrap();
        let written = info.to_bytes().unwrap();
        let re = PedVariationInfo::parse(&written).unwrap();
        assert_eq!(re.drawable_count(11), before + 1);
        assert_eq!(re.drawable(11, idx).unwrap().textures.len(), 3);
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
