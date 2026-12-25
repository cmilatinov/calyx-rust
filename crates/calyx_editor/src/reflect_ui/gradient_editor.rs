//! The editor of a [`Gradient`] in the inspector: a strip of its colors over the
//! normalized timeline, with a marker under it for each key. The user drags a marker
//! between its neighbours, clicks the strip to add a key, and clicks a marker to edit
//! its color and time. Delete, or the menu of a marker, removes a key, but never the
//! last one.

use calyx_engine::math::{Gradient, GradientKey};
use calyx_engine::ui::{
    custom_paint, Border, CornerRadius, Element, Menu, MenuItem, PaintCommand, Theme, UiColor,
    UiFrame, UiKey, UiKeyboardEvent, UiLength, UiPoint, UiRect, UiSize,
};
use nalgebra_glm::{vec4, Vec4};

use super::curve_editor::{pressed, KeyDrag, KEY_STEP};
use super::inspector_ui::{InspectorUi, Number};
use crate::ui::theme::{CONTROL_HEIGHT, POPUP_MOTION};

const STRIP_HEIGHT: f32 = 20.0;
const MARKER: UiSize = UiSize {
    width: 10.0,
    height: 13.0,
};
/// How high the tip of a marker is, which points at the time of its key.
const TIP: f32 = 4.0;
/// The side of a square of the board behind the colors, which shows through where they
/// are not opaque.
const SQUARE: f32 = 5.0;

impl InspectorUi<'_> {
    /// The strip of `gradient` with its keys, and the fields of the selected one.
    pub fn gradient(&mut self, gradient: &mut Gradient) {
        let strip = self.part("strip");
        let menu = |index: usize| format!("{strip}:key:{index}");
        let delete = self.part("delete");
        let open = (0..gradient.keys.len())
            .find_map(|index| Some((index, self.view().popup(&menu(index))?)));
        let selected = self.selected_key(gradient);
        let disabled = self.is_disabled();
        self.add(|ui, _| {
            let menu = open.map(|(index, at)| {
                let item = MenuItem::new(&*delete, "Delete key");
                let item = match gradient.keys.len() {
                    0 | 1 => item.disabled("A gradient has at least one key"),
                    _ => item,
                };
                let menu = Menu::new(menu(index)).at(at).items([item]).build();
                menu.enter(POPUP_MOTION).leave(POPUP_MOTION)
            });
            let colors = Colors::new(ui.theme());
            let shown = gradient.clone();
            custom_paint(move |rect| {
                let (strip, _) = parts(rect);
                let mut commands = paint_strip(strip, &shown);
                commands.extend(paint_markers(strip, &shown, selected, colors));
                commands
            })
            .id(&*strip)
            .width(UiLength::Fill)
            .height(UiLength::Px(STRIP_HEIGHT + MARKER.height))
            .disabled(disabled)
            .children(menu)
        });

        if let Some(frame) = self.frame() {
            let mut remove = None;
            if let Some((index, _)) = open {
                remove = frame.clicked(&*delete).then_some(index);
                if frame.close_requested(menu(index)) {
                    if let Some(view) = self.view_mut() {
                        view.close_popup();
                    }
                }
            }
            let keys = frame.response(&*strip).keyboard;
            if keys.contains(&UiKeyboardEvent::Key(UiKey::Delete)) {
                remove = remove.or(selected);
            }
            if let Some(index) = remove.filter(|_| gradient.keys.len() > 1) {
                gradient.keys.remove(index);
                self.select_key(None);
                self.report_change();
                return;
            }
            self.read_strip(frame, &strip, gradient);
            let at = frame.right_clicked(&*strip);
            let key = at.zip(node_rect(frame, &strip));
            let key = key.and_then(|(at, rect)| marker_at(rect, gradient, at));
            if let (Some(at), Some(key), Some(view)) = (at, key, self.view_mut()) {
                view.open_popup(menu(key), at);
            }
        }
        if let Some(index) = self.selected_key(gradient) {
            self.key_fields(gradient, index);
        }
    }

    fn selected_key(&self, gradient: &Gradient) -> Option<usize> {
        let selected = self.view().gradient_keys.get(self.id()).copied();
        selected.filter(|index| *index < gradient.keys.len())
    }

    fn select_key(&mut self, key: Option<usize>) {
        let id = self.id().to_owned();
        if let Some(view) = self.view_mut() {
            match key {
                Some(key) => view.gradient_keys.insert(id, key),
                None => view.gradient_keys.remove(&id),
            };
        }
    }

    /// Selects and drags the key of a marker, and adds one where the user clicks the strip.
    fn read_strip(&mut self, frame: &UiFrame, element: &str, gradient: &mut Gradient) {
        let Some((rect, pointer)) = node_rect(frame, element).zip(frame.pointer) else {
            self.end_key_drag(frame, element);
            return;
        };
        let (strip, _) = parts(rect);
        let time = TimeSpan::new(strip).to_time(pointer.x);
        if pressed(frame, element) {
            if let Some(index) = marker_at(rect, gradient, pointer) {
                self.select_key(Some(index));
                let drag = KeyDrag::new(self.id().to_owned(), index);
                if let Some(view) = self.view_mut() {
                    view.key_drag = Some(drag);
                }
            }
        }
        let dragged = self.dragged_key().map(|drag| drag.index);
        if let Some(index) = dragged.filter(|index| *index < gradient.keys.len()) {
            if frame.response(element).dragged {
                let (min, max) = time_bounds(gradient, index);
                let time = time.clamp(min, max);
                let changed = gradient.keys[index].time != time;
                gradient.keys[index].time = time;
                self.report_key_drag(changed);
            }
        } else if frame.clicked(element) && strip.contains(pointer) {
            let key = GradientKey::new(time, gradient.evaluate(time));
            let index = gradient.insert(key);
            self.select_key(Some(index));
            self.report_change();
        }
        self.end_key_drag(frame, element);
    }

    /// The color and the time of the key at `index`.
    fn key_fields(&mut self, gradient: &mut Gradient, index: usize) {
        let (min, max) = time_bounds(gradient, index);
        let key = &mut gradient.keys[index];
        let shown = color(key.color);
        self.named("Color", |ui| {
            if let Some(picked) = ui.pick_color(shown) {
                let part = |byte: u8| f32::from(byte) / 255.0;
                key.color = vec4(
                    part(picked.r),
                    part(picked.g),
                    part(picked.b),
                    part(picked.a),
                );
            }
        });
        let time = Number::step(KEY_STEP).range(min.into(), max.into());
        self.named("Time", |ui| ui.float(&mut key.time, time));
    }

    /// The colors of `gradient`, only to look at.
    pub fn gradient_preview(&mut self, gradient: &Gradient) {
        self.add(|_, _| {
            let shown = gradient.clone();
            let paint = move |rect: UiRect| {
                let mut strip = rect;
                strip.min.y += TIP;
                strip.max.y -= TIP;
                paint_strip(strip, &shown)
            };
            let preview: Element = custom_paint(paint);
            preview
                .width(UiLength::Fill)
                .height(UiLength::Px(CONTROL_HEIGHT))
        });
    }
}

/// The rectangle of the element `id` in points of the view.
fn node_rect(frame: &UiFrame, id: &str) -> Option<UiRect> {
    let node = frame.layout.find(&id.into())?;
    Some(node.rect.scaled(node.scale))
}

/// The strip and the row of the markers in the rectangle of the editor.
fn parts(rect: UiRect) -> (UiRect, UiRect) {
    let share = STRIP_HEIGHT / (STRIP_HEIGHT + MARKER.height);
    let middle = rect.min.y + rect.height() * share;
    let (mut strip, mut markers) = (rect, rect);
    strip.max.y = middle;
    markers.min.y = middle;
    (strip, markers)
}

/// The key whose marker is at `point`, the one on top where several are.
fn marker_at(rect: UiRect, gradient: &Gradient, point: UiPoint) -> Option<usize> {
    let (strip, markers) = parts(rect);
    let span = TimeSpan::new(strip);
    let is_near = |key: &GradientKey| (span.to_x(key.time) - point.x).abs() <= MARKER.width / 2.0;
    let is_over = markers.contains(point);
    let key = gradient.keys.iter().rposition(is_near);
    key.filter(|_| is_over)
}

/// Where the times of a gradient are along its strip.
struct TimeSpan {
    left: f32,
    width: f32,
}

impl TimeSpan {
    /// Half a marker is left free at both ends, so that the markers there do not stick
    /// out.
    fn new(strip: UiRect) -> Self {
        let inset = (MARKER.width / 2.0).min(strip.width() / 2.0);
        Self {
            left: strip.min.x + inset,
            width: (strip.width() - 2.0 * inset).max(f32::EPSILON),
        }
    }

    fn to_x(&self, time: f32) -> f32 {
        self.left + time.clamp(0.0, 1.0) * self.width
    }

    fn to_time(&self, x: f32) -> f32 {
        ((x - self.left) / self.width).clamp(0.0, 1.0)
    }
}

/// The times that the key at `index` can have between its neighbours.
fn time_bounds(gradient: &Gradient, index: usize) -> (f32, f32) {
    let before = index.checked_sub(1);
    let before = before.and_then(|index| gradient.keys.get(index));
    let min = before.map_or(0.0, |key| key.time);
    let max = gradient.keys.get(index + 1).map_or(1.0, |key| key.time);
    (min.clamp(0.0, 1.0), max.clamp(0.0, 1.0))
}

fn color(color: Vec4) -> UiColor {
    let byte = |part: f32| (part.clamp(0.0, 1.0) * 255.0).round() as u8;
    UiColor::rgba(byte(color.x), byte(color.y), byte(color.z), byte(color.w))
}

#[derive(Clone, Copy)]
struct Colors {
    marker: UiColor,
    selected: UiColor,
}

impl Colors {
    fn new(theme: &Theme) -> Self {
        Self {
            marker: theme.colors.muted.on,
            selected: theme.colors.primary.color,
        }
    }
}

/// The colors of `gradient` over a board of light and dark squares.
fn paint_strip(rect: UiRect, gradient: &Gradient) -> Vec<PaintCommand> {
    let (light, dark) = (
        UiColor::rgba(204, 204, 204, 255),
        UiColor::rgba(140, 140, 140, 255),
    );
    let fill = |rect, color| PaintCommand::FillRect {
        rect,
        color,
        radius: CornerRadius::all(0.0),
    };
    let mut commands = vec![PaintCommand::PushClip(rect), fill(rect, light)];
    let columns = (rect.width() / SQUARE).ceil() as usize;
    let rows = (rect.height() / SQUARE).ceil() as usize;
    for row in 0..rows {
        for column in (row % 2..columns).step_by(2) {
            let corner = UiPoint::new(
                rect.min.x + column as f32 * SQUARE,
                rect.min.y + row as f32 * SQUARE,
            );
            let square = UiRect::from_min_size(corner, UiSize::new(SQUARE, SQUARE));
            commands.push(fill(square, dark));
        }
    }

    let span = TimeSpan::new(rect);
    let samples = (rect.width() / 2.0).ceil().max(1.0) as u32;
    let mut mesh = (Vec::new(), Vec::new(), Vec::new());
    for step in 0..=samples {
        let x = rect.min.x + rect.width() * step as f32 / samples as f32;
        let sample = color(gradient.evaluate(span.to_time(x)));
        for y in [rect.min.y, rect.max.y] {
            mesh.0.push(UiPoint::new(x, y));
            mesh.1.push(sample);
        }
        if step > 0 {
            let first = 2 * step;
            let corners = [first - 2, first - 1, first, first - 1, first + 1, first];
            mesh.2.extend(corners);
        }
    }
    let (points, colors, indices) = mesh;
    commands.push(PaintCommand::ColorMesh {
        points,
        colors,
        indices,
    });
    commands.push(PaintCommand::PopClip);
    commands
}

/// The marker of each key: a tip at its time over a box with its color, opaque.
fn paint_markers(
    strip: UiRect,
    gradient: &Gradient,
    selected: Option<usize>,
    colors: Colors,
) -> Vec<PaintCommand> {
    let span = TimeSpan::new(strip);
    let half = MARKER.width / 2.0;
    let markers = gradient.keys.iter().enumerate().map(|(index, key)| {
        let x = span.to_x(key.time);
        let edge = match selected == Some(index) {
            true => colors.selected,
            false => colors.marker,
        };
        // Clear of the strip.
        let top = strip.max.y + 1.0;
        let tip = PaintCommand::FillPolygon {
            points: vec![
                UiPoint::new(x, top),
                UiPoint::new(x + half, top + TIP),
                UiPoint::new(x - half, top + TIP),
            ],
            color: edge,
        };
        let rect = UiRect::from_min_size(
            UiPoint::new(x - half, top + TIP),
            UiSize::new(MARKER.width, MARKER.height - TIP - 1.0),
        );
        let radius = CornerRadius::all(1.0);
        let opaque = Vec4::new(key.color.x, key.color.y, key.color.z, 1.0);
        let fill = PaintCommand::FillRect {
            rect,
            color: color(opaque),
            radius,
        };
        let border = Border::solid(edge, 1.0);
        let edge = PaintCommand::StrokeRect {
            rect,
            border,
            radius,
        };
        [tip, fill, edge]
    });
    markers.flatten().collect()
}

#[cfg(test)]
mod tests;
