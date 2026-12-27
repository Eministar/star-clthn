fn main() {
    // The update source is compiled in (see src/updater.rs).
    println!("cargo:rerun-if-env-changed=STAR_UPDATE_REPO");
    println!("cargo:rerun-if-env-changed=STAR_UPDATE_ENDPOINT");
    println!("cargo:rustc-check-cfg=cfg(legacy_bridge)");
    println!("cargo:rerun-if-changed=legacy/Index.csproj");
    println!("cargo:rerun-if-changed=legacy/Program.cs");
    println!("cargo:rerun-if-env-changed=STAR_DOTNET");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let out = std::env::var_os("OUT_DIR").unwrap();
        let host = std::env::var_os("STAR_DOTNET").unwrap_or_else(|| "dotnet".into());
        let available = std::process::Command::new(&host)
            .arg("--list-sdks")
            .output()
            .is_ok_and(|r| {
                String::from_utf8_lossy(&r.stdout).lines().any(|s| {
                    s.split('.')
                        .next()
                        .and_then(|v| v.parse::<u32>().ok())
                        .is_some_and(|v| v >= 8)
                })
            });
        if available {
            let result = std::process::Command::new(host)
                .args([
                    "build",
                    "legacy/Index.csproj",
                    "--configuration",
                    "Release",
                    "--output",
                ])
                .arg(out)
                .status()
                .unwrap();
            assert!(result.success(), "CodeWalker adapter build failed");
            println!("cargo:rustc-cfg=legacy_bridge");
        } else if std::env::var_os("GITHUB_ACTIONS").is_some() {
            panic!("The Windows build requires .NET SDK 8 or later");
        } else {
            println!("cargo:warning=No .NET SDK. Optional CodeWalker indexing disabled.");
        }
    }
    // Weak links let old systems start without frameworks they do not have:
    // Network (10.14+): wry, for proxy settings this app never uses.
    // UniformTypeIdentifiers (11+): filters of the save dialog, see `save_filters`.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg=-Wl,-weak_framework,Network");
        println!("cargo:rustc-link-arg=-Wl,-weak_framework,UniformTypeIdentifiers");
    }
    tauri_build::build()
}
