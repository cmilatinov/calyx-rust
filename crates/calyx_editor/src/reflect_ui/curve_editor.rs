//! The editor of a [`Curve`] in the inspector: its graph over the normalized timeline.
//! The user drags a key between its neighbours, double-clicks the graph to add one, and
//! right-clicks a key to type its time and value, to pick its interpolation or to
//! delete it.

use calyx_engine::math::{Curve, CurveInterpolation, CurveKey};
use calyx_engine::ui::{
    column, custom_paint, radio_button, Border, CornerRadius, EdgeInsets, EventPhase, PaintCommand,
    PointerEventKind, Popover, Theme, UiColor, UiFrame, UiLength, UiPoint, UiRect, UiSize,
};

use super::inspector_ui::{InspectorUi, Number};
use super::type_inspector::InspectorResponse;
use crate::ui::theme::{
    action, hairline, option_room, CONTROL_HEIGHT, CURVE_HEIGHT, CURVE_KEY, CURVE_KEY_REACH,
    CURVE_LINE, KEY_MENU_WIDTH, POPUP_MOTION, THIN_LINE,
};

/// The share of the values left empty above and below the keys.
const VALUE_PADDING: f32 = 0.1;
/// How much a drag across a field changes the time or the value of a key.
pub const KEY_STEP: f64 = 0.01;

const INTERPOLATIONS: [(CurveInterpolation, &str); 3] = [
    (CurveInterpolation::Constant, "Constant"),
    (CurveInterpolation::Linear, "Linear"),
    (CurveInterpolation::Smooth, "Smooth"),
];

/// A key that the user drags.
#[derive(Clone, Debug)]
pub struct KeyDrag {
    /// The editor of the key.
    pub editor: String,
    pub index: usize,
    /// The values the graph shows. They stay the same during the drag, so that the key
    /// stays under the pointer.
    range: ValueRange,
}

impl KeyDrag {
    pub fn new(editor: String, index: usize) -> Self {
        let range = ValueRange { min: 0.0, max: 1.0 };
        Self {
            editor,
            index,
            range,
        }
    }
}

impl InspectorUi<'_> {
    /// The key of the editor at hand that the user drags.
    pub(super) fn dragged_key(&self) -> Option<&KeyDrag> {
        let drag = self.view().key_drag.as_ref();
        drag.filter(|drag| drag.editor == self.id())
    }

    /// Lets go of the dragged key of the editor at hand once the pointer is up.
    pub(super) fn end_key_drag(&mut self, frame: &UiFrame, element: &str) {
        if self.dragged_key().is_none() || frame.response(element).pressed {
            return;
        }
        if let Some(view) = self.view_mut() {
            view.key_drag = None;
        }
        self.report(InspectorResponse {
            drag_stopped: true,
            ..InspectorResponse::NONE
        });
    }

    /// Reports a frame of the drag of a key.
    pub(super) fn report_key_drag(&mut self, changed: bool) {
        self.report(InspectorResponse {
            changed,
            drag_started: changed,
            drag_stopped: false,
        });
    }

    /// The graph of `curve` with its keys, whose values the user changes as `values` says.
    pub fn curve(&mut self, curve: &mut Curve, values: Number) {
        let graph = self.part("graph");
        let menu = |index: usize| format!("{graph}:key:{index}");
        let open = (0..curve.keys.len())
            .find_map(|index| Some((index, self.view().popup(&menu(index))?)))
            .filter(|_| !self.is_disabled());
        let mut remove = None;
        let fields = self.elements_of(|ui| {
            if let Some((index, _)) = open {
                if key_fields(ui, curve, index, values) {
                    remove = Some(index);
                }
            }
        });

        let dragged = self.dragged_key().map(|drag| drag.index);
        let range = self.shown_range(curve);
        let disabled = self.is_disabled();
        self.add(|ui, _| {
            let popover = open.map(|(index, at)| {
                let fields = column()
                    .width(UiLength::Px(KEY_MENU_WIDTH))
                    .gap(ui.theme().spacing.sm)
                    .children(fields);
                let popover = Popover::new(menu(index)).at(at).build().child(fields);
                popover.enter(POPUP_MOTION).leave(POPUP_MOTION)
            });
            let colors = Colors::new(ui.theme(), disabled);
            let shown = curve.clone();
            custom_paint(move |rect| paint(rect, range, &shown, dragged, colors))
                .id(&*graph)
                .width(UiLength::Fill)
                .height(UiLength::Px(CURVE_HEIGHT))
                .background(ui.theme().text_field.resting.background)
                .radius(CornerRadius::all(ui.theme().corners.sm))
                .disabled(disabled)
                .children(popover)
        });

        let Some(frame) = self.frame() else {
            return;
        };
        if let Some((index, _)) = open {
            if remove.is_some() || frame.close_requested(menu(index)) {
                if let Some(view) = self.view_mut() {
                    view.close_popup();
                }
            }
        }
        if let Some(index) = remove {
            curve.keys.remove(index);
            self.report_change();
            return;
        }
        self.read_graph(frame, &graph, curve, values);
        if let Some(at) = frame.right_clicked(&*graph) {
            let key = Graph::of(frame, &graph, range).and_then(|it| it.key_at(curve, at));
            if let (Some(key), Some(view)) = (key, self.view_mut()) {
                view.open_popup(menu(key), at);
            }
        }
    }

    /// The values the graph of `curve` shows.
    fn shown_range(&self, curve: &Curve) -> ValueRange {
        self.dragged_key()
            .map_or_else(|| ValueRange::fit(curve), |drag| drag.range)
    }

    /// Drags a key of the graph and adds one where the user double-clicks.
    fn read_graph(&mut self, frame: &UiFrame, element: &str, curve: &mut Curve, values: Number) {
        let range = self.shown_range(curve);
        let place = Graph::of(frame, element, range).zip(frame.pointer);
        let Some((graph, pointer)) = place else {
            self.end_key_drag(frame, element);
            return;
        };
        if pressed(frame, element) {
            let (editor, key) = (self.id().to_owned(), graph.key_at(curve, pointer));
            if let (Some(index), Some(view)) = (key, self.view_mut()) {
                view.key_drag = Some(KeyDrag {
                    editor,
                    index,
                    range,
                });
            }
        }
        let dragged = self.dragged_key().map(|drag| drag.index);
        if let Some(index) = dragged.filter(|index| *index < curve.keys.len()) {
            if frame.response(element).dragged {
                let (time, value) = graph.to_curve(pointer);
                let (min, max) = time_bounds(curve, index);
                let (time, value) = (time.clamp(min, max), values.limit(value));
                let key = &mut curve.keys[index];
                let changed = key.time != time || key.value != value;
                (key.time, key.value) = (time, value);
                self.report_key_drag(changed);
            }
        }
        self.end_key_drag(frame, element);

        if frame.double_clicked(element) && graph.key_at(curve, pointer).is_none() {
            let (time, value) = graph.to_curve(pointer);
            let value = values.limit(value);
            let before = curve.keys.partition_point(|key| key.time <= time);
            let interpolation = before
                .checked_sub(1)
                .map_or(CurveInterpolation::Linear, |index| {
                    curve.keys[index].interpolation
                });
            curve.insert(CurveKey::new(time, value).with_interpolation(interpolation));
            self.report_change();
        }
    }

    /// `curve` as a line, only to look at.
    pub fn curve_preview(&mut self, curve: &Curve) {
        let disabled = self.is_disabled();
        self.add(|ui, _| {
            let colors = Colors::new(ui.theme(), disabled);
            let shown = curve.clone();
            let paint = move |rect| {
                let range = ValueRange::fit(&shown);
                line(Graph { rect, range }, &shown, colors.line)
            };
            custom_paint(paint)
                .width(UiLength::Fill)
                .height(UiLength::Px(CONTROL_HEIGHT))
        });
    }
}

/// Whether the user pressed `element` in this frame.
pub fn pressed(frame: &UiFrame, element: &str) -> bool {
    frame.events.iter().any(|event| {
        event.kind == PointerEventKind::PointerDown
            && event.phase == EventPhase::Target
            && event.target.as_str() == element
    })
}

/// The fields of the key at `index`. Returns whether the user asked to delete it.
fn key_fields(ui: &mut InspectorUi, curve: &mut Curve, index: usize, values: Number) -> bool {
    let (min, max) = time_bounds(curve, index);
    let can_remove = curve.keys.len() > 1;
    let key = &mut curve.keys[index];
    let time = Number::step(KEY_STEP).range(min.into(), max.into());
    ui.named("Time", |ui| ui.float(&mut key.time, time));
    ui.named("Value", |ui| ui.float(&mut key.value, values));
    for (interpolation, name) in INTERPOLATIONS {
        let id = ui.part(name);
        let is_chosen = key.interpolation == interpolation;
        ui.add(|ui, _| option_room(ui.theme(), radio_button(name, is_chosen).id(&*id)));
        if !is_chosen && ui.frame().is_some_and(|frame| frame.clicked(&*id)) {
            key.interpolation = interpolation;
            ui.report_change();
        }
    }
    let delete = ui.part("delete");
    ui.add(|ui, _| hairline(ui.theme()));
    ui.add(|ui, _| {
        action(ui.theme(), "Delete key")
            .id(&*delete)
            .width(UiLength::Fill)
            .disabled(!can_remove)
    });
    ui.frame().is_some_and(|frame| frame.clicked(&*delete))
}

/// The values a graph shows, with `min < max`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ValueRange {
    min: f32,
    max: f32,
}

impl ValueRange {
    /// Room for the keys of `curve`, and at least for 0 to 1.
    fn fit(curve: &Curve) -> Self {
        let (mut min, mut max) = curve.value_range().unwrap_or((0.0, 1.0));
        if max - min < 1.0 {
            min = min.min(0.0);
            max = max.max(1.0);
        }
        let padding = (max - min) * VALUE_PADDING;
        Self {
            min: min - padding,
            max: max + padding,
        }
    }
}

/// Where the times and the values of a curve are on screen.
#[derive(Clone, Copy)]
struct Graph {
    rect: UiRect,
    range: ValueRange,
}

impl Graph {
    /// The graph that the rectangle `rect` holds, with room for the keys at its edges.
    fn new(rect: UiRect, range: ValueRange) -> Self {
        let rect = rect.inset(EdgeInsets::all(CURVE_KEY));
        Self { rect, range }
    }

    /// The graph in the element `id`, in points of the view.
    fn of(frame: &UiFrame, id: &str, range: ValueRange) -> Option<Self> {
        let node = frame.layout.find(&id.into())?;
        Some(Self::new(node.rect.scaled(node.scale), range))
    }

    fn to_screen(self, time: f32, value: f32) -> UiPoint {
        let y = (value - self.range.min) / (self.range.max - self.range.min);
        UiPoint::new(
            self.rect.min.x + time * self.rect.width(),
            self.rect.max.y - y * self.rect.height(),
        )
    }

    fn to_curve(self, point: UiPoint) -> (f32, f32) {
        let time = (point.x - self.rect.min.x) / self.rect.width().max(f32::EPSILON);
        let y = (self.rect.max.y - point.y) / self.rect.height().max(f32::EPSILON);
        (
            time.clamp(0.0, 1.0),
            self.range.min + y * (self.range.max - self.range.min),
        )
    }

    /// The key nearest to `point` that is in reach of it.
    fn key_at(self, curve: &Curve, point: UiPoint) -> Option<usize> {
        let distance = |key: &CurveKey| {
            let at = self.to_screen(key.time, key.value);
            (at.x - point.x).hypot(at.y - point.y)
        };
        let keys = curve.keys.iter().map(distance).enumerate();
        keys.filter(|(_, distance)| *distance <= CURVE_KEY_REACH)
            .min_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(index, _)| index)
    }
}

/// The times that the key at `index` can have between its neighbours.
fn time_bounds(curve: &Curve, index: usize) -> (f32, f32) {
    let before = index.checked_sub(1).and_then(|index| curve.keys.get(index));
    let min = before.map_or(0.0, |key| key.time);
    let max = curve.keys.get(index + 1).map_or(1.0, |key| key.time);
    (min.clamp(0.0, 1.0), max.clamp(0.0, 1.0))
}

#[derive(Clone, Copy)]
struct Colors {
    line: UiColor,
    grid: UiColor,
    key: UiColor,
    dragged: UiColor,
    edge: UiColor,
}

impl Colors {
    fn new(theme: &Theme, disabled: bool) -> Self {
        let faint = theme.text_field.disabled.text;
        let accent = theme.colors.primary.color;
        Self {
            line: if disabled { faint } else { accent },
            grid: theme.buttons.secondary.pressed.background,
            key: if disabled {
                faint
            } else {
                theme.colors.surface.on
            },
            dragged: accent,
            edge: theme.text_field.resting.background,
        }
    }
}

/// `curve` as a line.
fn line(graph: Graph, curve: &Curve, color: UiColor) -> Vec<PaintCommand> {
    let samples = (graph.rect.width() / 2.0).ceil().max(2.0) as usize;
    let point = |step: usize| {
        let time = step as f32 / samples as f32;
        graph.to_screen(time, curve.evaluate(time))
    };
    (0..samples)
        .map(|step| PaintCommand::Line {
            start: point(step),
            end: point(step + 1),
            color,
            width: CURVE_LINE,
        })
        .collect()
}

fn paint(
    rect: UiRect,
    range: ValueRange,
    curve: &Curve,
    dragged: Option<usize>,
    colors: Colors,
) -> Vec<PaintCommand> {
    let graph = Graph::new(rect, range);
    let grid = |start, end| PaintCommand::Line {
        start,
        end,
        color: colors.grid,
        width: THIN_LINE,
    };
    let mut commands = vec![PaintCommand::PushClip(rect)];
    commands.extend((1..4).map(|quarter| {
        let x = graph.to_screen(quarter as f32 / 4.0, 0.0).x;
        grid(UiPoint::new(x, rect.min.y), UiPoint::new(x, rect.max.y))
    }));
    if range.min < 0.0 && range.max > 0.0 {
        let y = graph.to_screen(0.0, 0.0).y;
        commands.push(grid(
            UiPoint::new(rect.min.x, y),
            UiPoint::new(rect.max.x, y),
        ));
    }
    commands.extend(line(graph, curve, colors.line));
    for (index, key) in curve.keys.iter().enumerate() {
        let middle = graph.to_screen(key.time, key.value);
        let side = 2.0 * CURVE_KEY;
        let corner = UiPoint::new(middle.x - CURVE_KEY, middle.y - CURVE_KEY);
        let rect = UiRect::from_min_size(corner, UiSize::new(side, side));
        let radius = CornerRadius::all(CURVE_KEY);
        let is_dragged = dragged == Some(index);
        commands.push(PaintCommand::FillRect {
            rect,
            color: if is_dragged {
                colors.dragged
            } else {
                colors.key
            },
            radius,
        });
        commands.push(PaintCommand::StrokeRect {
            rect,
            border: Border::solid(colors.edge, THIN_LINE),
            radius,
        });
    }
    commands.push(PaintCommand::PopClip);
    commands
}

#[cfg(test)]
mod tests;
