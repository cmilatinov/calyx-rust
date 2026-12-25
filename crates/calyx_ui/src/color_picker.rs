//! The color picker: a popover with an area for the saturation and the brightness, a
//! bar for the hue, one for the alpha, and the hex value.

use super::color_field::color_swatch;
use super::context::UiContext;
use super::element::Element;
use super::gamepad::GamepadDirection;
use super::geometry::{EdgeInsets, UiPoint, UiRect, UiSize};
use super::gradient::RoundedBox;
use super::layout::LayoutNode;
use super::paint::PaintCommand;
use super::popover::Popover;
use super::style::{Border, CornerRadius, Style, UiColor, UiLength};
use super::text_field::{TextField, TextFieldWidget};
use super::theme::WidgetKind;
use super::widgets::{ElementId, UiLayoutKind, UiWidget};

/// The width of the picker's parts, and the heights of the area and of a bar, in font
/// sizes.
const WIDTH: f32 = 17.0;
const AREA_HEIGHT: f32 = 11.0;
const BAR_HEIGHT: f32 = 1.1;
/// The diameter of the ring that marks the color in the area, in font sizes.
const AREA_THUMB: f32 = 1.0;
/// The width of that ring, and of the dark line around it.
const THUMB_RING: f32 = 2.0;
const THUMB_EDGE: f32 = 1.0;
const THUMB_EDGE_COLOR: UiColor = UiColor::rgba(0, 0, 0, 130);
/// The cells of the gradients. In the area colors do not blend evenly, so it has more.
/// A bar of hues has two for each of the six colors in it.
const AREA_CELLS: usize = 32;
const BAR_CELLS: usize = 12;
/// The part of a side that an arrow key moves a color.
const KEY_STEP: f32 = 0.02;

/// A color as the picker shows it. All values go from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Hsv {
    pub(crate) hue: f32,
    pub(crate) saturation: f32,
    pub(crate) value: f32,
}

impl Hsv {
    /// `color`, with the hue and the saturation of `before` where the color has none.
    pub(super) fn of(color: UiColor, before: Option<Self>) -> Self {
        let [r, g, b] = [color.r, color.g, color.b].map(f32::from);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let range = max - min;
        let hue = if range == 0.0 {
            before.map_or(0.0, |before| before.hue)
        } else {
            let sixth = if max == r {
                ((g - b) / range).rem_euclid(6.0)
            } else if max == g {
                (b - r) / range + 2.0
            } else {
                (r - g) / range + 4.0
            };
            sixth / 6.0
        };
        Self {
            hue,
            saturation: if max == 0.0 {
                before.map_or(0.0, |before| before.saturation)
            } else {
                range / max
            },
            value: max / 255.0,
        }
    }

    pub(super) fn color(self, alpha: u8) -> UiColor {
        let part = |shift: f32| {
            let place = (self.hue * 6.0 + shift).rem_euclid(6.0);
            let strength = place.min(4.0 - place).clamp(0.0, 1.0);
            let part = self.value * (1.0 - self.saturation * strength);
            (part * 255.0).round() as u8
        };
        UiColor::rgba(part(5.0), part(3.0), part(1.0), alpha)
    }
}

/// `color` as `#RRGGBB`, or `#RRGGBBAA` when it is not opaque.
pub(super) fn format_hex(color: UiColor) -> String {
    let UiColor { r, g, b, a } = color;
    if a == u8::MAX {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}

/// The color of three, six or eight hex digits, with or without `#`. Without digits
/// for the alpha it is `alpha`.
fn parse_hex(text: &str, alpha: u8) -> Option<UiColor> {
    let digits = text.trim().trim_start_matches('#');
    if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    let number = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        3 => {
            let digit = |shift: u32| ((number >> shift) & 0xf) as u8 * 0x11;
            Some(UiColor::rgba(digit(8), digit(4), digit(0), alpha))
        }
        6 => {
            let [_, r, g, b] = number.to_be_bytes();
            Some(UiColor::rgba(r, g, b, alpha))
        }
        8 => {
            let [r, g, b, a] = number.to_be_bytes();
            Some(UiColor::rgba(r, g, b, a))
        }
        _ => None,
    }
}

/// A [`Popover`] in which the player picks a color, for as long as the game builds it.
/// It opens beside the element it is a child of, such as a
/// [`ColorField`](super::ColorField), and asks to be closed as any popover does.
///
/// `Input::hud_color` reports the color while the player changes it, and
/// `Input::hud_edit_ended` when they let go. The arrows move the part that visibly
/// holds focus. Escape during a drag brings back the color from before it.
///
/// The runtime remembers the hue of a grey and of black, which such a color itself
/// does not have.
pub struct ColorPicker {
    id: ElementId,
    color: UiColor,
    has_alpha: bool,
}

impl ColorPicker {
    pub fn new(id: impl Into<ElementId>, color: UiColor) -> Self {
        Self {
            id: id.into(),
            color,
            has_alpha: true,
        }
    }

    /// Whether the player can change the alpha, which they can unless this says
    /// otherwise.
    pub fn alpha(mut self, value: bool) -> Self {
        self.has_alpha = value;
        self
    }

    /// The picker as an element, to add to the one it opens from.
    pub fn build(self, ui: &UiContext) -> Element {
        let theme = ui.theme();
        let font_size = theme.text.body.size;
        let Self {
            id,
            color,
            has_alpha,
        } = self;
        let edit = ui.memory().color_edit(&id, color);
        let widget = |part| ColorPartWidget {
            picker: id.clone(),
            part,
            color,
            hsv: edit.hsv,
            has_alpha,
            text: None,
        };
        let part = |part, name: &str, height: f32| {
            Element::new(widget(part))
                .kind(WidgetKind::ColorPart)
                .id(format!("{}-{name}", id.as_str()))
                .width(UiLength::Px(font_size * WIDTH))
                .height(UiLength::Px(font_size * height))
        };
        let bar = |of, name| {
            let round = CornerRadius::all(0.5 * font_size * BAR_HEIGHT);
            part(of, name, BAR_HEIGHT).radius(round)
        };
        let shown = if has_alpha { color } else { opaque(color) };
        let hex = TextField::new(format!("{}-hex", id.as_str()), format_hex(shown))
            .leading(color_swatch(shown))
            .single_value()
            .build_as(WidgetKind::TextField, |text| ColorPartWidget {
                text: Some(text),
                ..widget(ColorPart::Hex)
            })
            .width(UiLength::Px(font_size * WIDTH));
        Popover::new(id.clone())
            .build()
            .child(part(ColorPart::Area, "area", AREA_HEIGHT))
            .child(bar(ColorPart::Hue, "hue"))
            .children(has_alpha.then(|| bar(ColorPart::Alpha, "alpha")))
            .child(hex)
    }
}

fn opaque(color: UiColor) -> UiColor {
    UiColor {
        a: u8::MAX,
        ..color
    }
}

/// What the runtime keeps of the color that a picker shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ColorEdit {
    pub(crate) picker: ElementId,
    pub(crate) hsv: Hsv,
    pub(crate) color: UiColor,
}

/// What a part of a color picker changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorPart {
    /// The saturation to the right, and the brightness upwards.
    Area,
    Hue,
    Alpha,
    /// The text field with the hex value.
    Hex,
}

/// The widget of each part of a [`ColorPicker`].
#[derive(Clone, Debug)]
pub struct ColorPartWidget {
    pub picker: ElementId,
    pub part: ColorPart,
    /// The color the game built the picker with.
    pub color: UiColor,
    hsv: Hsv,
    has_alpha: bool,
    /// Only the hex value has one.
    text: Option<TextFieldWidget>,
}

impl ColorPartWidget {
    /// The color as the picker shows it.
    pub(super) fn edit(&self) -> ColorEdit {
        ColorEdit {
            picker: self.picker.clone(),
            hsv: self.hsv,
            color: self.color,
        }
    }

    /// Where the middle of the thumb can be.
    fn track(&self, node: &LayoutNode) -> UiRect {
        let rect = node.rect;
        let end = match self.part {
            ColorPart::Area | ColorPart::Hex => 0.0,
            ColorPart::Hue | ColorPart::Alpha => 0.5 * rect.height().min(rect.width()),
        };
        rect.inset(EdgeInsets::symmetric(end, 0.0))
    }

    /// The place of `edit` on the track, from 0 to 1 along each side.
    fn place(&self, edit: &ColorEdit) -> UiPoint {
        match self.part {
            ColorPart::Area => UiPoint::new(edit.hsv.saturation, 1.0 - edit.hsv.value),
            ColorPart::Hue => UiPoint::new(edit.hsv.hue, 0.5),
            ColorPart::Alpha => UiPoint::new(f32::from(edit.color.a) / 255.0, 0.5),
            ColorPart::Hex => UiPoint::ZERO,
        }
    }

    /// Changes `edit` to what lies at `place`.
    fn put(&self, edit: &mut ColorEdit, place: UiPoint) {
        let (x, y) = (place.x.clamp(0.0, 1.0), place.y.clamp(0.0, 1.0));
        match self.part {
            ColorPart::Area => {
                edit.hsv.saturation = x;
                edit.hsv.value = 1.0 - y;
            }
            ColorPart::Hue => edit.hsv.hue = x,
            ColorPart::Alpha => edit.color.a = (x * 255.0).round() as u8,
            ColorPart::Hex => return,
        }
        edit.color = edit.hsv.color(edit.color.a);
    }

    /// Changes `edit` to what lies under the pointer at `point`.
    pub(super) fn pick(&self, edit: &mut ColorEdit, node: &LayoutNode, point: UiPoint) {
        let track = self.track(node);
        let part = |from: f32, length: f32| from / length.max(f32::EPSILON);
        let place = UiPoint::new(
            part(point.x - track.min.x, track.width()),
            part(point.y - track.min.y, track.height()),
        );
        self.put(edit, place);
    }

    /// Moves the thumb one step in `direction`, and returns whether it was not at the
    /// end. `None` when the part does not go that way.
    pub(super) fn step(&self, edit: &mut ColorEdit, direction: GamepadDirection) -> Option<bool> {
        let (x, y) = match direction {
            GamepadDirection::Left => (-KEY_STEP, 0.0),
            GamepadDirection::Right => (KEY_STEP, 0.0),
            GamepadDirection::Up => (0.0, -KEY_STEP),
            GamepadDirection::Down => (0.0, KEY_STEP),
        };
        let both_ways = self.part == ColorPart::Area;
        if self.part == ColorPart::Hex || (y != 0.0 && !both_ways) {
            return None;
        }
        let before = self.place(edit);
        self.put(edit, UiPoint::new(before.x + x, before.y + y));
        Some(self.place(edit) != before)
    }

    /// Changes `edit` to the hex value `text`, if it is one.
    pub(super) fn type_hex(&self, edit: &mut ColorEdit, text: &str) -> bool {
        let Some(mut color) = parse_hex(text, edit.color.a) else {
            return false;
        };
        if !self.has_alpha {
            color.a = edit.color.a;
        }
        edit.hsv = Hsv::of(color, Some(edit.hsv));
        edit.color = color;
        true
    }

    fn gradient(&self, node: &LayoutNode, opacity: f32) -> PaintCommand {
        let (rect, track) = (node.rect, self.track(node));
        let shape = RoundedBox::of(node);
        // The ends of a bar, where the thumb does not go, have the color of its end.
        let along = |place: UiPoint| {
            let x = rect.min.x + place.x * rect.width();
            ((x - track.min.x) / track.width().max(f32::EPSILON)).clamp(0.0, 1.0)
        };
        let shown = |hsv: Hsv| hsv.color(u8::MAX).with_alpha(opacity);
        match self.part {
            ColorPart::Area => shape.gradient(AREA_CELLS, AREA_CELLS, |place| {
                shown(Hsv {
                    saturation: place.x,
                    value: 1.0 - place.y,
                    ..self.hsv
                })
            }),
            ColorPart::Hue => shape.gradient(BAR_CELLS * 4, 1, |place| {
                shown(Hsv {
                    hue: along(place),
                    saturation: 1.0,
                    value: 1.0,
                })
            }),
            ColorPart::Alpha | ColorPart::Hex => shape.gradient(BAR_CELLS * 4, 1, |place| {
                opaque(self.color).with_alpha(along(place) * opacity)
            }),
        }
    }

    fn thumb(&self, node: &LayoutNode) -> UiRect {
        let track = self.track(node);
        let place = self.place(&self.edit());
        let middle = UiPoint::new(
            track.min.x + place.x * track.width(),
            track.min.y + place.y * track.height(),
        );
        let side = match self.part {
            ColorPart::Area => node.style.font_size * AREA_THUMB,
            _ => track.height(),
        };
        let min = UiPoint::new(middle.x - 0.5 * side, middle.y - 0.5 * side);
        UiRect::from_min_size(min, UiSize::new(side, side))
    }
}

impl UiWidget for ColorPartWidget {
    fn layout_kind(&self) -> UiLayoutKind {
        let text = self.text.as_ref();
        text.map_or(UiLayoutKind::Leaf, |text| text.layout_kind())
    }

    fn content_size(&self, ui: &UiContext, style: &Style, max: UiSize) -> UiSize {
        let text = self.text.as_ref();
        text.map_or(UiSize::ZERO, |text| text.content_size(ui, style, max))
    }

    fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
        if let Some(text) = &self.text {
            return text.paint(node, commands);
        }
        let (rect, radius, opacity) = (node.rect, node.style.radius, node.style.opacity);
        if self.part == ColorPart::Alpha {
            let square = (rect.height() * 0.5).max(1.0);
            commands.push(RoundedBox::of(node).checkerboard(square));
        }
        commands.push(self.gradient(node, opacity));
        let mut border = node.style.border;
        border.color = border.color.with_alpha(opacity);
        commands.push(PaintCommand::StrokeRect {
            rect,
            border,
            radius,
        });
        let thumb = self.thumb(node);
        let fill = match self.part {
            ColorPart::Hue => Hsv {
                saturation: 1.0,
                value: 1.0,
                ..self.hsv
            }
            .color(u8::MAX),
            _ => opaque(self.color),
        };
        let round = |rect: UiRect| CornerRadius::all(0.5 * rect.height());
        commands.push(PaintCommand::FillRect {
            rect: thumb.inset(EdgeInsets::all(THUMB_EDGE)),
            color: fill.with_alpha(opacity),
            radius: round(thumb),
        });
        let ring = thumb.inset(EdgeInsets::all(THUMB_EDGE));
        for (rect, color, width) in [
            (thumb, THUMB_EDGE_COLOR, THUMB_EDGE),
            (ring, UiColor::WHITE, THUMB_RING),
        ] {
            commands.push(PaintCommand::StrokeRect {
                rect,
                border: Border::solid(color.with_alpha(opacity), width),
                radius: round(rect),
            });
        }
    }

    fn text_field(&self) -> Option<&TextFieldWidget> {
        self.text.as_ref()
    }

    fn color_part(&self) -> Option<&ColorPartWidget> {
        Some(self)
    }
}

#[cfg(test)]
mod tests;
