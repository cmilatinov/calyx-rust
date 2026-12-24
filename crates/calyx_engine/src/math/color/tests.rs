//! Saved scenes hold the bytes `egui::Color32` wrote, and their looks came
//! from its conversions, so these tests hold `Color` to both.

use egui::{Color32, Rgba};

use super::*;

/// Every premultiplied byte with every alpha. The channels convert apart from
/// each other, so each of the three takes a different byte.
fn every_channel_and_alpha() -> impl Iterator<Item = [u8; 4]> {
    (0..=255u8).flat_map(|value| {
        (0..=255u8).map(move |alpha| [value, 255 - value, value.wrapping_add(85), alpha])
    })
}

fn color(bytes: [u8; 4]) -> Color {
    let [r, g, b, a] = bytes;
    Color::from_rgba_premultiplied(r, g, b, a)
}

fn egui_color([r, g, b, a]: [u8; 4]) -> Color32 {
    Color32::from_rgba_premultiplied(r, g, b, a)
}

#[test]
fn a_color_serializes_to_the_bytes_of_the_egui_color() {
    for (bytes, json) in [
        ([255, 227, 194, 255], "[255,227,194,255]"),
        ([90, 42, 0, 90], "[90,42,0,90]"),
        // An additive colour: light with no alpha.
        ([80, 30, 10, 0], "[80,30,10,0]"),
    ] {
        assert_eq!(serde_json::to_string(&color(bytes)).unwrap(), json);
        assert_eq!(serde_json::to_string(&egui_color(bytes)).unwrap(), json);
        assert_eq!(serde_json::from_str::<Color>(json).unwrap(), color(bytes));
    }
}

#[test]
fn an_unmultiplied_color_stores_the_bytes_of_the_egui_color() {
    for [r, g, b, a] in every_channel_and_alpha() {
        assert_eq!(
            Color::from_rgba_unmultiplied(r, g, b, a).to_array(),
            Color32::from_rgba_unmultiplied(r, g, b, a).to_array(),
            "{:?}",
            [r, g, b, a]
        );
    }
}

#[test]
fn conversions_match_the_egui_color() {
    for bytes in every_channel_and_alpha() {
        let (color, egui) = (color(bytes), egui_color(bytes));
        assert_eq!(color.to_linear(), Rgba::from(egui).to_array(), "{bytes:?}");
        assert_eq!(
            color.to_normalized(),
            egui.to_normalized_gamma_f32(),
            "{bytes:?}"
        );
        assert_eq!(
            color.to_unmultiplied(),
            egui.to_srgba_unmultiplied(),
            "{bytes:?}"
        );
        assert_eq!(Color::from_linear(color.to_linear()), color);
    }
}

#[test]
fn a_linear_color_rounds_and_clamps_as_the_egui_color() {
    for step in -100..=1100 {
        let value = step as f32 / 1000.0;
        let linear = [value, value * 0.01, 1.0 - value, value];
        let [r, g, b, a] = linear;
        assert_eq!(
            Color::from_linear(linear).to_array(),
            Color32::from(Rgba::from_rgba_premultiplied(r, g, b, a)).to_array(),
            "{linear:?}"
        );
    }
}
