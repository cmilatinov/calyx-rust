//! The playground's icons: white strokes drawn into textures when it starts, so
//! that it needs no asset files.

use std::collections::HashMap;

use eframe::egui;

/// The pixels along a side of an icon.
const SIDE: usize = 64;
/// Half the width of a stroke, as a share of the side.
const STROKE: f32 = 0.06;

/// A stroke between two points, `x` then `y`, from 0 to 1.
type Stroke = [f32; 4];

const ICONS: [(&str, &[Stroke]); 6] = [
    (
        "play",
        &[
            [0.3, 0.2, 0.3, 0.8],
            [0.3, 0.2, 0.8, 0.5],
            [0.3, 0.8, 0.8, 0.5],
        ],
    ),
    (
        "close",
        &[[0.25, 0.25, 0.75, 0.75], [0.25, 0.75, 0.75, 0.25]],
    ),
    (
        "check",
        &[[0.2, 0.55, 0.42, 0.76], [0.42, 0.76, 0.82, 0.28]],
    ),
    (
        "search",
        &[
            [0.42, 0.18, 0.59, 0.25],
            [0.59, 0.25, 0.66, 0.42],
            [0.66, 0.42, 0.59, 0.59],
            [0.59, 0.59, 0.42, 0.66],
            [0.42, 0.66, 0.25, 0.59],
            [0.25, 0.59, 0.18, 0.42],
            [0.18, 0.42, 0.25, 0.25],
            [0.25, 0.25, 0.42, 0.18],
            [0.59, 0.59, 0.84, 0.84],
        ],
    ),
    (
        "refresh",
        &[
            [0.2, 0.35, 0.8, 0.35],
            [0.8, 0.35, 0.64, 0.2],
            [0.2, 0.65, 0.8, 0.65],
            [0.2, 0.65, 0.36, 0.8],
        ],
    ),
    (
        "flag",
        &[
            [0.28, 0.15, 0.28, 0.88],
            [0.28, 0.18, 0.8, 0.35],
            [0.8, 0.35, 0.28, 0.54],
        ],
    ),
];

/// The textures by the names pages give to `image` and `icon_button`.
pub struct Icons(HashMap<&'static str, egui::TextureHandle>);

impl Icons {
    pub fn load(ctx: &egui::Context) -> Self {
        let load = |(name, strokes)| {
            let options = egui::TextureOptions::LINEAR;
            (name, ctx.load_texture(name, draw(strokes), options))
        };
        Self(ICONS.into_iter().map(load).collect())
    }

    pub fn texture(&self, name: &str) -> egui::TextureId {
        self.0[name].id()
    }
}

fn draw(strokes: &[Stroke]) -> egui::ColorImage {
    let pixel = |index: usize| {
        let at = |pixel: usize| (pixel as f32 + 0.5) / SIDE as f32;
        let point = egui::pos2(at(index % SIDE), at(index / SIDE));
        let distance = strokes
            .iter()
            .map(|stroke| distance(point, stroke))
            .fold(f32::INFINITY, f32::min);
        let coverage = (STROKE - distance) * SIDE as f32 + 0.5;
        egui::Color32::from_white_alpha((coverage.clamp(0.0, 1.0) * 255.0) as u8)
    };
    egui::ColorImage {
        size: [SIDE, SIDE],
        pixels: (0..SIDE * SIDE).map(pixel).collect(),
    }
}

fn distance(point: egui::Pos2, &[x0, y0, x1, y1]: &Stroke) -> f32 {
    let (start, end) = (egui::pos2(x0, y0), egui::pos2(x1, y1));
    let along = (point - start).dot(end - start) / (end - start).length_sq();
    point.distance(start + (end - start) * along.clamp(0.0, 1.0))
}
