//! Tells the engine how it is optimized, which the player's profiler overlay shows.
//! `cfg!(debug_assertions)` does not tell, as `.cargo/config.toml` turns it off in every
//! build.

fn main() {
    let level = std::env::var("OPT_LEVEL").unwrap_or_default();
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-env=CALYX_OPT_LEVEL={level}");
}
