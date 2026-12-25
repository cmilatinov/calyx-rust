//! Gradients and checkerboards in a box with rounded corners.

use super::geometry::{EdgeInsets, UiPoint, UiRect};
use super::layout::LayoutNode;
use super::paint::PaintCommand;
use super::style::UiColor;

/// How many parts a rounded corner is made of.
const CORNER_PARTS: usize = 6;
/// The squares behind a color that lets something through.
const CHECKER_COLORS: [UiColor; 2] = [
    UiColor::rgba(205, 205, 205, 255),
    UiColor::rgba(140, 140, 140, 255),
];

/// A box whose corners all have the same radius. Backends do not smooth the edge of a
/// mesh, so it ends under the middle of the border that is painted over it.
#[derive(Clone, Copy)]
pub(super) struct RoundedBox {
    rect: UiRect,
    radius: f32,
}

impl RoundedBox {
    /// The box of `node`, inside its border.
    pub(super) fn of(node: &LayoutNode) -> Self {
        let edge = 0.5 * node.style.border.width;
        let radius = node.style.radius.top_left;
        Self::new(node.rect.inset(EdgeInsets::all(edge)), radius - edge)
    }

    fn new(rect: UiRect, radius: f32) -> Self {
        let most = 0.5 * rect.width().min(rect.height());
        Self {
            rect,
            radius: radius.min(most).max(0.0),
        }
    }

    /// How far the sides lie further in at `y` than between the corners.
    fn inset(&self, y: f32) -> f32 {
        let from_edge = (y - self.rect.min.y).min(self.rect.max.y - y).max(0.0);
        let below_arc = (self.radius - from_edge).max(0.0);
        self.radius - (self.radius * self.radius - below_arc * below_arc).sqrt()
    }

    /// `lines` and the heights at which the corners bend, from the top down.
    fn heights(&self, lines: impl Iterator<Item = f32>) -> Vec<f32> {
        let bends = (0..=CORNER_PARTS).flat_map(|part| {
            let angle = std::f32::consts::FRAC_PI_2 * part as f32 / CORNER_PARTS as f32;
            let distance = self.radius * (1.0 - angle.cos());
            [self.rect.min.y + distance, self.rect.max.y - distance]
        });
        let mut heights: Vec<_> = lines.chain(bends).collect();
        heights.sort_by(f32::total_cmp);
        heights.dedup();
        heights
    }

    /// Fills the box with `color`, which gets a place in it, from 0 to 1 along each
    /// side. Between the corners of `columns` by `rows` cells the colors blend.
    pub(super) fn gradient(
        &self,
        columns: usize,
        rows: usize,
        color: impl Fn(UiPoint) -> UiColor,
    ) -> PaintCommand {
        let rect = self.rect;
        let row_height = rect.height() / rows as f32;
        let lines = (0..=rows).map(|row| (rect.min.y + row as f32 * row_height).min(rect.max.y));
        let heights = self.heights(lines);
        let mut mesh = Mesh::default();
        for &y in &heights {
            let inset = self.inset(y);
            let width = rect.width() - 2.0 * inset;
            for column in 0..=columns {
                let across = inset + width * column as f32 / columns as f32;
                let place = UiPoint::new(
                    across / rect.width().max(f32::EPSILON),
                    (y - rect.min.y) / rect.height().max(f32::EPSILON),
                );
                mesh.point(UiPoint::new(rect.min.x + across, y), color(place));
            }
        }
        let line = columns as u32 + 1;
        for row in 0..heights.len().saturating_sub(1) as u32 {
            for column in 0..columns as u32 {
                let corner = row * line + column;
                mesh.quad([corner, corner + 1, corner + line + 1, corner + line]);
            }
        }
        mesh.command()
    }

    /// Fills the box with squares of two greys, each `side` large.
    pub(super) fn checkerboard(&self, side: f32) -> PaintCommand {
        let rect = self.rect;
        let count = |length: f32| (length / side).ceil() as usize;
        let lines = (0..=count(rect.height()))
            .map(|line| (rect.min.y + line as f32 * side).min(rect.max.y));
        let heights = self.heights(lines);
        let mut mesh = Mesh::default();
        for strip in heights.windows(2) {
            let (top, bottom) = (strip[0], strip[1]);
            let row = (0.5 * (top + bottom) - rect.min.y) / side;
            for column in 0..count(rect.width()) {
                let at = |x: f32, y: f32| {
                    let inset = self.inset(y);
                    let x = x.max(rect.min.x + inset).min(rect.max.x - inset);
                    UiPoint::new(x, y)
                };
                let left = rect.min.x + column as f32 * side;
                let right = left + side;
                let corners = [
                    at(left, top),
                    at(right, top),
                    at(right, bottom),
                    at(left, bottom),
                ];
                let color = CHECKER_COLORS[(column + row as usize) % 2];
                let corners = corners.map(|corner| mesh.point(corner, color));
                mesh.quad(corners);
            }
        }
        mesh.command()
    }
}

#[derive(Default)]
struct Mesh {
    points: Vec<UiPoint>,
    colors: Vec<UiColor>,
    indices: Vec<u32>,
}

impl Mesh {
    fn point(&mut self, point: UiPoint, color: UiColor) -> u32 {
        self.points.push(point);
        self.colors.push(color);
        self.points.len() as u32 - 1
    }

    /// Two triangles between `corners`, which go around them.
    fn quad(&mut self, corners: [u32; 4]) {
        let [a, b, c, d] = corners;
        self.indices.extend([a, b, c, a, c, d]);
    }

    fn command(self) -> PaintCommand {
        PaintCommand::ColorMesh {
            points: self.points,
            colors: self.colors,
            indices: self.indices,
        }
    }
}

#[cfg(test)]
mod tests;
