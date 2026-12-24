use calyx_ui::geometry::{UiPoint, UiRect};
use calyx_ui::style::{Border, CornerRadius, UiColor, UiTransform};
use calyx_ui::{valid_triangle_mesh, PaintText, TextFieldText, UiBackend};
pub(super) mod text;

pub use text::install_fonts;

/// egui-backed adapter for the initial runtime UI backend.
pub struct EguiUiBackend<'a> {
    painter: &'a egui::Painter,
    clip_stack: Vec<egui::Rect>,
    transform_stack: Vec<(UiRect, UiTransform)>,
}

impl<'a> EguiUiBackend<'a> {
    pub fn new(painter: &'a egui::Painter) -> Self {
        text::install_fonts(painter.ctx());
        Self {
            painter,
            clip_stack: Vec::new(),
            transform_stack: Vec::new(),
        }
    }
}

impl UiBackend for EguiUiBackend<'_> {
    type TextureId = egui::TextureId;

    fn draw_text(&mut self, text: &PaintText) {
        let position = self.transform_point(text.position);
        text::paint_text(&self.active_painter(), position, text);
    }

    fn draw_text_field(&mut self, field: &TextFieldText) {
        let mut field = field.clone();
        let min = self.transform_point(field.rect.min);
        field.rect = UiRect::from_min_size(min, field.rect.size());
        text::paint_text_field(&self.active_painter(), &field);
    }

    fn color_mesh(&mut self, points: &[UiPoint], colors: &[UiColor], indices: &[u32]) {
        if points.len() != colors.len() || !valid_triangle_mesh(points, indices) {
            return;
        }
        let mut mesh = egui::Mesh::default();
        for (point, color) in points.iter().zip(colors) {
            let point = self.transform_point(*point);
            mesh.colored_vertex(egui::pos2(point.x, point.y), to_egui_color(*color));
        }
        mesh.indices.extend_from_slice(indices);
        self.active_painter().add(egui::Shape::mesh(mesh));
    }

    fn begin_frame(&mut self, _viewport: UiRect, _scale_factor: f32) {}

    fn push_clip(&mut self, rect: UiRect) {
        let clip = to_egui_rect(rect);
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
        self.transform_stack.push((rect, transform));
    }

    fn pop_transform(&mut self) {
        self.transform_stack.pop();
    }

    fn fill_rect(&mut self, rect: UiRect, color: UiColor, radius: CornerRadius) {
        if self.has_transform() {
            self.draw_transformed_polygon(rect, to_egui_color(color), None);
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
        let points = points
            .iter()
            .map(|point| {
                let point = self.transform_point(*point);
                egui::pos2(point.x, point.y)
            })
            .collect();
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
        for point in points {
            let point = self.transform_point(*point);
            mesh.colored_vertex(egui::pos2(point.x, point.y), color);
        }
        mesh.indices.extend_from_slice(indices);
        self.active_painter().add(egui::Shape::mesh(mesh));
    }

    fn stroke_rect(&mut self, rect: UiRect, border: Border, radius: CornerRadius) {
        if self.has_transform() {
            self.stroke_transformed_polygon(rect, border);
            return;
        }
        self.active_painter().rect_stroke(
            to_egui_rect(rect),
            to_egui_radius(radius),
            egui::Stroke::new(border.width, to_egui_color(border.color)),
            egui::StrokeKind::Middle,
        );
    }

    fn draw_image(
        &mut self,
        rect: UiRect,
        texture: Self::TextureId,
        tint: UiColor,
        _radius: CornerRadius,
    ) {
        if self.has_transform() {
            self.draw_transformed_image(rect, texture, tint);
            return;
        }
        self.active_painter().image(
            texture,
            to_egui_rect(rect),
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            to_egui_color(tint),
        );
    }

    fn draw_line(&mut self, start: UiPoint, end: UiPoint, color: UiColor, width: f32) {
        let start = self.transform_point(start);
        let end = self.transform_point(end);
        self.active_painter().line_segment(
            [egui::pos2(start.x, start.y), egui::pos2(end.x, end.y)],
            egui::Stroke::new(width, to_egui_color(color)),
        );
    }

    fn end_frame(&mut self) {
        self.clip_stack.clear();
        self.transform_stack.clear();
    }
}

impl EguiUiBackend<'_> {
    fn active_painter(&self) -> egui::Painter {
        self.clip_stack
            .last()
            .map(|clip| self.painter.with_clip_rect(*clip))
            .unwrap_or_else(|| self.painter.clone())
    }

    fn has_transform(&self) -> bool {
        !self.transform_stack.is_empty()
    }

    fn transform_point(&self, point: UiPoint) -> UiPoint {
        self.transform_stack
            .iter()
            .fold(point, |point, (rect, transform)| {
                project_fake_3d(point, *rect, *transform)
            })
    }

    fn transformed_corners(&self, rect: UiRect) -> [egui::Pos2; 4] {
        [
            self.transform_point(rect.min),
            self.transform_point(UiPoint::new(rect.max.x, rect.min.y)),
            self.transform_point(rect.max),
            self.transform_point(UiPoint::new(rect.min.x, rect.max.y)),
        ]
        .map(|point| egui::pos2(point.x, point.y))
    }

    fn draw_transformed_polygon(
        &self,
        rect: UiRect,
        fill: egui::Color32,
        stroke: Option<egui::Stroke>,
    ) {
        let points = self.transformed_corners(rect).to_vec();
        self.active_painter().add(egui::Shape::convex_polygon(
            points,
            fill,
            stroke.unwrap_or_default(),
        ));
    }

    fn stroke_transformed_polygon(&self, rect: UiRect, border: Border) {
        let points = self.transformed_corners(rect);
        let stroke = egui::Stroke::new(border.width, to_egui_color(border.color));
        let painter = self.active_painter();
        for (start, end) in points
            .iter()
            .copied()
            .zip(points.iter().copied().cycle().skip(1))
            .take(points.len())
        {
            painter.line_segment([start, end], stroke);
        }
    }

    fn draw_transformed_image(&self, rect: UiRect, texture: egui::TextureId, tint: UiColor) {
        let points = self.transformed_corners(rect);
        let uv = [
            egui::pos2(0.0, 0.0),
            egui::pos2(1.0, 0.0),
            egui::pos2(1.0, 1.0),
            egui::pos2(0.0, 1.0),
        ];
        let mut mesh = egui::epaint::Mesh::with_texture(texture);
        let color = to_egui_color(tint);
        let base = mesh.vertices.len() as u32;
        for i in 0..4 {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: points[i],
                uv: uv[i],
                color,
            });
        }
        mesh.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        self.active_painter().add(egui::Shape::mesh(mesh));
    }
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

fn intersect_clip_rect(parent: egui::Rect, child: egui::Rect) -> egui::Rect {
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
pub fn egui_keyboard_events(input: &egui::InputState) -> Vec<calyx_ui::UiKeyboardEvent> {
    use calyx_ui::{UiKey, UiKeyboardEvent};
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
