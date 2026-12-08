//! Rewrite real `.ytd` files and compare with the originals.
//! Run with `YTD_SAMPLES=<folder with .ytd files> cargo test -p gta-formats --test ytd_samples -- --nocapture`.
//! Skipped when the variable is not set (game/community files are not part of the repository).

use gta_formats::rsc7::Resource;
use gta_formats::ytd_write::{Dictionary, DICT_LEN, TEXTURE_LEN};
use std::path::{Path, PathBuf};

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(&p, out);
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ytd")) {
            out.push(p);
        }
    }
}

fn u64_at(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}

#[test]
fn rewrite_real_ytds() {
    let Ok(dir) = std::env::var("YTD_SAMPLES") else {
        eprintln!("YTD_SAMPLES not set – skipped");
        return;
    };
    let mut files = Vec::new();
    collect(Path::new(&dir), &mut files);
    assert!(!files.is_empty(), "no .ytd in {dir}");
    let (mut sys_identical, mut gfx_identical, mut flags_identical) = (0, 0, 0);
    for f in &files {
        let orig = std::fs::read(f).unwrap();
        let d = Dictionary::read(&orig).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        let out = d.write().unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        let (a, b) = (
            Resource::from_bytes(&orig).unwrap(),
            Resource::from_bytes(&out).unwrap(),
        );
        // the rewritten file reads back to the same textures (names, sizes, formats, pixels, headers)
        let back = Dictionary::read(&out).unwrap();
        let mut x = d.textures.clone();
        let mut y = back.textures.clone();
        x.sort_by(|p, q| p.name.cmp(&q.name));
        y.sort_by(|p, q| p.name.cmp(&q.name));
        for (p, q) in x.iter().zip(&y) {
            assert_eq!(p.data, q.data, "{}", f.display());
            let mut pr = p.raw;
            let mut qr = q.raw;
            for r in [&mut pr, &mut qr] {
                r[0x28..0x30].fill(0);
                r[0x70..0x78].fill(0);
            }
            assert_eq!(pr, qr, "{}: texture header", f.display());
        }
        assert_eq!(x.len(), y.len());
        // pixel data sits at the same offsets as in the original
        let pa = gta_formats::ytd::parse(&orig).unwrap();
        let pb = gta_formats::ytd::parse(&out).unwrap();
        for t in &pa.textures {
            let u = pb.textures.iter().find(|u| u.name == t.name).unwrap();
            assert_eq!(
                (t.data_offset, t.stride),
                (u.data_offset, u.stride),
                "{}: {}",
                f.display(),
                t.name
            );
        }
        // same page sizes; pixel data identical; anything after it is unused (we write zeros)
        assert_eq!(
            a.graphics.len(),
            b.graphics.len(),
            "{}: graphics page",
            f.display()
        );
        assert_eq!(
            a.system.len(),
            b.system.len(),
            "{}: system page",
            f.display()
        );
        let used: usize = d
            .textures
            .iter()
            .map(|t| t.data.len().div_ceil(16) * 16)
            .sum();
        let used = used.min(b.graphics.len());
        assert!(b.graphics[used..].iter().all(|&x| x == 0));
        if a.graphics == b.graphics {
            gfx_identical += 1;
        }
        if (a.header.system_flags, a.header.graphics_flags)
            == (b.header.system_flags, b.header.graphics_flags)
        {
            flags_identical += 1;
        }
        // system segment: identical when the original used the same block order
        if a.system == b.system {
            sys_identical += 1;
        } else if u64_at(&a.system, 8) == gta_formats::rsc7::SYSTEM_BASE + DICT_LEN as u64 {
            // same writer family: dictionary and texture structs must be at the same places
            let t0 = (u64_at(&a.system, u64_at(&a.system, 0x30) as usize - 0x5000_0000)
                - 0x5000_0000) as usize;
            assert_eq!(t0, 0x1060, "{}", f.display());
            assert_eq!(
                &a.system[0x40..0x1060],
                &b.system[0x40..0x1060],
                "{}: page info",
                f.display()
            );
            let _ = TEXTURE_LEN;
        }
    }
    let n = files.len();
    println!("{n} files: graphics identical {gfx_identical}, page flags identical {flags_identical}, system identical {sys_identical}");
    assert!(
        sys_identical * 2 > n,
        "system layout drifted from the reference writer"
    );
}
