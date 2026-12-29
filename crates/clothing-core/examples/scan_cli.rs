//! `scan_cli <folder or archive>...`: what the clothing import recognises (read only).
fn main() {
    let paths: Vec<std::path::PathBuf> = std::env::args().skip(1).map(Into::into).collect();
    let tmp = tempfile::tempdir().unwrap();
    let e = clothing_core::expand::expand(&paths, tmp.path()).unwrap();
    let sources: Vec<_> = e.sources.iter().map(Into::into).collect();
    let s = clothing_core::merge::scan_sources(&sources, None, &Default::default()).unwrap();
    for i in &s.items {
        println!("{} | {} Texturen | {}", i.key, i.textures.len(), i.problem.as_deref().unwrap_or("ok"));
    }
    println!("{} Teile\n{:#?}", s.items.len(), e.warnings.iter().chain(&s.warnings).collect::<Vec<_>>());
}
