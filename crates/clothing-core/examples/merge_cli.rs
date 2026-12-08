//! `cargo run -p clothing-core --example merge_cli -- <source> <target> [--execute <backup_root>] [--undo <backup_dir>]`
use clothing_core::jobs::JobCtx;
use clothing_core::merge;
use std::path::Path;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.first().map(|s| s == "--undo").unwrap_or(false) {
        println!("removed {:?}", merge::undo_merge(Path::new(&a[1])));
        return;
    }
    let plan = merge::plan_merge(Path::new(&a[0]), Path::new(&a[1])).expect("plan");
    for t in &plan.targets {
        println!("target {:?} {} -> {}", t.gender, t.collection, t.component_dir);
    }
    for it in &plan.items {
        println!("{:?} {} {} -> {} ({} tex, mask {}, cloth {})", it.gender, it.slot_code, it.source_drawable, it.new_drawable, it.textures, it.prop_mask, it.owns_cloth);
        for f in &it.files {
            println!("   {} -> {}", Path::new(&f.from).file_name().unwrap().to_string_lossy(), f.to);
        }
    }
    println!("warnings: {:#?}\nerrors: {:#?}", plan.warnings, plan.errors);
    if a.get(2).map(|s| s == "--execute").unwrap_or(false) {
        let r = merge::execute_merge(&plan, Path::new(&a[3]), &JobCtx::detached());
        println!("{r:#?}");
    }
}
