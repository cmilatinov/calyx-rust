//! A window that shows the runtime UI, one page at a time. The buttons along
//! the top switch pages; `pages.rs` says how to add one.
//!
//! ```text
//! cargo run -p calyx_ui_egui --example ui_playground
//! ```

// The engine reads the gamepads. The playground builds the file that does, so that
// it needs no engine.
mod editor_theme;
#[path = "../../../calyx_engine/src/input/gamepad_reader.rs"]
mod gamepad_reader;
mod icons;
mod look;
mod pages;

use calyx_ui::gamepad::{GamepadButton, GamepadFrame, GamepadState, GamepadStickAxis};
use calyx_ui::{
    column, row, EdgeInsets, Element, PointerEvents, UiLength, UiPoint, UiRect, UiSize,
};
use calyx_ui_egui::{ui_context_painted_by, UiHost, UiImage};
use eframe::{egui, NativeOptions};

use gamepad_reader::GamepadReader;
use icons::Icons;
use look::{button, Palette};
use pages::{Page, PageView};

const PAGE_BAR_HEIGHT: f32 = 44.0;

fn main() -> eframe::Result<()> {
    let options = NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1120.0, 720.0 + PAGE_BAR_HEIGHT])
            .with_min_inner_size([640.0, 480.0]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };

    eframe::run_native(
        "Calyx UI Playground",
        options,
        Box::new(|cc| Ok(Box::new(PlaygroundApp::new(&cc.egui_ctx)))),
    )
}

struct PlaygroundApp {
    host: UiHost,
    gamepads: GamepadReader,
    gamepad: GamepadFrame,
    icons: Icons,
    pages: Vec<Box<dyn Page>>,
    /// The index in `pages` of the page on screen.
    current: usize,
}

impl PlaygroundApp {
    fn new(ctx: &egui::Context) -> Self {
        Self {
            host: UiHost::default(),
            gamepads: GamepadReader::new(),
            gamepad: GamepadFrame::default(),
            icons: Icons::load(ctx),
            pages: pages::all(),
            current: 0,
        }
    }
}

impl eframe::App for PlaygroundApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let viewport = UiRect::from_min_size(
                    UiPoint::new(rect.min.x, rect.min.y),
                    UiSize::new(rect.width(), rect.height()),
                );

                let theme = self.pages[self.current].theme();
                let hud = ui_context_painted_by(ctx).with_theme(&theme, viewport.size());
                let size = viewport.scaled(1.0 / hud.scale()).size();
                let time = ctx.input(|input| input.time as f32);
                self.gamepad.advance(self.gamepads.read());
                let mut input = UiHost::input(ctx);
                // Gamepads are read whichever window has the keyboard.
                if ctx.input(|input| input.focused) {
                    input.gamepad = self.gamepad;
                }
                self.pages[self.current].prepare(&mut input);
                let (pages, current) = (&self.pages, self.current);
                let frame = self.host.build_frame(&hud, viewport, input, &theme, |ui| {
                    build(pages, current, PageView { size, time, ui })
                });
                UiHost::show_cursor(ctx, frame.cursor);
                let page = &mut self.pages[self.current];
                page.update(&frame);
                if let Some(size) = page.window_size() {
                    let size = egui::vec2(size.width, size.height);
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                }
                if let Some(clicked) =
                    (0..self.pages.len()).find(|&index| frame.clicked(page_button_id(index)))
                {
                    self.current = clicked;
                }

                ui.painter()
                    .rect_filled(rect, 0.0, egui::Color32::from_rgb(9, 11, 14));
                self.host.paint(ui.painter(), rect, &frame, |name| {
                    UiImage::Texture(self.icons.texture(name))
                });
            });

        ctx.request_repaint();
    }
}

/// The page buttons with the current page under them. The view is the whole window.
fn build(pages: &[Box<dyn Page>], current: usize, view: PageView) -> Element {
    let size = view.size;
    let palette = Palette::default();
    let mut bar = row()
        .id("page-bar")
        .tab_stop(false)
        .gap(8.0)
        .padding(EdgeInsets::symmetric(28.0, 6.0))
        .background(palette.panel_alt)
        .width(UiLength::Px(size.width))
        .height(UiLength::Px(PAGE_BAR_HEIGHT));
    for (index, page) in pages.iter().enumerate() {
        let accent = if index == current {
            palette.blue
        } else {
            palette.line
        };
        let button = button(page_button_id(index), page.title(), palette, accent)
            .width(UiLength::Auto)
            .height(UiLength::Px(32.0));
        bar = bar.child(button);
    }

    let page_size = UiSize::new(size.width, (size.height - PAGE_BAR_HEIGHT).max(0.0));
    let page = pages[current].build(PageView {
        size: page_size,
        ..view
    });
    column()
        .id("playground")
        .width(UiLength::Px(size.width))
        .height(UiLength::Px(size.height))
        .pointer_events(PointerEvents::None)
        .children([bar, page])
}

fn page_button_id(index: usize) -> String {
    format!("page-button-{index}")
}
