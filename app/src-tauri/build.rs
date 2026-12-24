fn main() {
    // The update source is compiled in (see src/updater.rs).
    println!("cargo:rerun-if-env-changed=STAR_UPDATE_REPO");
    println!("cargo:rerun-if-env-changed=STAR_UPDATE_ENDPOINT");
    // Weak links let old systems start without frameworks they do not have:
    // Network (10.14+): wry, for proxy settings this app never uses.
    // UniformTypeIdentifiers (11+): filters of the save dialog, see `save_filters`.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg=-Wl,-weak_framework,Network");
        println!("cargo:rustc-link-arg=-Wl,-weak_framework,UniformTypeIdentifiers");
    }
    tauri_build::build()
}
