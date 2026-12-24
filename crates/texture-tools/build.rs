//! The prebuilt ISPC texture kernels of `intel_tex_2` contain C++ objects but
//! the crate does not link the C++ runtime. MSVC pulls it in by itself.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("macos") => println!("cargo:rustc-link-lib=dylib=c++"),
        Ok("linux") => println!("cargo:rustc-link-lib=dylib=stdc++"),
        _ => {}
    }
}
