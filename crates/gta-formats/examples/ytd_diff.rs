//! Diagnose differences between real YTDs and their rewrite.
use gta_formats::rsc7::Resource;
use gta_formats::ytd_write::Dictionary;
use std::collections::BTreeMap;
fn collect(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(&p, out)
        } else if p.extension().is_some_and(|x| x == "ytd") {
            out.push(p)
        }
    }
}
fn main() {
    let mut files = Vec::new();
    collect(
        std::path::Path::new(&std::env::args().nth(1).unwrap()),
        &mut files,
    );
    let mut cats: BTreeMap<String, usize> = BTreeMap::new();
    let mut shown = 0;
    for f in files.iter().take(
        std::env::args()
            .nth(2)
            .map(|s| s.parse().unwrap())
            .unwrap_or(usize::MAX),
    ) {
        let orig = std::fs::read(f).unwrap();
        let d = Dictionary::read(&orig).unwrap();
        let out = d.write().unwrap();
        let (a, b) = (
            Resource::from_bytes(&orig).unwrap(),
            Resource::from_bytes(&out).unwrap(),
        );
        if a.graphics == b.graphics {
            continue;
        }
        let used: usize = d.textures.iter().map(|t| t.data.len()).sum();
        let first = a.graphics.iter().zip(&b.graphics).position(|(x, y)| x != y);
        let tail_nonzero = a
            .graphics
            .iter()
            .skip(used.min(a.graphics.len()))
            .any(|&x| x != 0);
        let cat = format!(
            "len {} vs {}, first diff {:?} (< used {}), orig tail nonzero {}",
            if a.graphics.len() > b.graphics.len() {
                "orig bigger"
            } else if a.graphics.len() < b.graphics.len() {
                "orig smaller"
            } else {
                "same"
            },
            "",
            first.map(|p| if p < used { "inside" } else { "after" }),
            used,
            tail_nonzero
        );
        let key = cat.split(" (<").next().unwrap().to_string() + &format!(" tail {tail_nonzero}");
        *cats.entry(key).or_default() += 1;
        if shown < 6 {
            shown += 1;
            println!(
                "{}: orig gfx {:#x} ours {:#x} used {:#x} first diff {:?} n={}",
                f.file_name().unwrap().to_string_lossy(),
                a.graphics.len(),
                b.graphics.len(),
                used,
                first.map(|x| format!("{x:#x}")),
                d.textures.len()
            );
            for t in &d.textures {
                println!(
                    "   {} {}x{} {:?} lv{} {:#x}",
                    t.name,
                    t.width,
                    t.height,
                    t.format,
                    t.levels,
                    t.data.len()
                );
            }
        }
    }
    for (k, v) in cats {
        println!("{v:5} {k}");
    }
}
