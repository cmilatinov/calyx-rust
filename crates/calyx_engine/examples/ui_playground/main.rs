//! A window that shows the runtime UI, one page at a time. The buttons along
//! the top switch pages; `pages.rs` says how to add one.
//!
//! ```text
//! cargo run -p calyx_engine --example ui_playground
//! ```

mod look;
mod pages;

use calyx_engine::ui::{
    egui_keyboard_events, render_commands, EdgeInsets, EguiUiBackend, PointerEvents, Theme,
    UiArena, UiInput, UiLength, UiNodeHandle, UiPoint, UiRect, UiRuntime, UiSize,
};
use eframe::{egui, NativeOptions};

use look::{button, Palette};
use pages::{Page, PageView};

const PAGE_BAR_HEIGHT: f32 = 44.0;

fn main() -> eframe::Result<()> {
    let options = NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1120.0, 720.0 + PAGE_BAR_HEIGHT])
            .with_min_inner_size([900.0, 620.0 + PAGE_BAR_HEIGHT]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };

    eframe::run_native(
        "Calyx UI Playground",
        options,
        Box::new(|_cc| Ok(Box::<PlaygroundApp>::default())),
    )
}

struct PlaygroundApp {
    runtime: UiRuntime,
    arena: UiArena,
    theme: Theme,
    pages: Vec<Box<dyn Page>>,
    /// The index in `pages` of the page on screen.
    current: usize,
}

impl Default for PlaygroundApp {
    fn default() -> Self {
        Self {
            runtime: UiRuntime::default(),
            arena: UiArena::default(),
            theme: Theme::default(),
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

                self.arena.clear();
                let root = self.build(viewport.size(), ctx.input(|input| input.time as f32));
                let frame =
                    self.runtime
                        .frame(&self.arena, root, viewport, hud_input(ctx), &self.theme);
                self.pages[self.current].update(&frame);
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
                    |_| unreachable!("the UI playground does not use image widgets"),
                );
            });

        ctx.request_repaint();
    }
}

impl PlaygroundApp {
    /// The page buttons with the current page under them.
    fn build(&mut self, size: UiSize, time: f32) -> UiNodeHandle {
        let ui = &mut self.arena;
        let palette = Palette::default();
        let mut bar = ui
            .row()
            .id(ui, "page-bar")
            .gap(ui, 8.0)
            .padding(ui, EdgeInsets::symmetric(28.0, 6.0))
            .background(ui, palette.panel_alt)
            .width(ui, UiLength::Px(size.width))
            .height(ui, UiLength::Px(PAGE_BAR_HEIGHT));
        for (index, page) in self.pages.iter().enumerate() {
            let accent = if index == self.current {
                palette.blue
            } else {
                palette.line
            };
            let button = button(ui, page_button_id(index), page.title(), palette, accent)
                .width(ui, UiLength::Px(130.0))
                .height(ui, UiLength::Px(32.0));
            bar = bar.child(ui, button);
        }

        let page_size = UiSize::new(size.width, (size.height - PAGE_BAR_HEIGHT).max(0.0));
        let page = self.pages[self.current].build(
            ui,
            PageView {
                size: page_size,
                time,
            },
        );
        ui.column()
            .id(ui, "playground")
            .width(ui, UiLength::Px(size.width))
            .height(ui, UiLength::Px(size.height))
            .pointer_events(ui, PointerEvents::None)
            .children(ui, [bar, page])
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
        scroll: input.smooth_scroll_delta.y,
        delta_time: input.stable_dt,
        keyboard: egui_keyboard_events(input),
        ..Default::default()
    })
}
