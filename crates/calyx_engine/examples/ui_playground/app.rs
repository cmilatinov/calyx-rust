//! The frame around every page: the navigation, the title of the page and the
//! page itself.

use calyx_engine::input::{GamepadButton, GamepadState, InputState};
use calyx_engine::ui::{
    column, render_commands, row, text, AlignItems, EdgeInsets, EguiUiBackend, Element, ListRow,
    PointerEvents, ScrollArea, Theme, UiContext, UiLength, UiPoint, UiRect, UiRuntime, UiSize,
};
use eframe::egui;

use crate::design::{caption, icon, key_cap, label};
use crate::icons::Icons;
use crate::pages::{self, Entry, PageView};

const NAVIGATION_WIDTH: f32 = 248.0;
/// The height under which the navigation leaves out its hints and moves together,
/// so that all of it shows at 1024 by 576.
const SHORT_VIEW: f32 = 760.0;
/// How far the content of a page stays from the edges of its space.
pub const PAGE_MARGIN: f32 = 32.0;
/// How much of the space under the view's top the title of the page takes, and in
/// a short view.
const HEADER_HEIGHT: f32 = 108.0;
const SHORT_HEADER_HEIGHT: f32 = 94.0;

pub struct Playground {
    runtime: UiRuntime,
    input: InputState,
    gamepad: GamepadState,
    icons: Icons,
    pages: Vec<Entry>,
    /// The index in `pages` of the page on screen.
    current: usize,
}

impl Playground {
    pub fn new(ctx: &egui::Context) -> Self {
        Self {
            runtime: UiRuntime::default(),
            input: InputState::default(),
            gamepad: GamepadState::default(),
            icons: Icons::load(ctx),
            pages: pages::all(),
            current: 0,
        }
    }

    /// Builds, updates and paints one frame over the whole view.
    pub fn show(&mut self, ctx: &egui::Context, gamepad: GamepadState) {
        let rect = ctx.screen_rect();
        let viewport = UiRect::from_min_size(
            UiPoint::new(rect.min.x, rect.min.y),
            UiSize::new(rect.width(), rect.height()),
        );
        let theme = self.pages[self.current].page.theme();
        let hud = UiContext::painted_by(ctx).with_theme(&theme, viewport.size());
        let size = viewport.scaled(1.0 / hud.scale()).size();
        let root = self.build(&theme, size, ctx.input(|input| input.time as f32));

        self.input.set_gamepad(gamepad);
        let input = self.input.hud_input(ctx, true);
        let frame = self.runtime.frame(&root, &hud, viewport, input, &theme);
        if let Some(text) = &frame.copied_text {
            ctx.copy_text(text.clone());
        }
        let page = &mut self.pages[self.current].page;
        page.update(&frame);
        if let Some(size) = page.window_size() {
            let size = egui::vec2(size.width, size.height);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        }
        let opened = |entry: &Entry| {
            let title = entry.page.title();
            frame.clicked(navigation_id(title)) || frame.clicked(link_id(title))
        };
        if let Some(clicked) = self.pages.iter().position(opened) {
            self.current = clicked;
        }
        self.turn_page(gamepad);

        let painter = ctx.layer_painter(egui::LayerId::background());
        let mut backend = EguiUiBackend::new(&painter);
        render_commands(
            &mut backend,
            viewport,
            ctx.pixels_per_point(),
            &frame.paint_commands,
            |name| self.icons.texture(name),
        );
    }

    /// Goes to the page before or after this one with the bumpers of a gamepad.
    fn turn_page(&mut self, gamepad: GamepadState) {
        let pressed = |button| gamepad.is_down(button) && !self.gamepad.is_down(button);
        let count = self.pages.len();
        if pressed(GamepadButton::RightShoulder) {
            self.current = (self.current + 1) % count;
        } else if pressed(GamepadButton::LeftShoulder) {
            self.current = (self.current + count - 1) % count;
        }
        self.gamepad = gamepad;
    }

    fn build(&self, theme: &Theme, size: UiSize, time: f32) -> Element {
        let page = &self.pages[self.current].page;
        let is_short = size.height < SHORT_VIEW;
        let header_height = if is_short {
            SHORT_HEADER_HEIGHT
        } else {
            HEADER_HEIGHT
        };
        let view = PageView {
            size: UiSize::new(
                (size.width - NAVIGATION_WIDTH).max(0.0),
                (size.height - header_height).max(0.0),
            ),
            time,
            theme,
            title: page.title(),
        };
        let header = column()
            .width(UiLength::Fill)
            .height(UiLength::Px(header_height))
            .padding(EdgeInsets {
                top: if is_short { 16.0 } else { 22.0 },
                ..EdgeInsets::symmetric(PAGE_MARGIN, 0.0)
            })
            .gap(theme.spacing.xs)
            .children([
                text(page.title()).text_style(theme.text.display),
                text(page.description())
                    .text_color(theme.colors.muted.on)
                    .width(UiLength::Fill),
            ]);
        let content = column()
            .width(UiLength::Px(view.size.width))
            .height(UiLength::Px(view.size.height))
            .child(page.build(view));
        row()
            .width(UiLength::Px(size.width))
            .height(UiLength::Px(size.height))
            .background(theme.colors.field.color)
            .pointer_events(PointerEvents::None)
            .children([
                self.navigation(theme, is_short),
                column()
                    .width(UiLength::Px(view.size.width))
                    .height(UiLength::Fill)
                    .children([header, content]),
            ])
    }

    /// The pages by subject, between the name of the playground and the keys
    /// that move around in it.
    fn navigation(&self, theme: &Theme, is_short: bool) -> Element {
        let spacing = theme.spacing;
        let brand = row()
            .height(UiLength::Px(if is_short { 60.0 } else { 72.0 }))
            .padding(EdgeInsets::symmetric(spacing.xl, 0.0))
            .gap(spacing.md)
            .align_items(AlignItems::Center)
            .children([
                icon("calyx", theme.colors.primary.color)
                    .width(UiLength::Px(28.0))
                    .height(UiLength::Px(28.0)),
                text("Calyx UI").text_style(theme.text.title),
            ]);
        // The rows leave room for the scrollbar at the right edge of the area.
        let mut list = column()
            .width(UiLength::Fill)
            .padding(EdgeInsets {
                right: spacing.md - 2.0,
                ..EdgeInsets::ZERO
            })
            .gap(2.0);
        let mut group = "";
        for (index, entry) in self.pages.iter().enumerate() {
            if entry.group != group {
                group = entry.group;
                let above = match index {
                    0 => 0.0,
                    _ if is_short => spacing.sm,
                    _ => spacing.md,
                };
                list = list.child(caption(theme, group).margin(EdgeInsets {
                    top: above,
                    right: 0.0,
                    bottom: spacing.xs,
                    left: spacing.md,
                }));
            }
            list = list.child(self.navigation_row(theme, index, entry, is_short));
        }
        let list = ScrollArea::new("navigation")
            .build()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .padding(EdgeInsets {
                left: spacing.md,
                right: 2.0,
                ..EdgeInsets::ZERO
            })
            .child(list);
        let hint = |keys: [&str; 2], action| {
            row()
                .gap(spacing.xs)
                .align_items(AlignItems::Center)
                .children(keys.map(|key| key_cap(theme, key)))
                .child(caption(theme, action).margin(EdgeInsets {
                    left: spacing.xs,
                    ..EdgeInsets::ZERO
                }))
        };
        let hints = column()
            .padding(EdgeInsets::symmetric(spacing.xl, spacing.lg))
            .gap(spacing.sm)
            .children([
                hint(["Tab", "D-pad"], "Move"),
                hint(["Enter", "A"], "Select"),
                hint(["LB", "RB"], "Turn the page"),
            ]);
        column()
            .width(UiLength::Px(NAVIGATION_WIDTH))
            .height(UiLength::Fill)
            .background(theme.colors.surface.color)
            .children([brand, list])
            .children((!is_short).then_some(hints))
    }

    fn navigation_row(
        &self,
        theme: &Theme,
        index: usize,
        entry: &Entry,
        is_short: bool,
    ) -> Element {
        let is_current = index == self.current;
        let (mark, name) = if is_current {
            (theme.colors.primary.color, theme.colors.surface.on)
        } else {
            (theme.colors.muted.on, theme.colors.muted.on)
        };
        let title = entry.page.title();
        ListRow::new(label(theme, title).text_color(name))
            .leading(icon(entry.page.icon(), mark))
            .build()
            .id(navigation_id(title))
            .selected(is_current)
            .width(UiLength::Fill)
            .padding(EdgeInsets::symmetric(
                theme.spacing.md,
                if is_short { 5.0 } else { 7.0 },
            ))
            .gap(theme.spacing.md)
    }
}

fn navigation_id(title: &str) -> String {
    format!("page:{title}")
}

/// The id of an element that opens the page `title` when it is clicked.
pub fn link_id(title: &str) -> String {
    format!("link:{title}")
}
