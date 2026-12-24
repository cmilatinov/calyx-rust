use crate as calyx_engine;
use crate::reflect::ReflectDefault;
use crate::utils::TypeUuid;
use calyx_engine_derive::impl_reflect_value;
use serde::{Deserialize, Serialize};

/// An authored colour of a component or asset: 8-bit sRGB red, green and
/// blue, premultiplied by a linear alpha.
///
/// It is serialized as its four premultiplied bytes, `[r, g, b, a]`. Alpha
/// multiplies the channels in linear space, before they are encoded as sRGB.
///
/// The runtime UI has its own [`UiColor`](crate::ui::UiColor), which is not
/// premultiplied and is serialized as named channels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TypeUuid)]
#[uuid = "38318a5b-5df9-410e-ae5e-e07ade73f823"]
pub struct Color([u8; 4]);

impl_reflect_value!(Color(Default));

impl Color {
    pub const TRANSPARENT: Self = Self::from_rgba_premultiplied(0, 0, 0, 0);
    pub const BLACK: Self = Self::from_rgb(0, 0, 0);
    pub const WHITE: Self = Self::from_rgb(255, 255, 255);
    pub const RED: Self = Self::from_rgb(255, 0, 0);
    pub const GREEN: Self = Self::from_rgb(0, 255, 0);
    pub const BLUE: Self = Self::from_rgb(0, 0, 255);

    /// An opaque colour, from sRGB bytes.
    pub const fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        Self([r, g, b, 255])
    }

    /// A colour from the premultiplied bytes it stores.
    pub const fn from_rgba_premultiplied(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self([r, g, b, a])
    }

    /// A colour from sRGB bytes that are not multiplied by `a`.
    pub fn from_rgba_unmultiplied(r: u8, g: u8, b: u8, a: u8) -> Self {
        let alpha = f32::from(a) / 255.0;
        let [r, g, b] =
            [r, g, b].map(|channel| srgb_from_linear(linear_from_srgb(channel) * alpha));
        Self([r, g, b, a])
    }

    /// The nearest colour to premultiplied linear RGBA, each channel clamped
    /// to `0..=1`.
    pub fn from_linear([r, g, b, a]: [f32; 4]) -> Self {
        Self([
            srgb_from_linear(r),
            srgb_from_linear(g),
            srgb_from_linear(b),
            round_to_byte(a * 255.0),
        ])
    }

    /// Premultiplied red.
    pub const fn r(self) -> u8 {
        self.0[0]
    }

    /// Premultiplied green.
    pub const fn g(self) -> u8 {
        self.0[1]
    }

    /// Premultiplied blue.
    pub const fn b(self) -> u8 {
        self.0[2]
    }

    /// Linear alpha.
    pub const fn a(self) -> u8 {
        self.0[3]
    }

    /// The premultiplied bytes.
    pub const fn to_array(self) -> [u8; 4] {
        self.0
    }

    /// Premultiplied linear RGBA in `0..=1`.
    pub fn to_linear(self) -> [f32; 4] {
        let [r, g, b, a] = self.0;
        [
            linear_from_srgb(r),
            linear_from_srgb(g),
            linear_from_srgb(b),
            f32::from(a) / 255.0,
        ]
    }

    /// The premultiplied bytes over 255, still encoded as sRGB.
    pub fn to_normalized(self) -> [f32; 4] {
        self.0.map(|channel| f32::from(channel) / 255.0)
    }

    /// sRGB bytes that are not multiplied by alpha. A colour with no alpha
    /// keeps its bytes.
    pub fn to_unmultiplied(self) -> [u8; 4] {
        if self.a() == 0 {
            return self.0;
        }
        let [r, g, b, a] = self.to_linear();
        let [r, g, b] = [r, g, b].map(|channel| srgb_from_linear(channel / a));
        [r, g, b, self.a()]
    }
}

/// The linear value in `0..=1` of an sRGB byte.
fn linear_from_srgb(channel: u8) -> f32 {
    if channel <= 10 {
        f32::from(channel) / 3294.6
    } else {
        ((f32::from(channel) + 14.025) / 269.025).powf(2.4)
    }
}

/// The nearest sRGB byte to a linear value, clamped to `0..=1`.
fn srgb_from_linear(value: f32) -> u8 {
    if value <= 0.003_130_8 {
        round_to_byte(3294.6 * value)
    } else {
        round_to_byte(269.025 * value.powf(1.0 / 2.4) - 14.025)
    }
}

fn round_to_byte(value: f32) -> u8 {
    // A float to integer cast saturates.
    (value + 0.5) as u8
}

#[cfg(test)]
mod tests;
