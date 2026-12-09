fn main() {
    // The update source is compiled in (see src/updater.rs).
    println!("cargo:rerun-if-env-changed=STAR_UPDATE_REPO");
    println!("cargo:rerun-if-env-changed=STAR_UPDATE_ENDPOINT");
    tauri_build::build()
}
