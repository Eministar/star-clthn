//! Live watching: a change in a source folder triggers an incremental re-import.

use clothing_core::settings::AppPaths;
use clothing_core::Engine;
use gta_formats::ytd::synthetic::{build, Spec};
use gta_formats::TextureFormat;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn ytd() -> Vec<u8> {
    build(&[Spec {
        name: "tex",
        width: 64,
        height: 64,
        format: TextureFormat::Dxt1,
        levels: 5,
    }])
}

fn wait_idle(e: &Engine) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while e
        .jobs
        .list()
        .iter()
        .any(|j| j.status == clothing_core::jobs::JobStatus::Running)
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn change_triggers_reimport() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("pack");
    let stream = root.join("stream");
    std::fs::create_dir_all(&stream).unwrap();
    std::fs::write(
        root.join("fxmanifest.lua"),
        "fx_version 'cerulean'\ngame 'gta5'\n",
    )
    .unwrap();
    std::fs::write(
        stream.join("mp_m_freemode_01_w^jbib_diff_000_a_uni.ytd"),
        ytd(),
    )
    .unwrap();

    let e = Arc::new(Engine::new(AppPaths::at(tmp.path().join("data"))));
    e.create_project(Some(tmp.path().join("projects").to_str().unwrap()), "W")
        .unwrap();
    e.start_import(vec![root.display().to_string()]).unwrap();
    wait_idle(&e);
    let files = || e.project_info().unwrap().unwrap().files;
    let n = files();
    assert!(n >= 1);

    // disabled by default
    assert!(!e.refresh_watch().active);
    let mut s = e.settings();
    s.watch_sources = true;
    e.update_settings(s).unwrap();
    let st = e.refresh_watch();
    assert!(st.active && st.folders == 1, "{st:?}");

    std::fs::write(
        stream.join("mp_m_freemode_01_w^jbib_diff_000_b_uni.ytd"),
        ytd(),
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while files() < n + 1 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    wait_idle(&e);
    assert_eq!(files(), n + 1, "new texture picked up by the watcher");

    e.close_project().unwrap();
    assert!(!e.watch_status().active);
}
