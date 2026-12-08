//! Auto-fix: plan per level, execute with backup, undo.

use clothing_core::fixes::{self, FixLevel, TextureChange};
use clothing_core::import;
use clothing_core::jobs::JobCtx;
use clothing_core::project::Project;
use clothing_core::validate::{self, ValidationOptions};
use gta_formats::ytd_write::Dictionary;
use gta_formats::TextureFormat;
use std::fs;
use std::path::Path;
use texture_tools::EncodeOptions;

fn ytd(w: u32, h: u32, format: TextureFormat, mipmaps: bool) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(w, h, |x, y| {
        image::Rgba([(x % 256) as u8, (y % 256) as u8, 90, 255])
    });
    let opts = EncodeOptions {
        format: Some(format),
        mipmaps,
        power_of_two: false,
        max_edge: Some(8192),
        ..Default::default()
    };
    let (t, _) = texture_tools::encode(&img, "tex", &opts).unwrap();
    Dictionary {
        textures: vec![t],
        ..Default::default()
    }
    .write()
    .unwrap()
}

fn write(p: &Path, data: &[u8]) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, data).unwrap();
}

struct Fx {
    _tmp: tempfile::TempDir,
    stream: std::path::PathBuf,
    root: std::path::PathBuf,
    proj: Project,
    backups: std::path::PathBuf,
}

const P: &str = "mp_m_freemode_01_fx";

fn fixture() -> Fx {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("pack");
    let s = root.join("stream");
    write(
        &root.join("fxmanifest.lua"),
        b"fx_version 'cerulean'\ngame 'gta5'\n",
    );
    // a: no mips (safe), b: uncompressed 256 (standard), c: NPOT + no mips, d: oversized
    write(
        &s.join(format!("{P}^jbib_diff_000_a_uni.ytd")),
        &ytd(128, 128, TextureFormat::Dxt1, false),
    );
    write(
        &s.join(format!("{P}^jbib_diff_000_b_uni.ytd")),
        &ytd(256, 256, TextureFormat::A8R8G8B8, true),
    );
    write(
        &s.join(format!("{P}^jbib_diff_000_c_uni.ytd")),
        &ytd(200, 120, TextureFormat::Dxt5, false),
    );
    write(
        &s.join(format!("{P}^jbib_diff_000_d_uni.ytd")),
        &ytd(1024, 1024, TextureFormat::Dxt1, true),
    );
    // non canonical name
    write(
        &s.join(format!("{P}^jbib_diff_1_a_uni.ytd")),
        &ytd(64, 64, TextureFormat::Dxt1, true),
    );
    let proj = Project::create(&tmp.path().join("projects"), "Fix").unwrap();
    let ctx = JobCtx::detached();
    import::import_paths(&proj, std::slice::from_ref(&root), 2, &ctx).unwrap();
    validate::validate_project(
        &proj,
        &ValidationOptions {
            max_texture_size: 512,
        },
        &ctx,
    )
    .unwrap();
    Fx {
        stream: s,
        root,
        backups: tmp.path().join("backups"),
        proj,
        _tmp: tmp,
    }
}

fn codes(proj: &Project) -> Vec<String> {
    let c = proj.conn().unwrap();
    let mut st = c.prepare("SELECT code FROM issues ORDER BY code").unwrap();
    st.query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect()
}

#[test]
fn levels_select_different_fixes() {
    let fx = fixture();
    let c = fx.proj.conn().unwrap();
    let safe = fixes::plan_fixes(&c, FixLevel::Safe, 512).unwrap();
    assert_eq!(safe.lossy_count, 0, "{safe:#?}");
    assert_eq!(safe.rename_count, 0);
    // a only; c also needs NPOT which is Standard -> mips alone are fine at Safe
    let names: Vec<&str> = safe.actions.iter().map(|a| a.file_name.as_str()).collect();
    assert!(names.iter().any(|n| n.contains("_a_uni")), "{names:?}");
    assert!(safe
        .actions
        .iter()
        .flat_map(|a| &a.textures)
        .all(|t| t.change == TextureChange::AddMipmaps));

    let std_ = fixes::plan_fixes(&c, FixLevel::Standard, 512).unwrap();
    assert_eq!(std_.rename_count, 1, "{std_:#?}");
    let b = std_
        .actions
        .iter()
        .find(|a| a.file_name.contains("_b_uni"))
        .unwrap();
    assert!(matches!(
        b.textures[0].change,
        TextureChange::Reencode {
            format: TextureFormat::Bc7,
            ..
        }
    ));
    assert!(
        !std_.actions.iter().any(|a| a.file_name.contains("_d_uni")),
        "oversized only at Maximum"
    );

    let max = fixes::plan_fixes(&c, FixLevel::Maximum, 512).unwrap();
    let d = max
        .actions
        .iter()
        .find(|a| a.file_name.contains("_d_uni"))
        .unwrap();
    assert!(
        d.textures[0].result.starts_with("512×512"),
        "{:?}",
        d.textures[0]
    );
}

#[test]
fn execute_reimport_and_undo() {
    let fx = fixture();
    let before: Vec<(String, Vec<u8>)> = fs::read_dir(&fx.stream)
        .unwrap()
        .map(|e| e.unwrap().path())
        .map(|p| {
            (
                p.file_name().unwrap().to_string_lossy().to_string(),
                fs::read(&p).unwrap(),
            )
        })
        .collect();
    let plan = fixes::plan_fixes(&fx.proj.conn().unwrap(), FixLevel::Maximum, 512).unwrap();
    let ctx = JobCtx::detached();
    let r = fixes::execute_fixes(&plan, &fx.backups, &ctx).unwrap();
    assert!(r.failed.is_empty(), "{:?}", r.failed);
    assert_eq!(r.files.len(), plan.actions.len());
    assert!(fx
        .stream
        .join(format!("{P}^jbib_diff_001_a_uni.ytd"))
        .exists());

    // level 0 of the safe fix unchanged
    let a = Dictionary::read(
        &fs::read(fx.stream.join(format!("{P}^jbib_diff_000_a_uni.ytd"))).unwrap(),
    )
    .unwrap();
    let a0 =
        Dictionary::read(&before.iter().find(|(n, _)| n.contains("_a_uni")).unwrap().1).unwrap();
    assert!(a.textures[0].levels > 1);
    assert_eq!(
        &a.textures[0].data[a.textures[0].level_range(0).unwrap()],
        &a0.textures[0].data[..]
    );

    import::import_paths(&fx.proj, std::slice::from_ref(&fx.root), 2, &ctx).unwrap();
    validate::validate_project(
        &fx.proj,
        &ValidationOptions {
            max_texture_size: 512,
        },
        &ctx,
    )
    .unwrap();
    let left = codes(&fx.proj);
    for c in [
        "MISSING_MIPMAPS",
        "UNCOMPRESSED_TEXTURE",
        "NPOT_TEXTURE",
        "OVERSIZED_TEXTURE",
        "NON_CANONICAL_NAME",
    ] {
        assert!(!left.iter().any(|x| x == c), "{c} still present: {left:?}");
    }

    // a stale plan is refused per file
    let again = fixes::execute_fixes(&plan, &fx.backups, &ctx).unwrap();
    assert!(again.files.is_empty() && !again.failed.is_empty());

    assert_eq!(fixes::fix_history(&fx.backups).len(), 1);
    let u = fixes::undo_fixes(
        Path::new(r.backup_dir.as_ref().unwrap()),
        &[fx.root.display().to_string()],
    )
    .unwrap();
    assert_eq!(u.restored, r.files.len());
    assert!(u.skipped.is_empty());
    for (name, data) in &before {
        assert_eq!(&fs::read(fx.stream.join(name)).unwrap(), data, "{name}");
    }
    assert!(!fx
        .stream
        .join(format!("{P}^jbib_diff_001_a_uni.ytd"))
        .exists());
    assert!(fixes::fix_history(&fx.backups).is_empty());
}

#[test]
fn undo_leaves_later_changes_alone() {
    let fx = fixture();
    let plan = fixes::plan_fixes(&fx.proj.conn().unwrap(), FixLevel::Safe, 512).unwrap();
    let r = fixes::execute_fixes(&plan, &fx.backups, &JobCtx::detached()).unwrap();
    let f = &r.files[0];
    fs::write(&f.path, b"changed later").unwrap();
    let u = fixes::undo_fixes(Path::new(r.backup_dir.as_ref().unwrap()), &[]).unwrap();
    assert_eq!(u.skipped, vec![f.path.clone()]);
    assert_eq!(fs::read(&f.path).unwrap(), b"changed later");
}
