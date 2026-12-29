//! `cargo run -p clothing-core --example merge_cli -- <source> <target> [--execute <backup_root>]`
//! `... -- --new <source> <new_resource_dir> [--execute <backup_root>]` (new pack)
//! `... -- --undo <backup_dir>`
//! `... -- --testkit <pack> <out_dir>`
//! `... -- --tex <target> <male|female> <slot code> <drawable> <backup_root|-> <file.ytd>...`
use clothing_core::jobs::JobCtx;
use clothing_core::merge;
use std::path::Path;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.first().map(|s| s == "--testkit").unwrap_or(false) {
        println!(
            "{:?}",
            clothing_core::testkit::build_testkit(Path::new(&a[1]), Path::new(&a[2]))
        );
        return;
    }
    if a.first().map(|s| s == "--undo").unwrap_or(false) {
        println!("removed {:?}", merge::undo_merge(Path::new(&a[1])));
        return;
    }
    let (plan, exec_root) = if a[0] == "--tex" {
        let g = if a[2] == "male" {
            gta_formats::naming::Gender::Male
        } else {
            gta_formats::naming::Gender::Female
        };
        let slot = gta_formats::naming::Slot::from_code(&a[3]).expect("slot");
        let files: Vec<std::path::PathBuf> = a[6..].iter().map(Into::into).collect();
        let p = merge::plan_add_textures(
            Path::new(&a[1]),
            g,
            slot.kind,
            slot.index,
            a[4].parse().unwrap(),
            &files,
        )
        .expect("plan");
        (p, (a[5] != "-").then(|| a[5].clone()))
    } else if a[0] == "--new" {
        let req = merge::MergeRequest::Pack {
            sources: vec![a[1].clone()],
            selection: None,
            options: Default::default(),
            new_resource: true,
            genders: Default::default(),
        };
        let p = merge::plan_request(&req, Path::new(&a[2])).expect("plan");
        (
            p,
            (a.get(3).map(|s| s == "--execute").unwrap_or(false)).then(|| a[4].clone()),
        )
    } else {
        let p = merge::plan_merge(Path::new(&a[0]), Path::new(&a[1])).expect("plan");
        (
            p,
            (a.get(2).map(|s| s == "--execute").unwrap_or(false)).then(|| a[3].clone()),
        )
    };
    for t in &plan.targets {
        println!(
            "target {:?} {} -> {}",
            t.gender, t.collection, t.component_dir
        );
    }
    for it in &plan.items {
        println!(
            "{:?} {:?} {} {} -> {} ({} tex from {}, ids {:?}, mask {}, cloth {})",
            it.mode,
            it.gender,
            it.slot_code,
            it.source_drawable,
            it.new_drawable,
            it.textures,
            it.first_texture,
            it.tex_ids,
            it.prop_mask,
            it.owns_cloth
        );
        for f in &it.files {
            println!(
                "   {} -> {}",
                Path::new(&f.from).file_name().unwrap().to_string_lossy(),
                f.to
            );
        }
    }
    for w in &plan.writes {
        println!("write {} {} {}", w.action, w.kind, w.path);
    }
    println!("summary: {:?}", plan.summary);
    println!("warnings: {:#?}\nerrors: {:#?}", plan.warnings, plan.errors);
    if let Some(root) = exec_root {
        let r = merge::execute_merge(&plan, Path::new(&root), &JobCtx::detached());
        println!("{r:#?}");
    }
}
