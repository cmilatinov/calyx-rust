//! A window that shows the runtime UI, one page at a time. The buttons along
//! the top switch pages; `pages.rs` says how to add one.
//!
//! ```text
//! cargo run -p calyx_engine --example ui_playground
//! ```

mod icons;
mod look;
mod pages;

use calyx_engine::ui::{
    column, egui_keyboard_events, render_commands, row, EdgeInsets, EguiUiBackend, Element,
    PointerEvents, UiContext, UiInput, UiLength, UiPoint, UiRect, UiRuntime, UiSize,
};
use eframe::{egui, NativeOptions};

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
    runtime: UiRuntime,
    icons: Icons,
    pages: Vec<Box<dyn Page>>,
    /// The index in `pages` of the page on screen.
    current: usize,
}

impl PlaygroundApp {
    fn new(ctx: &egui::Context) -> Self {
        Self {
            runtime: UiRuntime::default(),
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
                let hud = UiContext::painted_by(ctx).with_theme(&theme, viewport.size());
                let size = viewport.scaled(1.0 / hud.scale()).size();
                let root = self.build(size, ctx.input(|input| input.time as f32));
                let frame = self
                    .runtime
                    .frame(&root, &hud, viewport, hud_input(ctx), &theme);
                if let Some(text) = &frame.copied_text {
                    ctx.copy_text(text.clone());
                }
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
                let mut backend = EguiUiBackend::new(ui.painter());
                render_commands(
                    &mut backend,
                    viewport,
                    ctx.pixels_per_point(),
                    &frame.paint_commands,
                    |name| self.icons.texture(name),
                );
            });

        ctx.request_repaint();
    }
}

impl PlaygroundApp {
    /// The page buttons with the current page under them.
    fn build(&mut self, size: UiSize, time: f32) -> Element {
        let palette = Palette::default();
        let mut bar = row()
            .id("page-bar")
            .gap(8.0)
            .padding(EdgeInsets::symmetric(28.0, 6.0))
            .background(palette.panel_alt)
            .width(UiLength::Px(size.width))
            .height(UiLength::Px(PAGE_BAR_HEIGHT));
        for (index, page) in self.pages.iter().enumerate() {
            let accent = if index == self.current {
                palette.blue
            } else {
                palette.line
            };
            let button = button(page_button_id(index), page.title(), palette, accent)
                .width(UiLength::Px(130.0))
                .height(UiLength::Px(32.0));
            bar = bar.child(button);
        }

        let page_size = UiSize::new(size.width, (size.height - PAGE_BAR_HEIGHT).max(0.0));
        let page = self.pages[self.current].build(PageView {
            size: page_size,
            time,
        });
        column()
            .id("playground")
            .width(UiLength::Px(size.width))
            .height(UiLength::Px(size.height))
            .pointer_events(PointerEvents::None)
            .children([bar, page])
    }
}

fn page_button_id(index: usize) -> String {
    format!("page-button-{index}")
}

fn hud_input(ctx: &egui::Context) -> UiInput {
    ctx.input(|input| UiInput {
        pointer_position: input
            .pointer
            .latest_pos()
            .map(|position| UiPoint::new(position.x, position.y)),
        pointer_down: input.pointer.primary_down(),
        double_clicked: input
            .pointer
            .button_double_clicked(egui::PointerButton::Primary),
        scroll: input.smooth_scroll_delta.y,
        delta_time: input.stable_dt,
        keyboard: egui_keyboard_events(input),
        ..Default::default()
    })
}
