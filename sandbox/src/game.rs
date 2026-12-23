// The engine's player opens a console when there should be one.
#![windows_subsystem = "windows"]

fn main() -> eframe::Result<()> {
    calyx_engine::runtime::run_player(env!("CARGO_MANIFEST_DIR"), sandbox::plugin_main)
}
