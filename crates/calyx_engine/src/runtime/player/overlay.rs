//! The profiler over the running game: a compact view in a corner and a detailed one
//! along the right side. It is a UI of its own on top of the HUD, so scene changes and
//! HUD captures do not touch it.

use super::is_for_developers;
use super::switches::{RenderSwitches, ViewEffect};
use crate::profiler::{self, CaptureRequest};
use crate::runtime::ProfileView;
use crate::ui::{
    column, panel, row, text, ui_context_painted_by, AlignItems, Border, ColorRole, ColorRoles,
    CornerRadius, Corners, EdgeInsets, Element, JustifyContent, Spacing, TextStyle, Theme, UiColor,
    UiContext, UiFont, UiFrame, UiHost, UiImage, UiInput, UiLength, UiPoint, UiRect, UiSize,
};
use calyx_project::package::BuildKind;
use egui::{
    Context, CursorIcon, Event, Id, Key, LayerId, MouseWheelUnit, Order, PointerButton, Pos2,
    RawInput,
};

const PLACE: &str = "profiler";

/// How many frames the numbers cover.
const WINDOW: usize = 120;
/// Between the view and the edges of the window.
const MARGIN: f32 = 12.0;
const COMPACT_WIDTH: f32 = 340.0;
/// The detailed view has this share of the window's width, and at least the width that its
/// columns and the names beside them need.
const DETAILED_SHARE: f32 = 0.42;
const DETAILED_WIDTH: f32 = 560.0;
const TITLE_HEIGHT: f32 = 22.0;
/// How many points one line of the wheel scrolls, as in egui.
const WHEEL_LINE: f32 = 40.0;

/// Whether the compiler optimized the engine.
const IS_OPTIMIZED: bool = !matches!(env!("CALYX_OPT_LEVEL").as_bytes(), b"0");

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Mode {
    #[default]
    Closed,
    Compact,
    Detailed,
}

/// What the view says about how the game renders.
pub(super) struct RenderFacts {
    /// In pixels, or zero before the first frame of the game.
    pub size: (u32, u32),
    pub vertical_sync: bool,
    /// Those that the scene has active in the view, by name, also when they are switched off.
    pub effects: Vec<ViewEffect>,
}

/// The view and its input. F3 opens it, details it and closes it, and F4 holds what it
/// shows still.
#[derive(Default)]
pub(super) struct ProfilerOverlay {
    mode: Mode,
    is_frozen: bool,
    view: ProfileView,
    /// They stay as they are while the view is closed.
    switches: RenderSwitches,
    /// Keeps recording on while the view is open.
    capture: Option<CaptureRequest>,
    /// The first frame recorded for the open view. The history can hold older ones.
    first_frame: u64,
    host: UiHost,
    /// Where the detailed view was in the last frame. The compact one takes no input.
    place: Option<egui::Rect>,
    pointer: Option<Pos2>,
    /// The buttons that went down on the view and have not come up.
    held: Vec<PointerButton>,
    /// Those that were held when the window lost the focus. Their releases may still come,
    /// and are not the game's either.
    forgotten: Vec<PointerButton>,
    /// Whether the window lost the focus during a press since the last frame.
    is_cancelled: bool,
    /// How far the wheel moved over the view since the last frame.
    scroll: f32,
}

impl ProfilerOverlay {
    /// The view of a player that runs from `package`, unless it has none: a released game
    /// shows no developer view.
    pub fn for_package(package: Option<BuildKind>) -> Option<Self> {
        (profiler::COMPILED_IN && is_for_developers(package)).then(Self::default)
    }

    /// Takes the presses that begin on the detailed view, their releases and the wheel over
    /// it out of `raw_input`, so that neither the game nor its HUD ever sees them. A press
    /// that began on the game keeps its release, wherever the pointer is then.
    pub fn take_pointer(&mut self, raw_input: &mut RawInput) {
        raw_input.events.retain(|event| match event {
            Event::PointerMoved(position) => {
                self.pointer = Some(*position);
                true
            }
            Event::PointerGone => {
                self.pointer = None;
                true
            }
            Event::PointerButton {
                pos,
                button,
                pressed,
                ..
            } => {
                self.pointer = Some(*pos);
                let was_held =
                    self.held.contains(button) || (!*pressed && self.forgotten.contains(button));
                self.held.retain(|held| held != button);
                self.forgotten.retain(|forgotten| forgotten != button);
                if *pressed && self.is_under_pointer() {
                    self.held.push(*button);
                    return false;
                }
                !was_held
            }
            Event::WindowFocused(false) => {
                self.is_cancelled |= !self.held.is_empty();
                self.forgotten.append(&mut self.held);
                true
            }
            Event::MouseWheel { unit, delta, .. } if self.is_under_pointer() => {
                let page = self.place.map_or(0.0, |place| place.height());
                self.scroll += delta.y
                    * match unit {
                        MouseWheelUnit::Point => 1.0,
                        MouseWheelUnit::Line => WHEEL_LINE,
                        MouseWheelUnit::Page => page,
                    };
                false
            }
            _ => true,
        });
    }

    pub fn is_open(&self) -> bool {
        self.mode != Mode::Closed
    }

    pub fn switches(&self) -> &RenderSwitches {
        &self.switches
    }

    fn is_under_pointer(&self) -> bool {
        let place = self.place.zip(self.pointer);
        place.is_some_and(|(place, pointer)| place.contains(pointer))
    }

    /// Whether the pointer is the view's: it holds a press, or the pointer is over it and
    /// holds none of the game.
    pub fn has_pointer(&self, ctx: &Context) -> bool {
        // Egui knows only the presses that were not taken from it.
        let game_holds = ctx.input(|input| input.pointer.any_down());
        !self.held.is_empty() || (self.is_under_pointer() && !game_holds)
    }

    /// Reads the keys and draws the view over everything the frame has painted.
    pub fn show(&mut self, ctx: &Context, facts: &RenderFacts) {
        self.read_keys(ctx);
        let scroll = std::mem::take(&mut self.scroll);
        let pointer_cancelled = std::mem::take(&mut self.is_cancelled);
        if !self.is_open() {
            return;
        }
        crate::profile_scope!("Profiler overlay");
        if !self.is_frozen {
            let recorded = profiler::current_frame().saturating_sub(self.first_frame);
            if recorded > 0 {
                self.view.refresh(WINDOW.min(recorded as usize));
            }
        }
        let has_pointer = self.has_pointer(ctx);
        let input = UiInput {
            pointer_position: self
                .pointer
                .filter(|_| has_pointer)
                .map(|position| UiPoint::new(position.x, position.y)),
            pointer_down: self.held.contains(&PointerButton::Primary),
            pointer_cancelled,
            scroll,
            delta_time: ctx.input(|input| input.stable_dt),
            ..Default::default()
        };
        let window = ctx.screen_rect();
        let viewport = UiRect::from_min_size(
            UiPoint::new(window.min.x, window.min.y),
            UiSize::new(window.width(), window.height()),
        );
        let theme = theme();
        let context = ui_context_painted_by(ctx).with_theme(&theme, viewport.size());
        let shown = Shown {
            view: &self.view,
            switches: &self.switches,
            is_detailed: self.mode == Mode::Detailed,
            is_frozen: self.is_frozen,
            facts,
        };
        let frame = self
            .host
            .build_frame(&context, viewport, input, &theme, |ui| {
                build(ui, viewport.size(), &shown)
            });

        let layer = LayerId::new(Order::Foreground, Id::new("profiler_overlay"));
        let painter = ctx.layer_painter(layer);
        self.host.paint(&painter, window, &frame, |_| {
            // The view has no images.
            UiImage::Texture(egui::TextureId::default())
        });
        if has_pointer {
            // The game may hide the mouse, or its HUD show another cursor.
            ctx.set_cursor_icon(CursorIcon::Default);
            UiHost::show_cursor(ctx, frame.cursor);
        }
        self.place = (self.mode == Mode::Detailed)
            .then(|| place_of(&frame))
            .flatten();
        self.view.update(&frame);
        self.switches.update(&frame);
    }

    fn read_keys(&mut self, ctx: &Context) {
        let count = |key| ctx.input(|input| presses(&input.events, key));
        for _ in 0..count(Key::F3) {
            self.show_next_mode();
        }
        if self.is_open() && count(Key::F4) % 2 == 1 {
            self.is_frozen = !self.is_frozen;
            self.view.refresh_now();
        }
    }

    fn show_next_mode(&mut self) {
        self.mode = match self.mode {
            Mode::Closed => {
                self.first_frame = profiler::first_captured_frame();
                self.capture = Some(profiler::request_capture());
                Mode::Compact
            }
            Mode::Compact => Mode::Detailed,
            Mode::Detailed => {
                self.capture = None;
                self.is_frozen = false;
                self.place = None;
                self.view.clear();
                Mode::Closed
            }
        };
    }
}

/// How often `key` went down in `events`, without the repeats while it is held.
fn presses(events: &[Event], key: Key) -> usize {
    let is_press = |event: &&Event| match event {
        Event::Key {
            key: pressed_key,
            pressed,
            repeat,
            ..
        } => *pressed_key == key && *pressed && !repeat,
        _ => false,
    };
    events.iter().filter(is_press).count()
}

fn place_of(frame: &UiFrame) -> Option<egui::Rect> {
    let rect = frame.layout.find(&PLACE.into())?.rect;
    Some(egui::Rect::from_min_max(
        egui::pos2(rect.min.x, rect.min.y),
        egui::pos2(rect.max.x, rect.max.y),
    ))
}

/// What the view shows, and how.
struct Shown<'a> {
    view: &'a ProfileView,
    switches: &'a RenderSwitches,
    is_detailed: bool,
    is_frozen: bool,
    facts: &'a RenderFacts,
}

/// The view in a window of the size `window`: compact in the corner at the bottom right,
/// and detailed along the right side. Nothing shows until a frame has been recorded.
fn build(ui: &UiContext, window: UiSize, shown: &Shown) -> Element {
    let &Shown {
        view,
        switches,
        is_detailed,
        is_frozen,
        facts,
    } = shown;
    let theme = ui.theme();
    let around = row()
        .width(UiLength::Fill)
        .height(UiLength::Fill)
        .padding(EdgeInsets::all(MARGIN))
        .justify_content(JustifyContent::End)
        .align_items(AlignItems::End);
    let Some(report) = view.report() else {
        return around;
    };
    let (name, freezes) = if is_frozen {
        ("Profiler (frozen)", "goes on")
    } else {
        ("Profiler", "freezes")
    };
    let next = if is_detailed {
        "closes"
    } else {
        "shows details"
    };
    let title = row()
        .width(UiLength::Fill)
        .height(UiLength::Px(TITLE_HEIGHT))
        .flex_shrink(0.0)
        .align_items(AlignItems::Center)
        .children([
            text(name).font(theme.text.title.font).width(UiLength::Fill),
            text(format!("F3 {next}, F4 {freezes}")).text_style(theme.text.caption),
        ]);
    let summary = view.summary(theme, report, note(facts));
    let body = panel()
        .padding(EdgeInsets::all(theme.spacing.lg))
        .gap(0.0)
        .border(Border::none())
        .radius(CornerRadius::all(theme.corners.md));
    if !is_detailed {
        let width = UiLength::Px(COMPACT_WIDTH);
        let body = body.width(width).children([title, summary]);
        return around.child(body.children(switches.note(theme)));
    }
    let width = (DETAILED_SHARE * window.width).max(DETAILED_WIDTH);
    let width = width.min(window.width - 2.0 * MARGIN);
    let content_width = width - 3.0 * theme.spacing.lg;
    let is_beside = content_width >= ProfileView::BESIDE_WIDTH;
    let effects = &facts.effects;
    let top = column()
        .width(UiLength::Fill)
        .flex_shrink(0.0)
        // The scroll bar lies here.
        .padding(EdgeInsets {
            right: theme.spacing.lg,
            ..EdgeInsets::ZERO
        })
        .child(summary)
        .child(switches.element(theme, effects))
        .child(view.figures(theme, report, is_beside));
    let room = window.height - 2.0 * (MARGIN + theme.spacing.lg) - TITLE_HEIGHT;
    let top_height =
        view.top_height(theme, report, is_beside) + switches.height(theme, effects, content_width);
    let profile = view.stacked(ui, theme, report, top, top_height, room);
    around.child(
        body.id(PLACE)
            .tab_stop(false)
            .width(UiLength::Px(width))
            .height(UiLength::Fill)
            .children([title, profile.width(UiLength::Fill).height(UiLength::Fill)]),
    )
}

/// What the numbers were measured with.
fn note(facts: &RenderFacts) -> String {
    let build = if IS_OPTIMIZED {
        "optimized"
    } else {
        "unoptimized"
    };
    let sync = if facts.vertical_sync { "on" } else { "off" };
    let note = format!("{build} build, vertical sync {sync}");
    match facts.size {
        (0, 0) => note,
        (width, height) => format!("{width}x{height} pixels, {note}"),
    }
}

/// The engine's default colors, dark and with some of the game showing through, and small
/// text.
fn theme() -> Theme {
    let default = ColorRoles::default();
    let [surface, muted] = [(default.surface, 0.88), (default.muted, 0.7)]
        .map(|(role, alpha)| ColorRole::new(role.color.with_alpha(alpha), role.on));
    let mut theme = Theme::new(ColorRoles {
        surface,
        muted,
        ..default
    });
    let style = |font, size, color: UiColor| TextStyle::new(font, size, color);
    theme.text.title = style(UiFont::Medium, 15.0, surface.on);
    theme.text.body = style(UiFont::Regular, 13.0, surface.on);
    theme.text.label = theme.text.body;
    theme.text.caption = style(UiFont::Regular, 12.0, muted.on);
    theme.spacing = Spacing {
        xs: 4.0,
        sm: 6.0,
        md: 8.0,
        lg: 12.0,
        xl: 16.0,
    };
    theme.corners = Corners {
        sm: 6.0,
        md: 8.0,
        lg: 12.0,
    };
    theme
}

#[cfg(test)]
mod tests;
