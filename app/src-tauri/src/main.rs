// Prevents an additional console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
mod high_sierra;

fn main() {
    star_clothing_app_lib::run()
}
