use super::geometry::{EdgeInsets, UiPoint, UiRect};
use super::paint::PaintCommand;
use super::style::{Border, CornerRadius, UiColor, UiTransform};
use super::{PaintText, TextFieldText};
use egui::epaint::tessellator::path::rounded_rectangle;
pub(super) mod text;

pub(crate) use text::install_fonts;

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
        }
    }
    backend.end_frame();
}

/// egui-backed adapter for the initial runtime UI backend.
pub struct EguiUiBackend<'a> {
    painter: &'a egui::Painter,
    clip_stack: Vec<egui::Rect>,
    transforms: Transforms,
}

impl<'a> EguiUiBackend<'a> {
    pub fn new(painter: &'a egui::Painter) -> Self {
        text::install_fonts(painter.ctx());
        Self {
            painter,
            clip_stack: Vec::new(),
            transforms: Transforms::default(),
        }
    }
}

impl UiBackend for EguiUiBackend<'_> {
    type TextureId = egui::TextureId;

    fn draw_text(&mut self, text: &PaintText) {
        text::paint_text(&self.active_painter(), text, &self.transforms);
    }

    fn draw_text_field(&mut self, field: &TextFieldText) {
        text::paint_text_field(&self.active_painter(), field, &self.transforms);
    }

    fn color_mesh(&mut self, points: &[UiPoint], colors: &[UiColor], indices: &[u32]) {
        if points.len() != colors.len() || !valid_triangle_mesh(points, indices) {
            return;
        }
        let mut mesh = egui::Mesh::default();
        for (point, color) in self.transformed(points).into_iter().zip(colors) {
            mesh.colored_vertex(point, to_egui_color(*color));
        }
        mesh.indices.extend_from_slice(indices);
        self.active_painter().add(egui::Shape::mesh(mesh));
    }

    fn begin_frame(&mut self, _viewport: UiRect, _scale_factor: f32) {}

    fn push_clip(&mut self, rect: UiRect) {
        // Egui clips only to upright rectangles.
        let clip = self.transforms.bounds(to_egui_rect(rect));
        let clip = self
            .clip_stack
            .last()
            .map(|parent| intersect_clip_rect(*parent, clip))
            .unwrap_or(clip);
        self.clip_stack.push(clip);
    }

    fn pop_clip(&mut self) {
        self.clip_stack.pop();
    }

    fn push_transform(&mut self, rect: UiRect, transform: UiTransform) {
        self.transforms.0.push((rect, transform));
    }

    fn pop_transform(&mut self) {
        self.transforms.0.pop();
    }

    fn fill_rect(&mut self, rect: UiRect, color: UiColor, radius: CornerRadius) {
        if !self.transforms.is_empty() {
            let points = self.transforms.outline(rect, radius);
            self.active_painter().add(egui::Shape::convex_polygon(
                points,
                to_egui_color(color),
                egui::Stroke::NONE,
            ));
            return;
        }
        self.active_painter().rect_filled(
            to_egui_rect(rect),
            to_egui_radius(radius),
            to_egui_color(color),
        );
    }

    fn fill_polygon(&mut self, points: &[UiPoint], color: UiColor) {
        if points.len() < 3 {
            return;
        }
        let points = self.transformed(points);
        self.active_painter().add(egui::Shape::convex_polygon(
            points,
            to_egui_color(color),
            egui::Stroke::NONE,
        ));
    }

    fn fill_triangle_mesh(&mut self, points: &[UiPoint], indices: &[u32], color: UiColor) {
        if !valid_triangle_mesh(points, indices) {
            return;
        }
        let color = to_egui_color(color);
        let mut mesh = egui::Mesh::default();
        for point in self.transformed(points) {
            mesh.colored_vertex(point, color);
        }
        mesh.indices.extend_from_slice(indices);
        self.active_painter().add(egui::Shape::mesh(mesh));
    }

    fn stroke_rect(&mut self, rect: UiRect, border: Border, radius: CornerRadius) {
        if !self.transforms.is_empty() {
            // The line runs along the middle of the border.
            let half = 0.5 * border.width;
            let radius = CornerRadius {
                top_left: (radius.top_left - half).max(0.0),
                top_right: (radius.top_right - half).max(0.0),
                bottom_right: (radius.bottom_right - half).max(0.0),
                bottom_left: (radius.bottom_left - half).max(0.0),
            };
            let middle = rect.inset(EdgeInsets::all(half));
            let points = self.transforms.outline(middle, radius);
            let width = border.width * self.transforms.scale();
            let stroke = egui::Stroke::new(width, to_egui_color(border.color));
            let line = egui::Shape::closed_line(points, stroke);
            self.active_painter().add(line);
            return;
        }
        self.active_painter().rect_stroke(
            to_egui_rect(rect),
            to_egui_radius(radius),
            egui::Stroke::new(border.width, to_egui_color(border.color)),
            egui::StrokeKind::Inside,
        );
    }

    fn draw_image(
        &mut self,
        rect: UiRect,
        texture: Self::TextureId,
        tint: UiColor,
        _radius: CornerRadius,
    ) {
        let rect = to_egui_rect(rect);
        let image = self.transforms.image(rect, texture, to_egui_color(tint));
        self.active_painter().add(image);
    }

    fn draw_line(&mut self, start: UiPoint, end: UiPoint, color: UiColor, width: f32) {
        let ends = [start, end].map(|end| self.transforms.apply(egui::pos2(end.x, end.y)));
        let width = width * self.transforms.scale();
        self.active_painter()
            .line_segment(ends, egui::Stroke::new(width, to_egui_color(color)));
    }

    fn end_frame(&mut self) {
        self.clip_stack.clear();
        self.transforms.0.clear();
    }
}

impl EguiUiBackend<'_> {
    fn active_painter(&self) -> egui::Painter {
        self.clip_stack
            .last()
            .map(|clip| self.painter.with_clip_rect(*clip))
            .unwrap_or_else(|| self.painter.clone())
    }

    fn transformed(&self, points: &[UiPoint]) -> Vec<egui::Pos2> {
        let points = points.iter();
        points
            .map(|point| self.transforms.apply(egui::pos2(point.x, point.y)))
            .collect()
    }
}

/// The transforms around what is painted, the outermost first.
#[derive(Default)]
struct Transforms(Vec<(UiRect, UiTransform)>);

impl Transforms {
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn apply(&self, point: egui::Pos2) -> egui::Pos2 {
        let point = UiPoint::new(point.x, point.y);
        let transforms = self.0.iter().rev();
        let point = transforms.fold(point, |point, (rect, transform)| {
            project_fake_3d(point, *rect, *transform)
        });
        egui::pos2(point.x, point.y)
    }

    /// How many times as wide a line gets.
    fn scale(&self) -> f32 {
        self.0
            .iter()
            .map(|(_, transform)| transform.scale)
            .product()
    }

    /// The corners of `rect`, clockwise from the top left.
    fn corners(&self, rect: egui::Rect) -> [egui::Pos2; 4] {
        [
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ]
        .map(|corner| self.apply(corner))
    }

    /// The smallest upright rectangle around `rect`.
    fn bounds(&self, rect: egui::Rect) -> egui::Rect {
        egui::Rect::from_points(&self.corners(rect))
    }

    /// The outline of `rect` with its corners rounded.
    fn outline(&self, rect: UiRect, radius: CornerRadius) -> Vec<egui::Pos2> {
        let mut points = Vec::new();
        let radius = to_egui_radius(radius).into();
        rounded_rectangle(&mut points, to_egui_rect(rect), radius);
        points.iter().map(|point| self.apply(*point)).collect()
    }

    /// `texture` stretched over `rect`.
    fn image(
        &self,
        rect: egui::Rect,
        texture: egui::TextureId,
        color: egui::Color32,
    ) -> egui::Shape {
        let mut mesh = egui::Mesh::with_texture(texture);
        let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
        mesh.add_rect_with_uv(rect, uv, color);
        for vertex in &mut mesh.vertices {
            vertex.pos = self.apply(vertex.pos);
        }
        egui::Shape::mesh(mesh)
    }
}

fn valid_triangle_mesh(points: &[UiPoint], indices: &[u32]) -> bool {
    !indices.is_empty()
        && indices.len().is_multiple_of(3)
        && indices.iter().all(|&index| (index as usize) < points.len())
        && points
            .iter()
            .all(|point| point.x.is_finite() && point.y.is_finite())
}

fn project_fake_3d(point: UiPoint, rect: UiRect, transform: UiTransform) -> UiPoint {
    if transform.is_identity() {
        return point;
    }
    let center = UiPoint::new(
        rect.min.x + rect.width() * 0.5,
        rect.min.y + rect.height() * 0.5,
    );
    let mut x = (point.x - center.x) * transform.scale;
    let mut y = (point.y - center.y) * transform.scale;
    let (sin_y, cos_y) = transform.rotate_y.sin_cos();
    let (sin_x, cos_x) = transform.rotate_x.sin_cos();
    let (sin_z, cos_z) = transform.rotate_z.sin_cos();

    let z_y = x * sin_y;
    x *= cos_y;

    let y_rot = y * cos_x - z_y * sin_x;
    let z = y * sin_x + z_y * cos_x;
    y = y_rot;

    let x_rot = x * cos_z - y * sin_z;
    let y_rot = x * sin_z + y * cos_z;
    x = x_rot;
    y = y_rot;

    let perspective = transform.perspective.max(1.0);
    let scale = perspective / (perspective + z);
    UiPoint::new(center.x + x * scale, center.y + y * scale)
}

fn to_egui_rect(rect: UiRect) -> egui::Rect {
    egui::Rect::from_min_max(
        egui::pos2(rect.min.x, rect.min.y),
        egui::pos2(rect.max.x, rect.max.y),
    )
}

fn to_egui_color(color: UiColor) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(color.r, color.g, color.b, color.a)
}

fn to_egui_radius(radius: CornerRadius) -> egui::CornerRadius {
    egui::CornerRadius {
        nw: radius.top_left.clamp(0.0, u8::MAX as f32) as u8,
        ne: radius.top_right.clamp(0.0, u8::MAX as f32) as u8,
        sw: radius.bottom_left.clamp(0.0, u8::MAX as f32) as u8,
        se: radius.bottom_right.clamp(0.0, u8::MAX as f32) as u8,
    }
}

pub(crate) fn intersect_clip_rect(parent: egui::Rect, child: egui::Rect) -> egui::Rect {
    parent.intersect(child)
}

/// The keyboard events of egui's current pass, in the runtime UI's terms:
/// key presses, typed or pasted text, and the shortcuts that copy, cut and
/// select all. Egui reports copy, cut and paste as events of their own. Other
/// key presses with Ctrl or Cmd held are left out; so is Tab with Alt held,
/// which switches windows.
/// The repeats of a held key are included, except of the keys that act once:
/// Enter, Space and Escape. A Space held in a text field still repeats, as
/// typed text.
pub fn egui_keyboard_events(input: &egui::InputState) -> Vec<super::UiKeyboardEvent> {
    use super::{UiKey, UiKeyboardEvent};
    input
        .events
        .iter()
        .filter_map(|event| match event {
            egui::Event::Text(text) | egui::Event::Paste(text) => {
                Some(UiKeyboardEvent::Text(text.clone()))
            }
            egui::Event::Copy => Some(UiKeyboardEvent::Copy),
            egui::Event::Cut => Some(UiKeyboardEvent::Cut),
            egui::Event::Key {
                key: egui::Key::A,
                pressed: true,
                modifiers,
                ..
            } if modifiers.matches_exact(egui::Modifiers::COMMAND) => {
                Some(UiKeyboardEvent::SelectAll)
            }
            egui::Event::Key {
                key,
                pressed: true,
                repeat,
                modifiers,
                ..
            } if !modifiers.command && !modifiers.ctrl => {
                let key = match key {
                    egui::Key::Enter | egui::Key::Space | egui::Key::Escape if *repeat => {
                        return None
                    }
                    egui::Key::Tab if modifiers.alt => return None,
                    egui::Key::Backspace => UiKey::Backspace,
                    egui::Key::Delete => UiKey::Delete,
                    egui::Key::ArrowLeft if modifiers.shift => UiKey::ShiftArrowLeft,
                    egui::Key::ArrowRight if modifiers.shift => UiKey::ShiftArrowRight,
                    egui::Key::Home if modifiers.shift => UiKey::ShiftHome,
                    egui::Key::End if modifiers.shift => UiKey::ShiftEnd,
                    egui::Key::ArrowLeft => UiKey::ArrowLeft,
                    egui::Key::ArrowRight => UiKey::ArrowRight,
                    egui::Key::ArrowUp => UiKey::ArrowUp,
                    egui::Key::ArrowDown => UiKey::ArrowDown,
                    egui::Key::Home => UiKey::Home,
                    egui::Key::End => UiKey::End,
                    egui::Key::Enter => UiKey::Enter,
                    egui::Key::Escape => UiKey::Escape,
                    egui::Key::Space => UiKey::Space,
                    egui::Key::Tab if modifiers.shift => UiKey::ShiftTab,
                    egui::Key::Tab => UiKey::Tab,
                    _ => return None,
                };
                Some(UiKeyboardEvent::Key(key))
            }
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests;
