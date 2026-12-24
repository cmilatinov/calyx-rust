use crate as calyx_engine;
use crate::reflect::ReflectDefault;
use crate::utils::TypeUuid;
use calyx_engine_derive::Reflect;
use serde::{Deserialize, Serialize};

use super::element::Element;
use super::geometry::{EdgeInsets, UiPoint};
use super::text::{TextOutline, UiFont};
use super::transition::Transition;

/// RGBA color stored independently from any rendering backend.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, TypeUuid, Reflect)]
#[uuid = "79124a2c-87b6-40bb-a974-1ec15c830c70"]
#[reflect(Default)]
pub struct UiColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl UiColor {
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);
    pub const WHITE: Self = Self::rgba(255, 255, 255, 255);
    pub const BLACK: Self = Self::rgba(0, 0, 0, 255);

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub fn with_alpha(self, opacity: f32) -> Self {
        Self {
            a: ((self.a as f32) * opacity.clamp(0.0, 1.0)).round() as u8,
            ..self
        }
    }

    pub fn is_visible(self) -> bool {
        self.a > 0
    }

    /// The color `amount` of the way to `other`. Each counts by its alpha, so a
    /// color that fades in from a transparent one keeps its hue.
    pub fn lerp(self, other: Self, amount: f32) -> Self {
        let from = self.a as f32 * (1.0 - amount);
        let to = other.a as f32 * amount;
        let share = if from + to > 0.0 {
            to / (from + to)
        } else {
            amount
        };
        Self {
            r: lerp_u8(self.r, other.r, share),
            g: lerp_u8(self.g, other.g, share),
            b: lerp_u8(self.b, other.b, share),
            a: lerp_u8(self.a, other.a, amount),
        }
    }
}

/// Length unit used by layout.
///
/// A parent that fits its content counts a `Percent` or `Fill` child at the
/// size that fits the child, and the child then takes its part of the result.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, TypeUuid, Reflect)]
#[uuid = "53a35f1e-66be-446c-a1f4-84b7fe3b4b51"]
pub enum UiLength {
    /// Fits the element's content.
    #[default]
    Auto,
    Px(f32),
    /// A part, from 0 to 1, of the parent's content size.
    Percent(f32),
    /// The parent's content size less the element's margin. Along a row or a
    /// column, a share of what the other children leave.
    Fill,
}

/// Per-corner radius for rounded backgrounds and borders.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, TypeUuid, Reflect)]
#[uuid = "74660455-08dd-410b-927f-42fd97f218c8"]
#[reflect(Default)]
pub struct CornerRadius {
    pub top_left: f32,
    pub top_right: f32,
    pub bottom_right: f32,
    pub bottom_left: f32,
}

impl CornerRadius {
    pub const fn all(value: f32) -> Self {
        Self {
            top_left: value,
            top_right: value,
            bottom_right: value,
            bottom_left: value,
        }
    }

    pub const fn top(value: f32) -> Self {
        Self {
            top_left: value,
            top_right: value,
            bottom_right: 0.0,
            bottom_left: 0.0,
        }
    }

    pub const fn left(value: f32) -> Self {
        Self {
            top_left: value,
            top_right: 0.0,
            bottom_right: 0.0,
            bottom_left: value,
        }
    }

    pub const fn none() -> Self {
        Self::all(0.0)
    }

    pub fn lerp(self, other: Self, amount: f32) -> Self {
        Self {
            top_left: lerp_f32(self.top_left, other.top_left, amount),
            top_right: lerp_f32(self.top_right, other.top_right, amount),
            bottom_right: lerp_f32(self.bottom_right, other.bottom_right, amount),
            bottom_left: lerp_f32(self.bottom_left, other.bottom_left, amount),
        }
    }
}

/// Border style for UI rectangles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, TypeUuid, Reflect)]
#[uuid = "38d31f12-096e-41bf-a0ed-90fd6d5c454e"]
#[reflect(Default)]
pub struct Border {
    pub color: UiColor,
    pub width: f32,
}

impl Border {
    pub const fn none() -> Self {
        Self {
            color: UiColor::TRANSPARENT,
            width: 0.0,
        }
    }

    pub const fn solid(color: UiColor, width: f32) -> Self {
        Self { color, width }
    }

    pub fn is_visible(self) -> bool {
        self.width > 0.0 && self.color.is_visible()
    }

    pub fn lerp(self, other: Self, amount: f32) -> Self {
        Self {
            color: self.color.lerp(other.color, amount),
            width: lerp_f32(self.width, other.width, amount),
        }
    }
}

/// Screen-space fake 3D transform applied by backends that support transformed quads.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TypeUuid, Reflect)]
#[uuid = "67850a50-61f7-4eba-92f7-b9cb3f672f0f"]
#[reflect(Default)]
pub struct UiTransform {
    pub rotate_x: f32,
    pub rotate_y: f32,
    pub rotate_z: f32,
    pub scale: f32,
    pub perspective: f32,
}

impl Default for UiTransform {
    fn default() -> Self {
        Self {
            rotate_x: 0.0,
            rotate_y: 0.0,
            rotate_z: 0.0,
            scale: 1.0,
            perspective: 800.0,
        }
    }
}

impl UiTransform {
    pub fn identity() -> Self {
        Self::default()
    }

    pub fn tilt_degrees(rotate_x: f32, rotate_y: f32) -> Self {
        Self {
            rotate_x: rotate_x.to_radians(),
            rotate_y: rotate_y.to_radians(),
            ..Default::default()
        }
    }

    pub fn is_identity(self) -> bool {
        self.rotate_x.abs() < f32::EPSILON
            && self.rotate_y.abs() < f32::EPSILON
            && self.rotate_z.abs() < f32::EPSILON
            && (self.scale - 1.0).abs() < f32::EPSILON
    }

    pub fn lerp(self, other: Self, amount: f32) -> Self {
        Self {
            rotate_x: lerp_f32(self.rotate_x, other.rotate_x, amount),
            rotate_y: lerp_f32(self.rotate_y, other.rotate_y, amount),
            rotate_z: lerp_f32(self.rotate_z, other.rotate_z, amount),
            scale: lerp_f32(self.scale, other.scale, amount),
            perspective: lerp_f32(self.perspective, other.perspective, amount),
        }
    }
}

/// Whether a node participates in pointer hit testing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TypeUuid, Reflect)]
#[uuid = "c1acddbe-c29c-49bb-b1fb-a7d88b42ac7a"]
pub enum PointerEvents {
    #[default]
    Auto,
    None,
}

/// A corner, the middle of an edge or the center of a box. The same point of
/// what is placed lies there: of a child in its stack, container or grid cell,
/// or of a text in its element. In a text of several lines it also says which
/// side the lines align to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TypeUuid, Reflect)]
#[uuid = "3f0f8a52-6a0c-4f5e-9c39-6c1f4a7be2d4"]
pub enum Anchor {
    #[default]
    TopLeft,
    TopCenter,
    TopRight,
    CenterLeft,
    Center,
    CenterRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl Anchor {
    /// How far right and down the anchor is, from 0 to 1.
    pub(super) fn fraction(self) -> (f32, f32) {
        match self {
            Self::TopLeft => (0.0, 0.0),
            Self::TopCenter => (0.5, 0.0),
            Self::TopRight => (1.0, 0.0),
            Self::CenterLeft => (0.0, 0.5),
            Self::Center => (0.5, 0.5),
            Self::CenterRight => (1.0, 0.5),
            Self::BottomLeft => (0.0, 1.0),
            Self::BottomCenter => (0.5, 1.0),
            Self::BottomRight => (1.0, 1.0),
        }
    }
}

/// Alignment on a cross axis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TypeUuid, Reflect)]
#[uuid = "b321416d-aacd-4fe2-ae60-632b92e3bfca"]
pub enum AlignItems {
    #[default]
    Start,
    Center,
    End,
    /// Children without a size of their own fill the cross axis.
    Stretch,
}

/// Alignment on a main axis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TypeUuid, Reflect)]
#[uuid = "21f68979-c70b-4cb0-beaf-f2e9f6df9a33"]
pub enum JustifyContent {
    #[default]
    Start,
    Center,
    End,
    SpaceBetween,
}

/// Declares the style fields once. Each entry is a field, its type, its default
/// and the function that interpolates it: `name: Type = default => function`.
///
/// It generates [`Style`] with its defaults and [`Style::lerp`], and
/// [`StylePatch`] with one setter per field, `merge_from` and `apply_to`. The
/// same setters on [`Element`] set the field of its own style.
macro_rules! style_fields {
    ($($field:ident: $ty:ident = $default:expr => $lerp:path;)*) => {
        /// Fully resolved UI style.
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TypeUuid, Reflect)]
        #[uuid = "b9af0caa-5d30-4d6c-9240-68e4b1f4d9d0"]
        #[reflect(Default)]
        pub struct Style {
            $(pub $field: $ty,)*
        }

        impl Default for Style {
            fn default() -> Self {
                Self {
                    $($field: $default,)*
                }
            }
        }

        impl Style {
            /// The style `amount` of the way from `from` to `to`. A value with
            /// nothing in between is already that of `to`.
            pub fn lerp(from: &Self, to: &Self, amount: f32) -> Self {
                let amount = amount.clamp(0.0, 1.0);
                Self {
                    $($field: $lerp(from.$field, to.$field, amount),)*
                }
            }
        }

        /// Sparse style override used for inline styles and state styles.
        #[derive(Clone, Debug, Default, PartialEq)]
        pub struct StylePatch {
            $(pub $field: Option<$ty>,)*
        }

        impl StylePatch {
            /// Takes over every field `other` sets.
            pub fn merge_from(&mut self, other: StylePatch) {
                $(self.$field = other.$field.or(self.$field);)*
            }

            /// Writes every field this patch sets to `style`.
            pub fn apply_to(&self, style: &mut Style) {
                $(if let Some(value) = self.$field {
                    style.$field = value;
                })*
            }

            $(#[inline]
            pub fn $field(mut self, value: $ty) -> Self {
                self.$field = Some(value);
                self
            })*
        }

        // Inlined, as a call otherwise copies the whole element in and out.
        impl Element {
            $(#[inline]
            pub fn $field(mut self, value: $ty) -> Self {
                self.style.$field = Some(value);
                self
            })*
        }
    };
}

style_fields! {
    width: UiLength = UiLength::Auto => lerp_length;
    height: UiLength = UiLength::Auto => lerp_length;
    min_width: UiLength = UiLength::Auto => lerp_length;
    min_height: UiLength = UiLength::Auto => lerp_length;
    max_width: UiLength = UiLength::Auto => lerp_length;
    max_height: UiLength = UiLength::Auto => lerp_length;
    margin: EdgeInsets = EdgeInsets::ZERO => lerp_edge_insets;
    padding: EdgeInsets = EdgeInsets::ZERO => lerp_edge_insets;
    gap: f32 = 0.0 => lerp_f32;
    line_gap: f32 = 0.0 => lerp_f32;
    anchor: Anchor = Anchor::TopLeft => take_end;
    offset: UiPoint = UiPoint::ZERO => lerp_point;
    background: UiColor = UiColor::TRANSPARENT => UiColor::lerp;
    text_color: UiColor = UiColor::WHITE => UiColor::lerp;
    border: Border = Border::none() => Border::lerp;
    radius: CornerRadius = CornerRadius::none() => CornerRadius::lerp;
    opacity: f32 = 1.0 => lerp_f32;
    font: UiFont = UiFont::default() => take_end;
    font_size: f32 = 16.0 => lerp_f32;
    text_anchor: Anchor = Anchor::TopLeft => take_end;
    text_wrap: bool = false => take_end;
    text_outline: TextOutline = TextOutline::none() => TextOutline::lerp;
    pointer_events: PointerEvents = PointerEvents::Auto => take_end;
    flex_grow: f32 = 0.0 => lerp_f32;
    flex_shrink: f32 = 1.0 => lerp_f32;
    flex_basis: UiLength = UiLength::Auto => lerp_length;
    align_items: AlignItems = AlignItems::Start => take_end;
    justify_content: JustifyContent = JustifyContent::Start => take_end;
    clip: bool = false => take_end;
    transform: UiTransform = UiTransform::identity() => UiTransform::lerp;
    transition: Transition = Transition::NONE => take_end;
}

impl Style {
    /// Takes over the fields of `other` that the layout does not read. A field
    /// missing here is laid out again whenever a transition changes it.
    pub(super) fn take_paint_from(&mut self, other: &Self) {
        self.background = other.background;
        self.text_color = other.text_color;
        self.border = other.border;
        self.radius = other.radius;
        self.opacity = other.opacity;
        self.text_outline = other.text_outline;
        self.transform = other.transform;
        self.transition = other.transition;
    }

    /// Whether an element takes the same space in this style as in `other`.
    pub(super) fn lays_out_like(&self, other: &Self) -> bool {
        let mut painted = other.clone();
        painted.take_paint_from(self);
        painted == *self
    }
}

pub(super) fn lerp_f32(from: f32, to: f32, amount: f32) -> f32 {
    from + (to - from) * amount
}

fn lerp_u8(from: u8, to: u8, amount: f32) -> u8 {
    lerp_f32(from as f32, to as f32, amount)
        .round()
        .clamp(0.0, 255.0) as u8
}

pub(super) fn lerp_point(from: UiPoint, to: UiPoint, amount: f32) -> UiPoint {
    UiPoint::new(
        lerp_f32(from.x, to.x, amount),
        lerp_f32(from.y, to.y, amount),
    )
}

fn lerp_edge_insets(from: EdgeInsets, to: EdgeInsets, amount: f32) -> EdgeInsets {
    EdgeInsets {
        top: lerp_f32(from.top, to.top, amount),
        right: lerp_f32(from.right, to.right, amount),
        bottom: lerp_f32(from.bottom, to.bottom, amount),
        left: lerp_f32(from.left, to.left, amount),
    }
}

/// Lengths in the same unit blend. There is nothing between two units, or
/// between a number and what fits or fills.
fn lerp_length(from: UiLength, to: UiLength, amount: f32) -> UiLength {
    match (from, to) {
        (UiLength::Px(from), UiLength::Px(to)) => UiLength::Px(lerp_f32(from, to, amount)),
        (UiLength::Percent(from), UiLength::Percent(to)) => {
            UiLength::Percent(lerp_f32(from, to, amount))
        }
        _ => to,
    }
}

/// For values with nothing in between: `to` from the start.
fn take_end<T>(_from: T, to: T, _amount: f32) -> T {
    to
}

#[cfg(test)]
mod tests;
