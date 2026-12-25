//! A window that shows the runtime UI, one page at a time, in one design system
//! (`design.rs`). `pages.rs` says how to add a page.
//!
//! ```text
//! cargo run -p calyx_ui_egui --example ui_playground
//! ```

mod app;
mod arena;
mod combobox;
mod design;
mod fields;
// The engine reads the gamepads. The playground builds the file that does, so that
// it needs no engine.
#[path = "../../../calyx_engine/src/input/gamepad_reader.rs"]
mod gamepad_reader;
mod hierarchy;
mod icons;
mod pages;

use calyx_ui::gamepad::{GamepadButton, GamepadState, GamepadStickAxis};
use eframe::{egui, NativeOptions};
use gamepad_reader::GamepadReader;

use app::Playground;

fn main() -> eframe::Result<()> {
    let options = NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([640.0, 360.0]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };

    eframe::run_native(
        "Calyx UI Playground",
        options,
        Box::new(|cc| {
            Ok(Box::new(Window {
                playground: Playground::new(&cc.egui_ctx),
                gamepads: GamepadReader::new(),
            }))
        }),
    )
}

struct Window {
    playground: Playground,
    gamepads: GamepadReader,
}

impl eframe::App for Window {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.playground.show(ctx, self.gamepads.read());
        ctx.request_repaint();
    }
}
