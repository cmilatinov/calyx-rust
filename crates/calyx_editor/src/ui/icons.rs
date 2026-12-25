//! The editor's icons: thin strokes drawn into textures when it starts, so that
//! they need no image files.

use std::collections::HashMap;

/// The pixels along a side of an icon in a line of text, twice as many as it
/// shows at.
const SIDE: usize = 32;
/// The pixels along a side of an icon that stands alone, as on an asset.
const LARGE_SIDE: usize = 64;
/// What the name of the large one ends in.
pub const LARGE: &str = ":large";
/// Half the width of a stroke, as a share of the side. A large icon has thinner
/// ones for its size.
const STROKE: f32 = 0.031;
const LARGE_STROKE: f32 = 0.017;

/// A part of an icon, in shares of its side from the top left.
enum Shape {
    /// A stroke between two points, `x` then `y`.
    Line([f32; 4]),
    /// The outline of a circle: its middle and its radius.
    Ring([f32; 3]),
    /// A filled circle: its middle and its radius.
    Dot([f32; 3]),
    /// The inside of a polygon.
    Fill(&'static [[f32; 2]]),
}

use Shape::{Dot, Fill, Line, Ring};

const SPEAKER: Shape = Fill(&[
    [0.125, 0.388],
    [0.281, 0.388],
    [0.5, 0.2],
    [0.5, 0.8],
    [0.281, 0.613],
    [0.125, 0.613],
]);

const ICONS: &[(&str, &[Shape])] = &[
    (
        "leaf",
        &[Fill(&[
            [0.5, 0.889],
            [0.396, 0.824],
            [0.309, 0.741],
            [0.24, 0.639],
            [0.191, 0.519],
            [0.166, 0.38],
            [0.167, 0.222],
            [0.245, 0.243],
            [0.315, 0.276],
            [0.375, 0.319],
            [0.426, 0.372],
            [0.468, 0.433],
            [0.5, 0.5],
            [0.532, 0.433],
            [0.574, 0.372],
            [0.625, 0.319],
            [0.685, 0.276],
            [0.755, 0.243],
            [0.833, 0.222],
            [0.834, 0.38],
            [0.809, 0.519],
            [0.76, 0.639],
            [0.691, 0.741],
            [0.604, 0.824],
            [0.5, 0.889],
        ])],
    ),
    (
        "down",
        &[
            Line([0.281, 0.406, 0.5, 0.625]),
            Line([0.5, 0.625, 0.719, 0.406]),
        ],
    ),
    (
        "right",
        &[
            Line([0.406, 0.281, 0.625, 0.5]),
            Line([0.625, 0.5, 0.406, 0.719]),
        ],
    ),
    (
        "cube",
        &[
            Line([0.5, 0.113, 0.844, 0.313]),
            Line([0.844, 0.313, 0.844, 0.688]),
            Line([0.844, 0.688, 0.5, 0.888]),
            Line([0.5, 0.888, 0.156, 0.688]),
            Line([0.156, 0.688, 0.156, 0.313]),
            Line([0.156, 0.313, 0.5, 0.113]),
            Line([0.156, 0.313, 0.5, 0.506]),
            Line([0.5, 0.506, 0.844, 0.313]),
            Line([0.5, 0.506, 0.5, 0.888]),
        ],
    ),
    (
        "sun",
        &[
            Ring([0.5, 0.5, 0.175]),
            Line([0.5, 0.094, 0.5, 0.194]),
            Line([0.5, 0.806, 0.5, 0.906]),
            Line([0.094, 0.5, 0.194, 0.5]),
            Line([0.806, 0.5, 0.906, 0.5]),
            Line([0.213, 0.213, 0.281, 0.281]),
            Line([0.719, 0.719, 0.788, 0.788]),
            Line([0.213, 0.788, 0.281, 0.719]),
            Line([0.719, 0.281, 0.788, 0.213]),
        ],
    ),
    (
        "camera",
        &[
            Line([0.125, 0.313, 0.625, 0.313]),
            Line([0.625, 0.313, 0.625, 0.719]),
            Line([0.625, 0.719, 0.125, 0.719]),
            Line([0.125, 0.719, 0.125, 0.313]),
            Line([0.625, 0.456, 0.875, 0.331]),
            Line([0.875, 0.331, 0.875, 0.706]),
            Line([0.875, 0.706, 0.625, 0.581]),
        ],
    ),
    (
        "search",
        &[
            Ring([0.438, 0.438, 0.269]),
            Line([0.644, 0.644, 0.875, 0.875]),
        ],
    ),
    (
        "plus",
        &[
            Line([0.5, 0.188, 0.5, 0.813]),
            Line([0.188, 0.5, 0.813, 0.5]),
        ],
    ),
    (
        "check",
        &[
            Line([0.219, 0.531, 0.406, 0.719]),
            Line([0.406, 0.719, 0.781, 0.281]),
        ],
    ),
    (
        "close",
        &[
            Line([0.25, 0.25, 0.75, 0.75]),
            Line([0.75, 0.25, 0.25, 0.75]),
        ],
    ),
    (
        "pencil",
        &[
            Line([0.2, 0.8, 0.27, 0.58]),
            Line([0.27, 0.58, 0.66, 0.19]),
            Line([0.66, 0.19, 0.81, 0.34]),
            Line([0.81, 0.34, 0.42, 0.73]),
            Line([0.42, 0.73, 0.2, 0.8]),
        ],
    ),
    (
        "bin",
        &[
            Line([0.2, 0.28, 0.8, 0.28]),
            Line([0.4, 0.17, 0.6, 0.17]),
            Line([0.27, 0.28, 0.32, 0.83]),
            Line([0.32, 0.83, 0.68, 0.83]),
            Line([0.68, 0.83, 0.73, 0.28]),
        ],
    ),
    (
        "folder",
        &[
            Line([0.113, 0.25, 0.388, 0.25]),
            Line([0.388, 0.25, 0.475, 0.35]),
            Line([0.475, 0.35, 0.888, 0.35]),
            Line([0.888, 0.35, 0.888, 0.8]),
            Line([0.888, 0.8, 0.113, 0.8]),
            Line([0.113, 0.8, 0.113, 0.25]),
        ],
    ),
    (
        "scene",
        &[
            Ring([0.238, 0.5, 0.119]),
            Ring([0.763, 0.25, 0.119]),
            Ring([0.763, 0.75, 0.119]),
            Line([0.35, 0.45, 0.65, 0.3]),
            Line([0.35, 0.55, 0.65, 0.7]),
        ],
    ),
    ("play", &[Fill(&[[0.313, 0.2], [0.313, 0.8], [0.788, 0.5]])]),
    (
        "stop",
        &[Fill(&[
            [0.25, 0.25],
            [0.75, 0.25],
            [0.75, 0.75],
            [0.25, 0.75],
        ])],
    ),
    (
        "pause",
        &[
            Fill(&[
                [0.275, 0.219],
                [0.413, 0.219],
                [0.413, 0.781],
                [0.275, 0.781],
            ]),
            Fill(&[
                [0.588, 0.219],
                [0.725, 0.219],
                [0.725, 0.781],
                [0.588, 0.781],
            ]),
        ],
    ),
    (
        "settings",
        &[
            Line([0.125, 0.281, 0.531, 0.281]),
            Line([0.75, 0.281, 0.875, 0.281]),
            Line([0.125, 0.719, 0.25, 0.719]),
            Line([0.469, 0.719, 0.875, 0.719]),
            Ring([0.638, 0.281, 0.106]),
            Ring([0.363, 0.719, 0.106]),
        ],
    ),
    (
        "more",
        &[
            Dot([0.219, 0.5, 0.063]),
            Dot([0.5, 0.5, 0.063]),
            Dot([0.781, 0.5, 0.063]),
        ],
    ),
    (
        "grip",
        &[
            Dot([0.36, 0.22, 0.07]),
            Dot([0.64, 0.22, 0.07]),
            Dot([0.36, 0.5, 0.07]),
            Dot([0.64, 0.5, 0.07]),
            Dot([0.36, 0.78, 0.07]),
            Dot([0.64, 0.78, 0.07]),
        ],
    ),
    (
        "eye",
        &[
            Line([0.094, 0.5, 0.157, 0.413]),
            Line([0.157, 0.413, 0.221, 0.346]),
            Line([0.221, 0.346, 0.288, 0.296]),
            Line([0.288, 0.296, 0.356, 0.262]),
            Line([0.356, 0.262, 0.427, 0.243]),
            Line([0.427, 0.243, 0.5, 0.238]),
            Line([0.5, 0.238, 0.573, 0.243]),
            Line([0.573, 0.243, 0.644, 0.263]),
            Line([0.644, 0.263, 0.713, 0.296]),
            Line([0.713, 0.296, 0.779, 0.346]),
            Line([0.779, 0.346, 0.843, 0.413]),
            Line([0.843, 0.413, 0.906, 0.5]),
            Line([0.906, 0.5, 0.843, 0.587]),
            Line([0.843, 0.587, 0.779, 0.654]),
            Line([0.779, 0.654, 0.713, 0.704]),
            Line([0.713, 0.704, 0.644, 0.737]),
            Line([0.644, 0.737, 0.573, 0.757]),
            Line([0.573, 0.757, 0.5, 0.763]),
            Line([0.5, 0.763, 0.427, 0.757]),
            Line([0.427, 0.757, 0.356, 0.738]),
            Line([0.356, 0.738, 0.288, 0.704]),
            Line([0.288, 0.704, 0.221, 0.654]),
            Line([0.221, 0.654, 0.157, 0.587]),
            Line([0.157, 0.587, 0.094, 0.5]),
            Line([0.094, 0.5, 0.094, 0.5]),
            Ring([0.5, 0.5, 0.119]),
        ],
    ),
    (
        "hidden",
        &[
            Line([0.094, 0.5, 0.157, 0.413]),
            Line([0.157, 0.413, 0.221, 0.346]),
            Line([0.221, 0.346, 0.288, 0.296]),
            Line([0.288, 0.296, 0.356, 0.262]),
            Line([0.356, 0.262, 0.427, 0.243]),
            Line([0.427, 0.243, 0.5, 0.238]),
            Line([0.5, 0.238, 0.573, 0.243]),
            Line([0.573, 0.243, 0.644, 0.263]),
            Line([0.644, 0.263, 0.713, 0.296]),
            Line([0.713, 0.296, 0.779, 0.346]),
            Line([0.779, 0.346, 0.843, 0.413]),
            Line([0.843, 0.413, 0.906, 0.5]),
            Line([0.906, 0.5, 0.843, 0.587]),
            Line([0.843, 0.587, 0.779, 0.654]),
            Line([0.779, 0.654, 0.713, 0.704]),
            Line([0.713, 0.704, 0.644, 0.737]),
            Line([0.644, 0.737, 0.573, 0.757]),
            Line([0.573, 0.757, 0.5, 0.763]),
            Line([0.5, 0.763, 0.427, 0.757]),
            Line([0.427, 0.757, 0.356, 0.738]),
            Line([0.356, 0.738, 0.288, 0.704]),
            Line([0.288, 0.704, 0.221, 0.654]),
            Line([0.221, 0.654, 0.157, 0.587]),
            Line([0.157, 0.587, 0.094, 0.5]),
            Line([0.094, 0.5, 0.094, 0.5]),
            Dot([0.5, 0.5, 0.075]),
            Line([0.156, 0.89, 0.844, 0.11]),
        ],
    ),
    (
        "refresh",
        &[
            Line([0.188, 0.344, 0.813, 0.344]),
            Line([0.813, 0.344, 0.663, 0.2]),
            Line([0.813, 0.656, 0.188, 0.656]),
            Line([0.188, 0.656, 0.338, 0.8]),
        ],
    ),
    (
        "shield",
        &[
            Line([0.5, 0.125, 0.813, 0.238]),
            Line([0.813, 0.238, 0.813, 0.488]),
            Line([0.813, 0.488, 0.802, 0.576]),
            Line([0.802, 0.576, 0.773, 0.655]),
            Line([0.773, 0.655, 0.727, 0.723]),
            Line([0.727, 0.723, 0.664, 0.783]),
            Line([0.664, 0.783, 0.588, 0.833]),
            Line([0.588, 0.833, 0.5, 0.875]),
            Line([0.5, 0.875, 0.412, 0.833]),
            Line([0.412, 0.833, 0.336, 0.783]),
            Line([0.336, 0.783, 0.273, 0.723]),
            Line([0.273, 0.723, 0.227, 0.655]),
            Line([0.227, 0.655, 0.198, 0.576]),
            Line([0.198, 0.576, 0.188, 0.488]),
            Line([0.188, 0.488, 0.188, 0.238]),
            Line([0.188, 0.238, 0.5, 0.125]),
        ],
    ),
    (
        "bolt",
        &[Fill(&[
            [0.575, 0.113],
            [0.238, 0.563],
            [0.45, 0.563],
            [0.413, 0.888],
            [0.763, 0.438],
            [0.538, 0.438],
        ])],
    ),
    (
        "target",
        &[
            Ring([0.5, 0.5, 0.288]),
            Dot([0.5, 0.5, 0.075]),
            Line([0.5, 0.094, 0.5, 0.281]),
            Line([0.5, 0.719, 0.5, 0.906]),
            Line([0.094, 0.5, 0.281, 0.5]),
            Line([0.719, 0.5, 0.906, 0.5]),
        ],
    ),
    (
        "wrench",
        &[
            Line([0.6, 0.4, 0.213, 0.788]),
            Line([0.6, 0.4, 0.587, 0.336]),
            Line([0.587, 0.336, 0.596, 0.274]),
            Line([0.596, 0.274, 0.623, 0.219]),
            Line([0.623, 0.219, 0.667, 0.176]),
            Line([0.667, 0.176, 0.722, 0.151]),
            Line([0.722, 0.151, 0.788, 0.15]),
            Line([0.788, 0.15, 0.675, 0.263]),
            Line([0.675, 0.263, 0.7, 0.338]),
            Line([0.7, 0.338, 0.775, 0.363]),
            Line([0.775, 0.363, 0.875, 0.25]),
            Line([0.875, 0.25, 0.878, 0.316]),
            Line([0.878, 0.316, 0.854, 0.372]),
            Line([0.854, 0.372, 0.808, 0.414]),
            Line([0.808, 0.414, 0.746, 0.436]),
            Line([0.746, 0.436, 0.675, 0.433]),
            Line([0.675, 0.433, 0.6, 0.4]),
        ],
    ),
    (
        "smoke",
        &[
            Ring([0.338, 0.588, 0.163]),
            Ring([0.575, 0.4, 0.188]),
            Ring([0.713, 0.65, 0.138]),
        ],
    ),
    (
        "file",
        &[
            Line([0.25, 0.125, 0.594, 0.125]),
            Line([0.594, 0.125, 0.781, 0.313]),
            Line([0.781, 0.313, 0.781, 0.875]),
            Line([0.781, 0.875, 0.25, 0.875]),
            Line([0.25, 0.875, 0.25, 0.125]),
            Line([0.594, 0.125, 0.594, 0.313]),
            Line([0.594, 0.313, 0.781, 0.313]),
        ],
    ),
    (
        "copy",
        &[
            Line([0.375, 0.375, 0.844, 0.375]),
            Line([0.844, 0.375, 0.844, 0.844]),
            Line([0.844, 0.844, 0.375, 0.844]),
            Line([0.375, 0.844, 0.375, 0.375]),
            Line([0.25, 0.625, 0.156, 0.625]),
            Line([0.156, 0.625, 0.156, 0.156]),
            Line([0.156, 0.156, 0.625, 0.156]),
            Line([0.625, 0.156, 0.625, 0.25]),
        ],
    ),
    (
        "sound",
        &[
            SPEAKER,
            Line([0.619, 0.394, 0.656, 0.444]),
            Line([0.656, 0.444, 0.669, 0.5]),
            Line([0.669, 0.5, 0.656, 0.556]),
            Line([0.656, 0.556, 0.619, 0.606]),
            Line([0.725, 0.269, 0.794, 0.344]),
            Line([0.794, 0.344, 0.836, 0.419]),
            Line([0.836, 0.419, 0.85, 0.5]),
            Line([0.85, 0.5, 0.836, 0.581]),
            Line([0.836, 0.581, 0.794, 0.656]),
            Line([0.794, 0.656, 0.725, 0.731]),
        ],
    ),
    (
        "muted",
        &[
            SPEAKER,
            Line([0.638, 0.388, 0.863, 0.613]),
            Line([0.863, 0.388, 0.638, 0.613]),
        ],
    ),
    ("minus", &[Line([0.188, 0.5, 0.813, 0.5])]),
    (
        "flag",
        &[
            Line([0.281, 0.156, 0.281, 0.844]),
            Line([0.281, 0.188, 0.781, 0.35]),
            Line([0.781, 0.35, 0.281, 0.525]),
        ],
    ),
    (
        "pin",
        &[
            Line([0.344, 0.125, 0.656, 0.125]),
            Line([0.406, 0.125, 0.375, 0.438]),
            Line([0.594, 0.125, 0.625, 0.438]),
            Line([0.375, 0.438, 0.25, 0.594]),
            Line([0.625, 0.438, 0.75, 0.594]),
            Line([0.25, 0.594, 0.75, 0.594]),
            Line([0.5, 0.594, 0.5, 0.888]),
        ],
    ),
];

/// The textures by the names screens give to `image` and `icon_button`.
pub struct Icons(HashMap<String, egui::TextureHandle>);

impl Icons {
    pub fn load(ctx: &egui::Context) -> Self {
        let mut icons = HashMap::new();
        for (name, shapes) in ICONS {
            for (name, side) in [
                ((*name).to_owned(), SIDE),
                (format!("{name}{LARGE}"), LARGE_SIDE),
            ] {
                let image = draw(shapes, side);
                let texture = ctx.load_texture(&name, image, egui::TextureOptions::LINEAR);
                icons.insert(name, texture);
            }
        }
        Self(icons)
    }

    pub fn texture(&self, name: &str) -> Option<egui::TextureId> {
        self.0.get(name).map(egui::TextureHandle::id)
    }
}

fn draw(shapes: &[Shape], side: usize) -> egui::ColorImage {
    let stroke = if side == SIDE { STROKE } else { LARGE_STROKE };
    let pixel = |index: usize| {
        let at = |pixel: usize| (pixel as f32 + 0.5) / side as f32;
        let point = egui::pos2(at(index % side), at(index / side));
        let outside = shapes
            .iter()
            .map(|shape| shape.distance(point, stroke))
            .fold(f32::INFINITY, f32::min);
        // An edge wider than a pixel stays smooth when the icon shows at half its size.
        let coverage = 0.5 - 0.7 * outside * side as f32;
        egui::Color32::from_white_alpha((coverage.clamp(0.0, 1.0) * 255.0) as u8)
    };
    egui::ColorImage {
        size: [side, side],
        pixels: (0..side * side).map(pixel).collect(),
    }
}

fn to_segment(point: egui::Pos2, start: egui::Pos2, end: egui::Pos2) -> f32 {
    let along = (point - start).dot(end - start) / (end - start).length_sq();
    point.distance(start + (end - start) * along.clamp(0.0, 1.0))
}

impl Shape {
    /// How far `point` is from the shape, less than zero inside it.
    fn distance(&self, point: egui::Pos2, stroke: f32) -> f32 {
        match *self {
            Self::Line([x0, y0, x1, y1]) => {
                to_segment(point, egui::pos2(x0, y0), egui::pos2(x1, y1)) - stroke
            }
            Self::Ring([x, y, radius]) => {
                (point.distance(egui::pos2(x, y)) - radius).abs() - stroke
            }
            Self::Dot([x, y, radius]) => point.distance(egui::pos2(x, y)) - radius,
            Self::Fill(corners) => {
                let mut nearest = f32::INFINITY;
                let mut inside = false;
                for (index, &[x, y]) in corners.iter().enumerate() {
                    let start = egui::pos2(x, y);
                    let end = egui::Pos2::from(corners[(index + 1) % corners.len()]);
                    nearest = nearest.min(to_segment(point, start, end));
                    if (start.y > point.y) != (end.y > point.y) {
                        let crossing =
                            start.x + (point.y - start.y) / (end.y - start.y) * (end.x - start.x);
                        inside ^= point.x < crossing;
                    }
                }
                if inside {
                    -nearest
                } else {
                    nearest
                }
            }
        }
    }
}
