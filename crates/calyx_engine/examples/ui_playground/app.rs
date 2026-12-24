//! The frame around every page: a bar with the menu of pages and what the page
//! adds to it, and the page itself.

use calyx_engine::input::{GamepadButton, GamepadState, InputState};
use calyx_engine::ui::{
    column, render_commands, row, sized_box, stack, AlignItems, CornerRadius, EdgeInsets,
    EguiUiBackend, Element, JustifyContent, PointerEvents, Theme, UiColor, UiContext, UiLength,
    UiPoint, UiRect, UiRuntime, UiSize,
};
use eframe::egui;

use crate::combobox::{arrow, Choice, Comboboxes};
use crate::design::{hairline, icon, quiet_look, DIM};
use crate::icons::Icons;
use crate::pages::{self, Entry, PageView};

const PAGES: &str = "pages";
/// How high the bar at the top is, with the line under it.
pub const BAR_HEIGHT: f32 = 44.0;

pub struct Playground {
    runtime: UiRuntime,
    input: InputState,
    gamepad: GamepadState,
    icons: Icons,
    pages: Vec<Entry>,
    /// The index in `pages` of the page on screen.
    current: usize,
    /// The list that opens another page.
    menu: Comboboxes,
    time: f32,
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
            menu: Comboboxes::default(),
            time: 0.0,
        }
    }

    /// Builds, updates and paints one frame over the whole view.
    pub fn show(&mut self, ctx: &egui::Context, gamepad: GamepadState) {
        let rect = ctx.screen_rect();
        let viewport = UiRect::from_min_size(
            UiPoint::new(rect.min.x, rect.min.y),
            UiSize::new(rect.width(), rect.height()),
        );
        let time = ctx.input(|input| input.time as f32);
        let seconds = (time - self.time).max(0.0);
        self.time = time;
        self.pages[self.current].page.tick(seconds);

        let mut theme = self.pages[self.current].page.theme(viewport.size());
        if self.menu.is_open() {
            theme.dialog_dim = UiColor::TRANSPARENT;
        }
        let hud = UiContext::painted_by(ctx).with_theme(&theme, viewport.size());
        let size = viewport.scaled(1.0 / hud.scale()).size();
        let choices = self.choices();
        let root = self.build(&theme, size, hud.scale() * ctx.pixels_per_point(), &choices);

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
        if let Some(id) = page.take_focus() {
            self.input.focus_hud(id);
        }
        let title = page.title();
        if let Some(chosen) = self.menu.update(&frame, PAGES, &choices, title) {
            let place = choices.iter().position(|choice| choice.name == chosen);
            self.current = place.unwrap_or(self.current);
        }
        if let Some(id) = self.menu.take_focus() {
            self.input.focus_hud(id);
        }
        self.turn_page(gamepad, frame.dialog.is_some());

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

    /// The pages as the options of the menu.
    fn choices(&self) -> Vec<Choice> {
        let choice = |entry: &Entry| Choice::under(entry.group, entry.page.title());
        self.pages.iter().map(choice).collect()
    }

    /// Goes to the page before or after this one with the bumpers of a gamepad,
    /// but not from under a dialog.
    fn turn_page(&mut self, gamepad: GamepadState, has_dialog: bool) {
        let pressed =
            |button| !has_dialog && gamepad.is_down(button) && !self.gamepad.is_down(button);
        let count = self.pages.len();
        if pressed(GamepadButton::RightShoulder) {
            self.current = (self.current + 1) % count;
        } else if pressed(GamepadButton::LeftShoulder) {
            self.current = (self.current + count - 1) % count;
        }
        self.gamepad = gamepad;
    }

    fn build(&self, theme: &Theme, size: UiSize, pixels: f32, choices: &[Choice]) -> Element {
        let page = &self.pages[self.current].page;
        let view = PageView {
            size: UiSize::new(size.width, (size.height - BAR_HEIGHT).max(0.0)),
            time: self.time,
            theme,
            pixels,
            title: page.title(),
        };
        let menu = row()
            .height(UiLength::Px(32.0))
            .padding(EdgeInsets::symmetric(theme.spacing.md, 0.0))
            .gap(theme.spacing.md)
            .align_items(AlignItems::Center)
            .look(quiet_look(theme))
            .radius(CornerRadius::all(theme.corners.sm))
            .children([
                icon("leaf", 18.0, theme.colors.primary.color),
                page.heading(theme),
                arrow(theme),
            ]);
        let menu = self.menu.attach(theme, menu, PAGES, choices, page.title());
        let [middle, end] = page.bar(view);
        // The sides are as wide as each other, so that the middle is in the middle.
        let side = |content, place| {
            row()
                .width(UiLength::Fill)
                .flex_basis(UiLength::Px(0.0))
                .justify_content(place)
                .child(content)
        };
        let bar = row()
            .width(UiLength::Fill)
            .height(UiLength::Px(BAR_HEIGHT - theme.borders.thin))
            .padding(EdgeInsets {
                left: 6.0,
                right: 10.0,
                ..EdgeInsets::ZERO
            })
            .align_items(AlignItems::Center)
            .background(theme.colors.surface.color)
            .children([
                side(menu, JustifyContent::Start),
                middle,
                side(end, JustifyContent::End),
            ]);
        let content = column()
            .width(UiLength::Fill)
            .height(UiLength::Px(view.size.height))
            .child(page.build(view));
        let whole = |element: Element| {
            element
                .width(UiLength::Px(size.width))
                .height(UiLength::Px(size.height))
                .pointer_events(PointerEvents::None)
        };
        let dim = page.dims().then(|| whole(sized_box()).background(DIM));
        let page = column().children([bar, hairline(theme), content]);
        whole(stack())
            .background(theme.colors.surface.color)
            .child(whole(page))
            .children(dim)
    }
}
