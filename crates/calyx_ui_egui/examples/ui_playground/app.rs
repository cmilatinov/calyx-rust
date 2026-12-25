//! The frame around every page: a bar with the menu of pages and what the page
//! adds to it, and the page itself.

use calyx_ui::gamepad::{GamepadButton, GamepadFrame, GamepadState, GamepadStickAxis};
use calyx_ui::{
    column, row, stack, AlignItems, CornerRadius, Easing, EdgeInsets, Element, FocusRequest,
    JustifyContent, Motion, PointerEvents, Theme, Transition, UiContext, UiLength, UiPoint, UiRect,
    UiSize,
};
use calyx_ui_egui::{ui_context_painted_by, UiHost, UiImage};
use eframe::egui;

use crate::combobox::{arrow, Choice, Comboboxes};
use crate::design::{self, hairline, icon, quiet_look};
use crate::icons::Icons;
use crate::pages::{self, Entry, Held, PageView};

const PAGES: &str = "pages";
/// How a page comes in from the side it lies on in the menu.
const TURN: Motion = Motion::new(Transition::new(0.22, Easing::EaseOut)).opacity(0.0);
const TURN_DISTANCE: f32 = 36.0;
/// How far a stick may be from its middle and still count as at rest.
const STICK_REST: f32 = 0.2;
/// How high the bar at the top is, with the line under it.
pub const BAR_HEIGHT: f32 = 44.0;

pub struct Playground {
    host: UiHost,
    gamepad: GamepadFrame,
    held: GamepadState,
    /// Where the pointer was in the last frame, in points.
    pointer: Option<UiPoint>,
    /// The element that gets focus with the next frame.
    focus: Option<String>,
    icons: Icons,
    pages: Vec<Entry>,
    /// The index in `pages` of the page on screen.
    current: usize,
    /// Whether the player went forward in the menu to get to the page.
    forward: bool,
    /// The list that opens another page.
    menu: Comboboxes,
    /// The clock of the pages, in seconds.
    time: f32,
}

impl Playground {
    pub fn new(ctx: &egui::Context) -> Self {
        Self {
            host: UiHost::default(),
            gamepad: GamepadFrame::default(),
            held: GamepadState::default(),
            pointer: None,
            focus: None,
            icons: Icons::load(ctx),
            pages: pages::all(),
            current: 0,
            forward: true,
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
        // The pages move as evenly as the animations of the UI.
        let seconds = self.host.step();
        self.time += seconds;
        self.pages[self.current].page.tick(seconds);

        let theme = design::theme();
        let hud = ui_context_painted_by(ctx).with_theme(&theme, viewport.size());
        let size = viewport.scaled(1.0 / hud.scale()).size();
        let choices = self.choices();
        let pixels = hud.scale() * ctx.pixels_per_point();

        // Gamepads are read whichever window has the keyboard.
        let has_keyboard = ctx.input(|input| input.focused);
        let gamepad = if has_keyboard {
            gamepad
        } else {
            GamepadState::default()
        };
        self.gamepad.advance(gamepad);
        let mut input = UiHost::input(ctx);
        input.gamepad = self.gamepad;
        let held = self.read_held(ctx, &gamepad, seconds, hud.scale(), input.pointer_position);
        let focus = self.focus.take();
        input.focus_request = focus.map(|id| FocusRequest::Focus(id.into()));
        let page = &mut self.pages[self.current].page;
        input.scroll_requests.extend(page.take_scroll());
        let mut host = std::mem::take(&mut self.host);
        let frame = host.build_frame(&hud, viewport, input, &theme, |ui| {
            self.build(ui, &theme, size, pixels, &choices)
        });
        self.host = host;
        UiHost::show_cursor(ctx, frame.cursor);
        let page = &mut self.pages[self.current].page;
        page.hold(held);
        page.update(&frame);
        if let Some(size) = page.window_size() {
            resize_window(ctx, egui::vec2(size.width, size.height));
        }
        self.focus = page.take_focus();
        let title = page.title();
        if let Some(chosen) = self.menu.update(&frame, PAGES, &choices, title) {
            let place = choices.iter().position(|choice| choice.name == chosen);
            self.open(place.unwrap_or(self.current));
        }
        self.focus = self.menu.take_focus().or(self.focus.take());
        self.turn_page(gamepad, frame.dialog.is_some());

        let painter = ctx.layer_painter(egui::LayerId::background());
        self.host.paint(&painter, rect, &frame, |name| {
            UiImage::Texture(self.icons.texture(name))
        });
    }

    /// The keys and buttons that change what a click does, and how far the pointer
    /// and the right stick went.
    fn read_held(
        &mut self,
        ctx: &egui::Context,
        gamepad: &GamepadState,
        seconds: f32,
        scale: f32,
        pointer: Option<UiPoint>,
    ) -> Held {
        let before = std::mem::replace(&mut self.pointer, pointer);
        let moved = before.zip(pointer).map_or(0.0, |(from, to)| to.x - from.x);
        let keys = ctx.input(|input| input.modifiers);
        let stick = gamepad.stick(GamepadStickAxis::RightX);
        Held {
            adds: keys.command || keys.ctrl || gamepad.is_down(GamepadButton::LeftTrigger),
            extends: keys.shift || gamepad.is_down(GamepadButton::RightTrigger),
            moved: moved / scale,
            turned: if stick.abs() > STICK_REST {
                stick * seconds
            } else {
                0.0
            },
        }
    }

    /// The pages as the options of the menu.
    fn choices(&self) -> Vec<Choice> {
        let choice = |entry: &Entry| Choice::under(entry.group, entry.page.title());
        self.pages.iter().map(choice).collect()
    }

    /// Goes to the page before or after this one with the bumpers of a gamepad,
    /// but not from under a dialog.
    fn turn_page(&mut self, gamepad: GamepadState, has_dialog: bool) {
        let pressed = |button| !has_dialog && gamepad.is_down(button) && !self.held.is_down(button);
        let count = self.pages.len();
        if pressed(GamepadButton::RightShoulder) {
            self.open((self.current + 1) % count);
            self.forward = true;
        } else if pressed(GamepadButton::LeftShoulder) {
            self.open((self.current + count - 1) % count);
            self.forward = false;
        }
        self.held = gamepad;
    }

    fn open(&mut self, page: usize) {
        self.forward = page > self.current;
        self.current = page;
    }

    fn build(
        &self,
        ui: &UiContext,
        theme: &Theme,
        size: UiSize,
        pixels: f32,
        choices: &[Choice],
    ) -> Element {
        let page = &self.pages[self.current].page;
        let view = PageView {
            size: UiSize::new(size.width, (size.height - BAR_HEIGHT).max(0.0)),
            time: self.time,
            ui,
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
        let from = if self.forward {
            TURN_DISTANCE
        } else {
            -TURN_DISTANCE
        };
        let content = column()
            .id(format!("page:{}", page.title()))
            .pointer_events(PointerEvents::None)
            .enter(TURN.offset(UiPoint::new(from, 0.0)))
            .width(UiLength::Fill)
            .height(UiLength::Px(view.size.height))
            .child(page.build(view));
        let whole = |element: Element| {
            element
                .width(UiLength::Px(size.width))
                .height(UiLength::Px(size.height))
                .pointer_events(PointerEvents::None)
        };
        let page = column().children([bar, hairline(theme), content]);
        whole(stack())
            .background(theme.colors.surface.color)
            .child(whole(page))
    }
}

/// Gives the window `pixels` inside its frame. A size that is larger than the
/// screen becomes the largest one of the same shape that fits.
fn resize_window(ctx: &egui::Context, pixels: egui::Vec2) {
    // egui has sizes in points, of which one is several pixels on a scaled screen.
    let size = pixels / ctx.pixels_per_point();
    let window = ctx.input(|input| input.viewport().clone());
    let frame = match (window.outer_rect, window.inner_rect) {
        (Some(outer), Some(inner)) => outer.size() - inner.size(),
        _ => egui::Vec2::ZERO,
    };
    let share = window.monitor_size.map_or(1.0, |screen| {
        let room = screen - frame;
        (room.x / size.x).min(room.y / size.y).min(1.0)
    });
    // A window that fills the screen keeps its size.
    for command in [
        egui::ViewportCommand::Fullscreen(false),
        egui::ViewportCommand::Maximized(false),
        egui::ViewportCommand::InnerSize(size * share),
    ] {
        ctx.send_viewport_cmd(command);
    }
}
