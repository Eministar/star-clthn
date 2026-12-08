//! Decode every texture of real YTDs (all levels) and write a few previews.
//! `cargo run --release -p texture-tools --example tex_check -- <folder> <out_dir>`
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
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut files = Vec::new();
    collect(std::path::Path::new(&a[0]), &mut files);
    let out = std::path::Path::new(&a[1]);
    std::fs::create_dir_all(out).unwrap();
    let mut ok: BTreeMap<String, usize> = BTreeMap::new();
    let mut fail = 0;
    let mut previews = 0;
    for f in &files {
        let d = Dictionary::read(&std::fs::read(f).unwrap()).unwrap();
        for t in &d.textures {
            let mut good = true;
            for l in 0..t.levels {
                if let Err(e) = texture_tools::decode(t, l) {
                    println!("{}: {} level {l}: {e}", f.display(), t.name);
                    good = false;
                    fail += 1;
                    break;
                }
            }
            if good {
                let k = t.format.name();
                let c = ok.entry(k.clone()).or_default();
                *c += 1;
                if *c == 1 && previews < 8 {
                    previews += 1;
                    let img = texture_tools::preview(t, 512).unwrap();
                    img.save(out.join(format!("{}.png", k.replace([' ', '(', ')'], "_"))))
                        .unwrap();
                    // DDS roundtrip on real data
                    let dds = texture_tools::to_dds(t).unwrap();
                    let back = texture_tools::from_dds(&dds, &t.name, t.usage()).unwrap();
                    assert_eq!(back.data, t.data);
                }
            }
        }
    }
    println!("decoded: {ok:?}, failed: {fail}");
}
