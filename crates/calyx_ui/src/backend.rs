use super::geometry::{UiPoint, UiRect};
use super::paint::PaintCommand;
use super::style::{Border, CornerRadius, UiColor, UiTransform};
use super::{PaintText, TextFieldText};

/// Rendering backend boundary for runtime UI paint commands.
pub trait UiBackend {
    type TextureId: Clone;

    fn begin_frame(&mut self, viewport: UiRect, scale_factor: f32);
    fn push_clip(&mut self, rect: UiRect);
    fn pop_clip(&mut self);
    fn push_transform(&mut self, rect: UiRect, transform: UiTransform);
    fn pop_transform(&mut self);
    fn fill_rect(&mut self, rect: UiRect, color: UiColor, radius: CornerRadius);
    /// Fill a convex polygon with perimeter-ordered vertices; ignore fewer than three.
    fn fill_polygon(&mut self, points: &[UiPoint], color: UiColor);
    /// Fill joined triangles without internal edge antialiasing. Ignore invalid meshes.
    fn fill_triangle_mesh(&mut self, points: &[UiPoint], indices: &[u32], color: UiColor);
    /// Draw a border along the inside of `rect`, so that a clip at its edge leaves it whole.
    fn stroke_rect(&mut self, rect: UiRect, border: Border, radius: CornerRadius);
    fn draw_text(&mut self, text: &PaintText);
    /// Draw a text field's text, its selection and its caret.
    fn draw_text_field(&mut self, field: &TextFieldText);
    fn color_mesh(&mut self, points: &[UiPoint], colors: &[UiColor], indices: &[u32]);
    fn draw_image(
        &mut self,
        rect: UiRect,
        texture: Self::TextureId,
        tint: UiColor,
        radius: CornerRadius,
    );
    fn draw_line(&mut self, start: UiPoint, end: UiPoint, color: UiColor, width: f32);
    /// Draw one antialiased line through all the points; ignore fewer than two.
    fn draw_polyline(&mut self, points: &[UiPoint], closed: bool, color: UiColor, width: f32);
    fn end_frame(&mut self);
}

#[derive(Clone, Debug, PartialEq)]
pub enum BackendOp<T> {
    Text(PaintText),
    TextField(TextFieldText),
    ColorMesh {
        points: Vec<UiPoint>,
        colors: Vec<UiColor>,
        indices: Vec<u32>,
    },
    BeginFrame {
        viewport: UiRect,
        scale_factor: f32,
    },
    PushClip(UiRect),
    PopClip,
    PushTransform {
        rect: UiRect,
        transform: UiTransform,
    },
    PopTransform,
    FillRect {
        rect: UiRect,
        color: UiColor,
        radius: CornerRadius,
    },
    FillPolygon {
        points: Vec<UiPoint>,
        color: UiColor,
    },
    FillTriangleMesh {
        points: Vec<UiPoint>,
        indices: Vec<u32>,
        color: UiColor,
    },
    StrokeRect {
        rect: UiRect,
        border: Border,
        radius: CornerRadius,
    },
    Image {
        rect: UiRect,
        texture: T,
        tint: UiColor,
        radius: CornerRadius,
    },
    Line {
        start: UiPoint,
        end: UiPoint,
        color: UiColor,
        width: f32,
    },
    Polyline {
        points: Vec<UiPoint>,
        closed: bool,
        color: UiColor,
        width: f32,
    },
    EndFrame,
}

/// Test backend that records translated operations.
#[derive(Clone, Debug, Default)]
pub struct RecordingBackend<T: Clone> {
    pub ops: Vec<BackendOp<T>>,
}

impl<T: Clone> UiBackend for RecordingBackend<T> {
    type TextureId = T;

    fn draw_text(&mut self, text: &PaintText) {
        self.ops.push(BackendOp::Text(text.clone()));
    }

    fn draw_text_field(&mut self, field: &TextFieldText) {
        self.ops.push(BackendOp::TextField(field.clone()));
    }

    fn color_mesh(&mut self, points: &[UiPoint], colors: &[UiColor], indices: &[u32]) {
        if points.len() == colors.len() && valid_triangle_mesh(points, indices) {
            self.ops.push(BackendOp::ColorMesh {
                points: points.to_vec(),
                colors: colors.to_vec(),
                indices: indices.to_vec(),
            });
        }
    }

    fn begin_frame(&mut self, viewport: UiRect, scale_factor: f32) {
        self.ops.push(BackendOp::BeginFrame {
            viewport,
            scale_factor,
        });
    }

    fn push_clip(&mut self, rect: UiRect) {
        self.ops.push(BackendOp::PushClip(rect));
    }

    fn pop_clip(&mut self) {
        self.ops.push(BackendOp::PopClip);
    }

    fn push_transform(&mut self, rect: UiRect, transform: UiTransform) {
        self.ops.push(BackendOp::PushTransform { rect, transform });
    }

    fn pop_transform(&mut self) {
        self.ops.push(BackendOp::PopTransform);
    }

    fn fill_rect(&mut self, rect: UiRect, color: UiColor, radius: CornerRadius) {
        self.ops.push(BackendOp::FillRect {
            rect,
            color,
            radius,
        });
    }

    fn fill_polygon(&mut self, points: &[UiPoint], color: UiColor) {
        if points.len() >= 3 {
            self.ops.push(BackendOp::FillPolygon {
                points: points.to_vec(),
                color,
            });
        }
    }

    fn fill_triangle_mesh(&mut self, points: &[UiPoint], indices: &[u32], color: UiColor) {
        if valid_triangle_mesh(points, indices) {
            self.ops.push(BackendOp::FillTriangleMesh {
                points: points.to_vec(),
                indices: indices.to_vec(),
                color,
            });
        }
    }

    fn stroke_rect(&mut self, rect: UiRect, border: Border, radius: CornerRadius) {
        self.ops.push(BackendOp::StrokeRect {
            rect,
            border,
            radius,
        });
    }

    fn draw_image(
        &mut self,
        rect: UiRect,
        texture: Self::TextureId,
        tint: UiColor,
        radius: CornerRadius,
    ) {
        self.ops.push(BackendOp::Image {
            rect,
            texture,
            tint,
            radius,
        });
    }

    fn draw_line(&mut self, start: UiPoint, end: UiPoint, color: UiColor, width: f32) {
        self.ops.push(BackendOp::Line {
            start,
            end,
            color,
            width,
        });
    }

    fn draw_polyline(&mut self, points: &[UiPoint], closed: bool, color: UiColor, width: f32) {
        if points.len() >= 2 {
            self.ops.push(BackendOp::Polyline {
                points: points.to_vec(),
                closed,
                color,
                width,
            });
        }
    }

    fn end_frame(&mut self) {
        self.ops.push(BackendOp::EndFrame);
    }
}

pub fn render_commands<B, F>(
    backend: &mut B,
    viewport: UiRect,
    scale_factor: f32,
    commands: &[PaintCommand],
    mut texture_lookup: F,
) where
    B: UiBackend,
    F: FnMut(&str) -> B::TextureId,
{
    backend.begin_frame(viewport, scale_factor);
    for command in commands {
        match command {
            PaintCommand::Text(text) => backend.draw_text(text),
            PaintCommand::TextField(field) => backend.draw_text_field(field),
            PaintCommand::ColorMesh {
                points,
                colors,
                indices,
            } => backend.color_mesh(points, colors, indices),
            PaintCommand::PushClip(rect) => backend.push_clip(*rect),
            PaintCommand::PopClip => backend.pop_clip(),
            PaintCommand::PushTransform { rect, transform } => {
                backend.push_transform(*rect, *transform)
            }
            PaintCommand::PopTransform => backend.pop_transform(),
            PaintCommand::FillRect {
                rect,
                color,
                radius,
            } => backend.fill_rect(*rect, *color, *radius),
            PaintCommand::FillPolygon { points, color } => backend.fill_polygon(points, *color),
            PaintCommand::FillTriangleMesh {
                points,
                indices,
                color,
            } => backend.fill_triangle_mesh(points, indices, *color),
            PaintCommand::StrokeRect {
                rect,
                border,
                radius,
            } => backend.stroke_rect(*rect, *border, *radius),
            PaintCommand::Image {
                rect,
                texture,
                tint,
                radius,
            } => backend.draw_image(*rect, texture_lookup(texture), *tint, *radius),
            PaintCommand::Line {
                start,
                end,
                color,
                width,
            } => backend.draw_line(*start, *end, *color, *width),
            PaintCommand::Polyline {
                points,
                closed,
                color,
                width,
            } => backend.draw_polyline(points, *closed, *color, *width),
        }
    }
    backend.end_frame();
}

/// Whether `indices` make triangles of `points` that can be painted. A backend
/// ignores a mesh that does not.
pub fn valid_triangle_mesh(points: &[UiPoint], indices: &[u32]) -> bool {
    !indices.is_empty()
        && indices.len().is_multiple_of(3)
        && indices.iter().all(|&index| (index as usize) < points.len())
        && points
            .iter()
            .all(|point| point.x.is_finite() && point.y.is_finite())
}
