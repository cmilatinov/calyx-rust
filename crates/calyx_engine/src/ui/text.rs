use crate as calyx_engine;
use crate::reflect::ReflectDefault;
use crate::utils::TypeUuid;
use calyx_engine_derive::Reflect;
use serde::{Deserialize, Serialize};

use super::{UiColor, UiPoint};

/// Bundled HUD faces. These select actual font files, never simulated weight or slant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TypeUuid, Reflect)]
#[uuid = "be2201df-2cc2-4969-9327-f3f22e3008a4"]
pub enum UiFont {
    Regular,
    Medium,
    #[default]
    Bold,
    BoldItalic,
}

/// The point of a text that sits at its position. In a text of several lines, it also says which
/// side the lines align to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TypeUuid, Reflect)]
#[uuid = "a2ceb15c-08b3-4a8a-acde-0e7ccadd6ca8"]
pub enum TextAnchor {
    #[default]
    TopLeft,
    TopCenter,
    TopRight,
    CenterLeft,
    Center,
    CenterRight,
}

impl TextAnchor {
    /// How far right and down the anchor is in a text or a box, from 0 to 1.
    pub(super) fn fraction(self) -> (f32, f32) {
        match self {
            Self::TopLeft => (0.0, 0.0),
            Self::TopCenter => (0.5, 0.0),
            Self::TopRight => (1.0, 0.0),
            Self::CenterLeft => (0.0, 0.5),
            Self::Center => (0.5, 0.5),
            Self::CenterRight => (1.0, 0.5),
        }
    }
}

/// An outline is a dilation of the glyph coverage mask in logical pixels. It lies outside the
/// text's measured size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, TypeUuid, Reflect)]
#[uuid = "5e2e5704-a477-44ae-b966-40e1922ec869"]
#[reflect(Default)]
pub struct TextOutline {
    pub width: f32,
    pub color: UiColor,
}

impl TextOutline {
    pub const fn none() -> Self {
        Self {
            width: 0.0,
            color: UiColor::TRANSPARENT,
        }
    }

    pub const fn solid(color: UiColor, width: f32) -> Self {
        Self { width, color }
    }

    pub fn is_visible(self) -> bool {
        self.width.is_finite() && self.width > 0.0 && self.color.is_visible()
    }

    pub fn lerp(self, other: Self, amount: f32) -> Self {
        Self {
            width: self.width + (other.width - self.width) * amount,
            color: self.color.lerp(other.color, amount),
        }
    }
}

/// A text for the backend to lay out and paint. Every line break in it starts a new line.
#[derive(Clone, Debug, PartialEq)]
pub struct PaintText {
    /// Where the text's `anchor` is.
    pub position: UiPoint,
    pub text: String,
    pub font: UiFont,
    pub font_size: f32,
    /// Visual animation scale around the anchor; outlined glyph masks remain reusable.
    pub scale: f32,
    pub color: UiColor,
    pub anchor: TextAnchor,
    pub max_width: Option<f32>,
    /// What happens to a text wider than `max_width`: it wraps onto more lines, or it is cut to
    /// one line that ends in an ellipsis.
    pub wrap: bool,
    pub outline: TextOutline,
}
