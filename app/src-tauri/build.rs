fn main() {
    // The update source is compiled in (see src/updater.rs).
    println!("cargo:rerun-if-env-changed=STAR_UPDATE_REPO");
    println!("cargo:rerun-if-env-changed=STAR_UPDATE_ENDPOINT");
    // wry links Network.framework, which only exists since macOS 10.14, for
    // proxy settings this app never uses. A weak link lets 10.13 start anyway.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg=-Wl,-weak_framework,Network");
    }
    tauri_build::build()
}
