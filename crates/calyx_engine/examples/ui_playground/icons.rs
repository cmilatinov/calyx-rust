//! The playground's icons: white strokes drawn into textures when it starts, so
//! that it needs no asset files.

use std::collections::HashMap;

use eframe::egui;

/// The pixels along a side of an icon.
const SIDE: usize = 48;
/// Half the width of a stroke, as a share of the side.
const STROKE: f32 = 0.043;
/// The corner radius of a box, as a share of the side.
const CORNER: f32 = 0.08;

/// A part of an icon, in shares of its side from the top left.
enum Shape {
    /// A stroke between two points, `x` then `y`.
    Line([f32; 4]),
    /// The outline of a rounded box: its left, top, right and bottom.
    Box([f32; 4]),
    /// The outline of a circle: its middle and its radius.
    Ring([f32; 3]),
    /// A filled circle: its middle and its radius.
    Dot([f32; 3]),
}

use Shape::{Box as Frame, Dot, Line, Ring};

const ICONS: &[(&str, &[Shape])] = &[
    (
        "play",
        &[
            Line([0.3, 0.2, 0.3, 0.8]),
            Line([0.3, 0.2, 0.8, 0.5]),
            Line([0.3, 0.8, 0.8, 0.5]),
        ],
    ),
    (
        "close",
        &[
            Line([0.25, 0.25, 0.75, 0.75]),
            Line([0.25, 0.75, 0.75, 0.25]),
        ],
    ),
    (
        "check",
        &[
            Line([0.2, 0.55, 0.42, 0.76]),
            Line([0.42, 0.76, 0.82, 0.28]),
        ],
    ),
    (
        "refresh",
        &[
            Line([0.2, 0.35, 0.8, 0.35]),
            Line([0.8, 0.35, 0.64, 0.2]),
            Line([0.2, 0.65, 0.8, 0.65]),
            Line([0.2, 0.65, 0.36, 0.8]),
        ],
    ),
    (
        "flag",
        &[
            Line([0.28, 0.15, 0.28, 0.88]),
            Line([0.28, 0.18, 0.8, 0.35]),
            Line([0.8, 0.35, 0.28, 0.54]),
        ],
    ),
    (
        "calyx",
        &[
            Line([0.5, 0.92, 0.5, 0.62]),
            Line([0.5, 0.62, 0.16, 0.42]),
            Line([0.16, 0.42, 0.14, 0.12]),
            Line([0.14, 0.12, 0.5, 0.38]),
            Line([0.5, 0.62, 0.84, 0.42]),
            Line([0.84, 0.42, 0.86, 0.12]),
            Line([0.86, 0.12, 0.5, 0.38]),
            Line([0.5, 0.38, 0.5, 0.62]),
        ],
    ),
    (
        "overview",
        &[
            Frame([0.14, 0.14, 0.44, 0.52]),
            Frame([0.56, 0.14, 0.86, 0.34]),
            Frame([0.14, 0.66, 0.44, 0.86]),
            Frame([0.56, 0.48, 0.86, 0.86]),
        ],
    ),
    (
        "game",
        &[
            Ring([0.5, 0.5, 0.28]),
            Line([0.5, 0.1, 0.5, 0.32]),
            Line([0.5, 0.68, 0.5, 0.9]),
            Line([0.1, 0.5, 0.32, 0.5]),
            Line([0.68, 0.5, 0.9, 0.5]),
        ],
    ),
    (
        "theme",
        &[
            Ring([0.5, 0.34, 0.2]),
            Ring([0.35, 0.62, 0.2]),
            Ring([0.65, 0.62, 0.2]),
        ],
    ),
    (
        "text",
        &[
            Line([0.2, 0.2, 0.8, 0.2]),
            Line([0.2, 0.2, 0.2, 0.32]),
            Line([0.8, 0.2, 0.8, 0.32]),
            Line([0.5, 0.2, 0.5, 0.82]),
            Line([0.38, 0.82, 0.62, 0.82]),
        ],
    ),
    (
        "layout",
        &[
            Frame([0.14, 0.16, 0.86, 0.84]),
            Line([0.14, 0.38, 0.86, 0.38]),
            Line([0.42, 0.38, 0.42, 0.84]),
        ],
    ),
    (
        "sizing",
        &[
            Line([0.14, 0.2, 0.14, 0.8]),
            Line([0.86, 0.2, 0.86, 0.8]),
            Line([0.28, 0.5, 0.72, 0.5]),
            Line([0.28, 0.5, 0.4, 0.38]),
            Line([0.28, 0.5, 0.4, 0.62]),
            Line([0.72, 0.5, 0.6, 0.38]),
            Line([0.72, 0.5, 0.6, 0.62]),
        ],
    ),
    (
        "scroll",
        &[
            Frame([0.14, 0.14, 0.86, 0.86]),
            Line([0.28, 0.34, 0.56, 0.34]),
            Line([0.28, 0.5, 0.56, 0.5]),
            Line([0.28, 0.66, 0.56, 0.66]),
            Line([0.71, 0.3, 0.71, 0.48]),
        ],
    ),
    (
        "controls",
        &[
            Line([0.14, 0.3, 0.5, 0.3]),
            Ring([0.62, 0.3, 0.12]),
            Line([0.74, 0.3, 0.86, 0.3]),
            Line([0.14, 0.7, 0.26, 0.7]),
            Ring([0.38, 0.7, 0.12]),
            Line([0.5, 0.7, 0.86, 0.7]),
        ],
    ),
    (
        "field",
        &[Frame([0.1, 0.28, 0.9, 0.72]), Line([0.28, 0.4, 0.28, 0.6])],
    ),
    (
        "list",
        &[
            Dot([0.18, 0.24, 0.06]),
            Dot([0.18, 0.5, 0.06]),
            Dot([0.18, 0.76, 0.06]),
            Line([0.36, 0.24, 0.86, 0.24]),
            Line([0.36, 0.5, 0.86, 0.5]),
            Line([0.36, 0.76, 0.86, 0.76]),
        ],
    ),
    (
        "dialog",
        &[
            Frame([0.12, 0.18, 0.88, 0.7]),
            Line([0.36, 0.7, 0.36, 0.88]),
            Line([0.36, 0.88, 0.54, 0.7]),
        ],
    ),
    (
        "pointer",
        &[
            Line([0.24, 0.14, 0.24, 0.76]),
            Line([0.24, 0.14, 0.74, 0.58]),
            Line([0.24, 0.76, 0.42, 0.6]),
            Line([0.42, 0.6, 0.74, 0.58]),
            Line([0.46, 0.62, 0.58, 0.88]),
        ],
    ),
    (
        "focus",
        &[
            Line([0.14, 0.14, 0.34, 0.14]),
            Line([0.14, 0.14, 0.14, 0.34]),
            Line([0.86, 0.14, 0.66, 0.14]),
            Line([0.86, 0.14, 0.86, 0.34]),
            Line([0.14, 0.86, 0.34, 0.86]),
            Line([0.14, 0.86, 0.14, 0.66]),
            Line([0.86, 0.86, 0.66, 0.86]),
            Line([0.86, 0.86, 0.86, 0.66]),
            Dot([0.5, 0.5, 0.12]),
        ],
    ),
    (
        "motion",
        &[
            Line([0.12, 0.84, 0.36, 0.78]),
            Line([0.36, 0.78, 0.5, 0.5]),
            Line([0.5, 0.5, 0.62, 0.26]),
            Line([0.62, 0.26, 0.74, 0.19]),
            Dot([0.82, 0.18, 0.1]),
        ],
    ),
    (
        "arrow",
        &[
            Line([0.2, 0.5, 0.8, 0.5]),
            Line([0.8, 0.5, 0.58, 0.28]),
            Line([0.8, 0.5, 0.58, 0.72]),
        ],
    ),
];

/// The textures by the names pages give to `image` and `icon_button`.
pub struct Icons(HashMap<&'static str, egui::TextureHandle>);

impl Icons {
    pub fn load(ctx: &egui::Context) -> Self {
        let load = |&(name, shapes): &(&'static str, &[Shape])| {
            let options = egui::TextureOptions::LINEAR;
            (name, ctx.load_texture(name, draw(shapes), options))
        };
        Self(ICONS.iter().map(load).collect())
    }

    pub fn texture(&self, name: &str) -> egui::TextureId {
        self.0[name].id()
    }
}

fn draw(shapes: &[Shape]) -> egui::ColorImage {
    let pixel = |index: usize| {
        let at = |pixel: usize| (pixel as f32 + 0.5) / SIDE as f32;
        let point = egui::pos2(at(index % SIDE), at(index / SIDE));
        let outside = shapes
            .iter()
            .map(|shape| shape.distance(point))
            .fold(f32::INFINITY, f32::min);
        let coverage = 0.5 - outside * SIDE as f32;
        egui::Color32::from_white_alpha((coverage.clamp(0.0, 1.0) * 255.0) as u8)
    };
    egui::ColorImage {
        size: [SIDE, SIDE],
        pixels: (0..SIDE * SIDE).map(pixel).collect(),
    }
}

impl Shape {
    /// How far `point` is from the shape, less than zero inside it.
    fn distance(&self, point: egui::Pos2) -> f32 {
        match *self {
            Self::Line([x0, y0, x1, y1]) => {
                let (start, end) = (egui::pos2(x0, y0), egui::pos2(x1, y1));
                let along = (point - start).dot(end - start) / (end - start).length_sq();
                point.distance(start + (end - start) * along.clamp(0.0, 1.0)) - STROKE
            }
            Self::Box([left, top, right, bottom]) => {
                let rect =
                    egui::Rect::from_min_max(egui::pos2(left, top), egui::pos2(right, bottom));
                let from_corner =
                    (point - rect.center()).abs() - rect.size() * 0.5 + egui::Vec2::splat(CORNER);
                let outside = from_corner.max(egui::Vec2::ZERO).length();
                let inside = from_corner.max_elem().min(0.0);
                (outside + inside - CORNER).abs() - STROKE
            }
            Self::Ring([x, y, radius]) => {
                (point.distance(egui::pos2(x, y)) - radius).abs() - STROKE
            }
            Self::Dot([x, y, radius]) => point.distance(egui::pos2(x, y)) - radius,
        }
    }
}
