//! The pieces every HUD of the sandbox is put together from. `u` is always
//! the size of a point in the 1920 by 1080 design.

use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use super::paint::{
    icon_texture, Painter, AMBER, BLUE, GREY, ICON_MARGIN, INK, PAPER, RED, SAND, SKY, WAITING,
    WHITE,
};
use calyx_engine::ui::{
    column, container, custom_paint, image, progress_bar, row, sized_box, stack, text, AlignItems,
    Anchor, Border, CornerRadius, EdgeInsets, Element, PaintCommand, PointerEvents, StateLook,
    Transition, UiColor, UiCursor, UiFont, UiLength, UiPoint, WidgetLook,
};

/// How far the HUD keeps from the edges of the view.
pub(crate) const MARGIN: f32 = 24.0;

/// The size of a design point in a view this large.
pub(crate) fn unit(width: f32, height: f32) -> f32 {
    (width / 1920.0).min(height / 1080.0).clamp(0.6, 2.0)
}

pub(crate) fn px(value: f32) -> UiLength {
    UiLength::Px(value)
}

/// `element` at `anchor` of the stack that covers the view.
pub(crate) fn pinned(element: Element, anchor: Anchor, x: f32, y: f32) -> Element {
    element.anchor(anchor).offset(UiPoint::new(x, y))
}

/// An element of a fixed size, painted from its top left.
pub(crate) fn painted(
    width: f32,
    height: f32,
    paint: impl Fn(&mut Painter) + Send + Sync + 'static,
) -> Element {
    custom_paint(move |rect| {
        let mut p = Painter::at(rect.min);
        paint(&mut p);
        p.commands
    })
    .width(px(width))
    .height(px(height))
    .pointer_events(PointerEvents::None)
}

/// `content` on a card with a soft shadow.
pub(crate) fn card(content: Element, radius: f32) -> Element {
    container()
        .child(shadow(radius))
        .child(filling(PAPER, CornerRadius::all(radius)))
        .child(content)
}

/// The soft shadow of the element it is in.
fn shadow(radius: f32) -> Element {
    custom_paint(move |rect| {
        let mut p = Painter::at(rect.min);
        p.shadow(0.0, 0.0, rect.width(), rect.height(), radius);
        p.commands
    })
    .width(UiLength::Fill)
    .height(UiLength::Fill)
    .pointer_events(PointerEvents::None)
}

/// A plain back, as large as the element it is in.
fn filling(color: UiColor, radius: CornerRadius) -> Element {
    sized_box()
        .width(UiLength::Fill)
        .height(UiLength::Fill)
        .background(color)
        .radius(radius)
}

pub(crate) fn words(value: impl Into<String>, size: f32, font: UiFont, color: UiColor) -> Element {
    text(value).font(font).font_size(size).text_color(color)
}

pub(crate) fn icon(name: &str, size: f32, color: UiColor) -> Element {
    image(icon_texture(name))
        .text_color(color)
        .width(px(size * ICON_MARGIN))
        .height(px(size * ICON_MARGIN))
}

/// Frames per second, for debugging, averaged over half a second. It counts
/// itself: the HUD is built once a frame.
pub(crate) fn fps_counter(u: f32) -> Element {
    static COUNT: Mutex<Option<(Instant, u32, f32)>> = Mutex::new(None);
    let now = Instant::now();
    let mut count = COUNT.lock().unwrap_or_else(PoisonError::into_inner);
    let (since, frames, shown) = count.get_or_insert((now, 0, 0.0));
    let passed = now.duration_since(*since).as_secs_f32();
    if passed >= 0.5 {
        *shown = *frames as f32 / passed;
        (*since, *frames) = (now, 0);
    }
    *frames += 1;
    let label = words(format!("{shown:.0} FPS"), 16.0 * u, UiFont::Bold, INK);
    let card = card(
        label.padding(EdgeInsets::symmetric(10.0 * u, 5.0 * u)),
        6.0 * u,
    );
    let edge = MARGIN * u;
    pinned(card, Anchor::BottomLeft, edge, -edge).pointer_events(PointerEvents::None)
}

/// A key as it looks on the keyboard.
pub(crate) fn keycap(key: &str, color: UiColor, u: f32) -> Element {
    row()
        .min_width(px(22.0 * u))
        .height(px(22.0 * u))
        .padding(EdgeInsets::symmetric(5.0 * u, 0.0))
        .border(Border {
            color,
            width: 1.5 * u,
        })
        .radius(CornerRadius::all(5.0 * u))
        .align_items(AlignItems::Center)
        .justify_content(calyx_engine::ui::JustifyContent::Center)
        .child(words(key, 13.0 * u, UiFont::Bold, color))
}

/// A side's score, `size` points high, on its colour.
fn score(
    value: String,
    color: UiColor,
    (w, h): (f32, f32),
    size: f32,
    radius: CornerRadius,
) -> Element {
    words(value, size, UiFont::Bold, WHITE)
        .text_anchor(Anchor::Center)
        .width(px(w))
        .height(px(h))
        .background(color)
        .radius(radius)
}

/// The corners of what is at the right end of a row.
fn right_corners(radius: f32) -> CornerRadius {
    CornerRadius {
        top_right: radius,
        bottom_right: radius,
        ..CornerRadius::none()
    }
}

/// Both sides' scores with the time between them.
pub(crate) fn score_bar(left: String, time: String, right: String, u: f32) -> Element {
    let (side, size, r) = ((84.0 * u, 54.0 * u), 28.0 * u, 8.0 * u);
    let time = words(time, size, UiFont::Bold, INK)
        .text_anchor(Anchor::Center)
        .width(px(116.0 * u))
        .height(px(side.1));
    let bar = row()
        .child(score(left, BLUE, side, size, CornerRadius::left(r)))
        .child(time)
        .child(score(right, RED, side, size, right_corners(r)));
    card(bar, r)
}

/// A capture zone's letter in its owner's colour, with the taker's colour
/// closing round it.
#[derive(Clone, Copy)]
pub(crate) struct ZoneLook {
    pub letter: &'static str,
    pub owner: UiColor,
    pub taker: UiColor,
    pub progress: f32,
}

impl ZoneLook {
    pub fn element(self, u: f32) -> Element {
        let side = 40.0 * u;
        painted(side, side, move |p| {
            let c = side * 0.5;
            p.shadow(0.0, 0.0, side, side, c);
            p.circle(c, c, c, PAPER);
            p.circle(c, c, 15.0 * u, self.owner);
            p.arc(c, c, 17.0 * u, self.progress, self.taker, 5.0 * u);
            p.middle(c, c, self.letter, 18.0 * u, WHITE);
        })
    }
}

/// One line of the kill feed.
pub(crate) struct FeedLine {
    /// Who did it, when somebody did.
    pub by: Option<(String, UiColor)>,
    pub icon: &'static str,
    pub victim: (String, UiColor),
    pub opacity: f32,
}

pub(crate) fn feed(lines: impl IntoIterator<Item = FeedLine>, u: f32) -> Element {
    let name = |(name, color): (String, UiColor), opacity: f32| {
        words(name, 16.0 * u, UiFont::Medium, color.with_alpha(opacity))
    };
    column()
        .gap(6.0 * u)
        .align_items(AlignItems::End)
        .children(lines.into_iter().map(|line| {
            let content = row()
                .height(px(34.0 * u))
                .padding(EdgeInsets::symmetric(12.0 * u, 0.0))
                .gap(10.0 * u)
                .align_items(AlignItems::Center)
                .children(line.by.map(|by| name(by, line.opacity)))
                .child(icon(line.icon, 20.0 * u, INK.with_alpha(line.opacity)))
                .child(name(line.victim, line.opacity));
            card(content, 8.0 * u).opacity(line.opacity)
        }))
}

/// A status effect: its icon in a ring that runs out.
#[derive(Clone, Copy)]
pub(crate) struct Status {
    pub icon: &'static str,
    pub color: UiColor,
    /// How much of it is left, 0 to 1.
    pub left: f32,
}

impl Status {
    /// Painted `size` points across around `x`, `y`.
    pub fn paint(self, p: &mut Painter, x: f32, y: f32, size: f32) {
        let s = size / 40.0;
        p.shadow(x - size * 0.5, y - size * 0.5, size, size, size * 0.5);
        p.circle(x, y, size * 0.5, PAPER);
        let track = PAPER.lerp(self.color, 0.2);
        p.arc(x, y, 17.5 * s, 1.0, track, 3.0 * s);
        p.arc(x, y, 17.5 * s, self.left, self.color, 3.0 * s);
        p.icon(self.icon, x, y, size * 0.5, self.color);
    }

    pub fn element(self, size: f32) -> Element {
        painted(size, size, move |p| {
            self.paint(p, size * 0.5, size * 0.5, size)
        })
    }
}

/// One control at the bottom of the screen: a gun, the dash or an ability.
#[derive(Default)]
pub(crate) struct Tile {
    pub key: &'static str,
    pub icon: &'static str,
    /// The word beside the key.
    pub name: Option<&'static str>,
    /// How many are left, for what runs out.
    pub count: Option<u32>,
    /// What comes back one at a time: how many are back, with the share of the
    /// one on its way, and the most there can be.
    pub charges: Option<(f32, u32)>,
    /// Seconds until it is back, shown in place of the icon.
    pub wait: f32,
    /// How far it is back, 0 to 1, while it is not all there.
    pub filled: Option<f32>,
    pub selected: bool,
    /// Not usable now.
    pub faded: bool,
}

impl Tile {
    pub fn element(self, u: f32) -> Element {
        let h = 84.0 * u;
        let width = if self.name.is_some() { 94.0 } else { 62.0 };
        let color = if self.selected { PAPER } else { INK };
        let ink = if self.faded {
            color.with_alpha(0.45)
        } else {
            color
        };
        let (filled, selected, faded) = (self.filled, self.selected, self.faded);
        let r = 8.0 * u;
        let paper = PAPER.with_alpha(if faded { 0.6 } else { 1.0 });
        // The part that is back, up from the bottom.
        let part = filled
            .filter(|share| !selected || *share < 1.0)
            .map(|share| {
                let round = CornerRadius {
                    bottom_left: r,
                    bottom_right: r,
                    ..CornerRadius::all(if share >= 1.0 { r } else { 0.0 })
                };
                filling(paper, round)
                    .height(px(h * share.clamp(0.0, 1.0)))
                    .anchor(Anchor::BottomLeft)
            });
        let back = match part {
            Some(_) if !faded => WAITING,
            None if selected => INK,
            _ => paper,
        };
        // On what is filling up, ink reads on both parts.
        let ink = if self.filled.is_some_and(|share| share < 1.0) && !faded {
            INK
        } else {
            ink
        };
        let high = if self.charges.is_some() { 28.0 } else { 38.0 };
        let mut top = row()
            .height(px(high * u))
            .gap(4.0 * u)
            .align_items(AlignItems::Center);
        top = if self.wait > 0.0 {
            // Never "0.0" while it is not back yet.
            let seconds = format!("{:.1}", (self.wait * 10.0).ceil() / 10.0);
            top.child(words(seconds, 28.0 * u, UiFont::Bold, ink))
        } else {
            top.child(icon(self.icon, (high - 4.0) * u, ink)).children(
                self.count
                    .map(|count| words(count.to_string(), 20.0 * u, UiFont::Bold, ink)),
            )
        };
        let charges = self.charges.map(|(back, most)| {
            let gap = 4.0;
            let wide = (width - 18.0 - gap * (most - 1) as f32) / most as f32;
            row()
                .gap(gap * u)
                .children((0..most).map(move |i| charge(back - i as f32, wide * u, u)))
        });
        let bottom = row()
            .gap(6.0 * u)
            .align_items(AlignItems::Center)
            .child(keycap(self.key, ink, u))
            .children(
                self.name
                    .map(|name| words(name, 15.0 * u, UiFont::Medium, ink)),
            );
        let content = column()
            .min_width(px(width * u))
            .height(px(h))
            .padding(EdgeInsets {
                left: 9.0 * u,
                right: 9.0 * u,
                top: 9.0 * u,
                bottom: 8.0 * u,
            })
            .align_items(AlignItems::Center)
            .justify_content(calyx_engine::ui::JustifyContent::SpaceBetween)
            .children([Some(top), charges, Some(bottom)].into_iter().flatten());
        stack()
            .children((!faded).then(|| shadow(r)))
            .child(filling(back, CornerRadius::all(r)))
            .children(part)
            .child(content)
    }
}

/// One charge of a tile as a bar: blue once it is back, and before
/// that amber up to the `share` that is.
fn charge(share: f32, w: f32, u: f32) -> Element {
    let color = if share >= 1.0 { BLUE } else { AMBER };
    container()
        .padding(EdgeInsets::all(2.0 * u))
        .background(INK)
        .radius(CornerRadius::all(3.5 * u))
        .child(
            progress_bar(share, color)
                .width(px(w - 4.0 * u))
                .height(px(6.0 * u))
                .background(PAPER)
                .radius(CornerRadius::all(u)),
        )
}

/// Tiles side by side.
pub(crate) fn row_of(tiles: impl IntoIterator<Item = Element>, u: f32) -> Element {
    row().gap(6.0 * u).children(tiles)
}

/// The card over a tank, its bottom at `y`: `value` over its side's colour.
pub(crate) fn meter(
    p: &mut Painter,
    x: f32,
    y: f32,
    value: String,
    ink: UiColor,
    side: UiColor,
    u: f32,
) {
    let (w, h, line) = (62.0 * u, 29.0 * u, 4.0 * u);
    let (left, top) = (x - w * 0.5, y - h);
    p.shadow(left, top, w, h, 7.0 * u);
    p.fill(left, top, w, h, side, 7.0 * u);
    let top_only = CornerRadius {
        bottom_left: 2.0 * u,
        bottom_right: 2.0 * u,
        ..CornerRadius::all(7.0 * u)
    };
    p.fill_corners(left, top, w, h - line, PAPER, top_only);
    p.middle(x, top + (h - line) * 0.5, value, 19.0 * u, ink);
}

/// The ammo of the gun in use, one pip a round, its top at `y`. While it
/// reloads the strip fills up instead.
pub(crate) fn ammo(
    p: &mut Painter,
    x: f32,
    y: f32,
    loaded: u32,
    magazine: u32,
    reload: Option<f32>,
    u: f32,
) {
    if magazine == 0 {
        return;
    }
    // Large magazines share their rounds out over a pip each.
    let pips = magazine.min(15);
    let (gap, inner, h) = (2.0 * u, 72.0 * u, 8.0 * u);
    let (left, pad) = (x - inner * 0.5, 3.0 * u);
    p.fill(
        left - pad,
        y,
        inner + 2.0 * pad,
        h + 2.0 * pad,
        INK,
        5.0 * u,
    );
    let round = 1.5 * u;
    if let Some(share) = reload {
        p.fill(left, y + pad, inner, h, GREY, round);
        p.fill(
            left,
            y + pad,
            inner * share.clamp(0.0, 1.0),
            h,
            AMBER,
            round,
        );
        return;
    }
    let w = (inner - gap * (pips - 1) as f32) / pips as f32;
    let lit = (loaded * pips).div_ceil(magazine);
    for i in 0..pips {
        let color = if i < lit { PAPER } else { GREY };
        p.fill(left + i as f32 * (w + gap), y + pad, w, h, color, round);
    }
}

/// How a hit went, for its marker and its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HitLook {
    Small,
    Hit,
    Heavy,
    Perfect,
    Knockout,
    Blocked,
}

impl HitLook {
    fn color(self) -> UiColor {
        match self {
            Self::Small | Self::Hit => WHITE,
            Self::Heavy => AMBER,
            Self::Perfect => SKY,
            Self::Knockout => UiColor::rgba(255, 92, 77, 255),
            Self::Blocked => UiColor::rgba(191, 198, 201, 255),
        }
    }
}

/// How long a marker shows, in seconds.
pub(crate) const MARKER_TIME: f32 = 0.3;

/// The four blades of a hit marker, pointing at `x`, `y`.
pub(crate) fn marker(p: &mut Painter, x: f32, y: f32, look: HitLook, age: f32, u: f32) {
    if age >= MARKER_TIME {
        return;
    }
    let opacity = ((MARKER_TIME - age) / 0.12).clamp(0.0, 1.0);
    let size = 1.5 * u * (1.0 + 0.35 * (1.0 - age / 0.09).clamp(0.0, 1.0));
    // From, to, and half as wide at each end.
    let blades: &[[f32; 4]] = match look {
        HitLook::Small | HitLook::Hit => &[[9.0, 23.0, 1.3, 2.2]],
        HitLook::Heavy => &[[8.0, 27.0, 2.0, 3.4]],
        HitLook::Perfect => &[[9.0, 23.0, 1.3, 2.2], [27.0, 29.0, 1.6, 1.6]],
        HitLook::Knockout => &[[3.0, 28.0, 2.0, 3.6]],
        HitLook::Blocked => &[[15.0, 22.0, 1.8, 1.8]],
    };
    for (grow, color) in [(1.3, INK), (0.0, look.color())] {
        for &[from, to, near, far] in blades {
            for (dx, dy) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
                let at = |along: f32, across: f32| {
                    let (along, across) = (along * size, across * size);
                    let s = std::f32::consts::FRAC_1_SQRT_2;
                    (
                        x + (along * dx - across * dy) * s,
                        y + (along * dy + across * dx) * s,
                    )
                };
                let (near, far) = (near + grow, far + grow);
                p.polygon(
                    &[
                        at(from - grow, -near),
                        at(to, -far),
                        at(to + far, 0.0),
                        at(to, far),
                        at(from - grow, near),
                    ],
                    color.with_alpha(opacity),
                );
            }
        }
    }
}

/// How long a damage number shows, in seconds.
pub(crate) const NUMBER_TIME: f32 = 0.9;

/// The damage of a hit, rising from its left end at `x`, `y`.
pub(crate) fn number(
    p: &mut Painter,
    x: f32,
    y: f32,
    look: HitLook,
    amount: f32,
    age: f32,
    u: f32,
) {
    let size = match look {
        HitLook::Small => 24.0,
        HitLook::Hit => 34.0,
        HitLook::Heavy | HitLook::Perfect => 48.0,
        HitLook::Knockout | HitLook::Blocked => return,
    };
    let color = match look {
        HitLook::Small => UiColor::rgba(217, 222, 219, 255),
        look => look.color(),
    };
    let value = format!("{:.0}", amount.max(1.0));
    popped(
        p,
        x,
        y,
        value,
        size,
        color,
        Anchor::CenterLeft,
        age,
        NUMBER_TIME,
        u,
    );
}

/// Outlined text that pops up, rises and fades within `life` seconds.
#[allow(clippy::too_many_arguments)]
pub(crate) fn popped(
    p: &mut Painter,
    x: f32,
    y: f32,
    value: impl Into<String>,
    size: f32,
    color: UiColor,
    anchor: Anchor,
    age: f32,
    life: f32,
    u: f32,
) {
    let opacity = ((life - age) / 0.3).clamp(0.0, 1.0);
    let y = y - age * 26.0 * u;
    let color = color.with_alpha(opacity);
    p.label(x, y, value, size * u, color, anchor, Some(2.5 * u));
    if let Some(PaintCommand::Text(label)) = p.commands.last_mut() {
        label.scale = 1.0 + 0.3 * (1.0 - age / 0.12).clamp(0.0, 1.0);
    }
}

/// A button of a menu, with the key that also presses it.
pub(crate) fn menu_button(
    id: &str,
    label: &str,
    key: Option<&str>,
    primary: bool,
    u: f32,
) -> Element {
    let fills = if primary {
        [INK, UiColor::rgba(58, 65, 70, 255), GREY]
    } else {
        [SAND, UiColor::rgba(214, 205, 185, 255), WAITING]
    };
    let ink = if primary { PAPER } else { INK };
    let [resting, hovered, pressed] = fills.map(|fill| StateLook::new(fill, ink, fill));
    let look = WidgetLook {
        resting,
        hovered,
        pressed,
        focused: hovered,
        selected: resting,
        disabled: resting,
        transition: Transition::NONE,
    };
    row()
        .id(id)
        .cursor(UiCursor::Hand)
        .look(look)
        .height(px(52.0 * u))
        .padding(EdgeInsets::symmetric(20.0 * u, 0.0))
        .gap(10.0 * u)
        .radius(CornerRadius::all(8.0 * u))
        .align_items(AlignItems::Center)
        .justify_content(calyx_engine::ui::JustifyContent::Center)
        .children(key.map(|key| keycap(key, ink, u).pointer_events(PointerEvents::None)))
        .child(words(label, 20.0 * u, UiFont::Medium, ink).pointer_events(PointerEvents::None))
}

/// A screen over the darkened match: `content` on a card in the middle.
pub(crate) fn screen(content: Element, width: f32, u: f32) -> Element {
    let content = content
        .width(px(width * u))
        .padding(EdgeInsets::symmetric(44.0 * u, 36.0 * u));
    calyx_engine::ui::center(card(content, 12.0 * u))
        .width(UiLength::Fill)
        .height(UiLength::Fill)
        .background(UiColor::rgba(14, 18, 16, 115))
}

/// A row of the table at the end of a match.
pub(crate) struct TableRow {
    pub name: String,
    pub values: Vec<String>,
    pub own: bool,
}

/// `rows` in groups, each beside its side's colour, under `heads`.
pub(crate) fn table(heads: &[&str], groups: Vec<(UiColor, Vec<TableRow>)>, u: f32) -> Element {
    let cells = |values: Vec<String>, size: f32, font: UiFont, h: f32| {
        values.into_iter().map(move |value| {
            words(value, size, font, INK)
                .text_anchor(Anchor::CenterRight)
                .width(px(120.0 * u))
                .height(px(h))
        })
    };
    let first = |name: String, font: UiFont, h: f32| {
        words(name, 21.0 * u, font, INK)
            .text_anchor(Anchor::CenterLeft)
            .width(UiLength::Fill)
            .height(px(h))
    };
    let head_h = 26.0 * u;
    let heads = heads.iter().map(|head| head.to_string()).collect();
    let head = row()
        .width(UiLength::Fill)
        .height(px(head_h))
        .padding(EdgeInsets::symmetric(16.0 * u, 0.0))
        .child(first(String::new(), UiFont::Medium, head_h))
        .children(cells(heads, 16.0 * u, UiFont::Medium, head_h));
    let h = LIST_ROW * u;
    column()
        .width(UiLength::Fill)
        .gap(10.0 * u)
        .child(head)
        .children(groups.into_iter().map(|(color, rows)| {
            let rows = rows.into_iter().map(|entry| {
                let font = own_font(entry.own);
                list_row(entry.own, u)
                    .child(first(entry.name, font, h))
                    .children(cells(entry.values, 21.0 * u, font, h))
            });
            striped(color, rows.collect(), u)
        }))
}

/// How high a row of a list is, in design points.
pub(crate) const LIST_ROW: f32 = 46.0;

/// The font of a list's row, bold for the player's `own`.
pub(crate) fn own_font(own: bool) -> UiFont {
    if own {
        UiFont::Bold
    } else {
        UiFont::Medium
    }
}

/// A row of a list, on sand for the player's `own`.
pub(crate) fn list_row(own: bool, u: f32) -> Element {
    row()
        .width(UiLength::Fill)
        .height(px(LIST_ROW * u))
        .padding(EdgeInsets::symmetric(16.0 * u, 0.0))
        .background(if own { SAND } else { UiColor::TRANSPARENT })
}

/// List `rows` beside a stripe in their side's colour.
pub(crate) fn striped(color: UiColor, rows: Vec<Element>, u: f32) -> Element {
    let stripe = sized_box()
        .width(px(5.0 * u))
        .height(px(LIST_ROW * u * rows.len() as f32))
        .flex_shrink(0.0)
        .background(color);
    row()
        .width(UiLength::Fill)
        .child(stripe)
        .child(column().width(UiLength::Fill).children(rows))
}

/// The head of a screen, with both sides' scores on its right.
pub(crate) fn heading(title: &str, scores: Option<[String; 2]>, u: f32) -> Element {
    let scores = scores.map(|[left, right]| {
        let (side, size, r) = ((104.0 * u, 60.0 * u), 34.0 * u, 8.0 * u);
        row()
            .child(score(left, BLUE, side, size, CornerRadius::left(r)))
            .child(score(right, RED, side, size, right_corners(r)))
    });
    row()
        .width(UiLength::Fill)
        .height(px(60.0 * u))
        .align_items(AlignItems::Center)
        .justify_content(calyx_engine::ui::JustifyContent::SpaceBetween)
        .child(words(title, 52.0 * u, UiFont::Bold, INK))
        .children(scores)
}

/// "4:12".
pub(crate) fn clock(seconds: f32) -> String {
    let seconds = seconds.max(0.0).ceil() as u32;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
