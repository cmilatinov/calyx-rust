//! The column with the parameters of an animation graph.

use calyx_engine::assets::animation_graph::{AnimationParameter, AnimationParameterValue};
use calyx_engine::ui::{
    column, radio_button, row, sized_box, text, AlignItems, Combobox, DragPhase, EdgeInsets,
    Element, NumberField, ScrollArea, TextField, Theme, UiContext, UiCursor, UiFrame, UiLength,
};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use uuid::Uuid;

use crate::ui::theme::{
    check_box, field, icon, name_list, strong, tool, CONTROL_HEIGHT, GRIP, PANEL_MARGIN, ROW_GAP,
};

pub const ADD: &str = "animator/add-parameter";
/// The kind of value that a dragged parameter carries.
const PARAMETER: &str = "animation-parameter";
/// How long the mark of a trigger stays on after a click.
const TRIGGER_TIME: Duration = Duration::from_secs(3);

/// The kinds of parameters, each with the value a new one has.
const KINDS: [(&str, AnimationParameterValue); 4] = [
    ("Float", AnimationParameterValue::Float(0.0)),
    ("Integer", AnimationParameterValue::Int(0)),
    ("Boolean", AnimationParameterValue::Bool(false)),
    ("Trigger", AnimationParameterValue::Trigger),
];

/// The values of an animator that plays the graph, by the ids of the parameters.
pub type LiveValues = HashMap<Uuid, AnimationParameterValue>;

/// What the column keeps between frames.
#[derive(Default)]
pub struct Parameters {
    /// The parameter whose list of kinds is open.
    choosing_kind: Option<Uuid>,
    /// The trigger the user clicked last, and when.
    triggered: Option<(Uuid, Instant)>,
    /// Before which parameter the dragged one would go.
    drop_at: Option<usize>,
}

/// The id of the `part` of a parameter.
pub fn part(id: Uuid, part: &str) -> String {
    format!("animator/parameter/{id}/{part}")
}

fn kind_name(value: &AnimationParameterValue) -> &'static str {
    match value {
        AnimationParameterValue::Float(_) => KINDS[0].0,
        AnimationParameterValue::Int(_) => KINDS[1].0,
        AnimationParameterValue::Bool(_) => KINDS[2].0,
        AnimationParameterValue::Trigger => KINDS[3].0,
    }
}

impl Parameters {
    /// The column for `parameters`. It shows the value of `live` in place of the one a
    /// parameter starts with.
    pub fn build(
        &self,
        ui: &UiContext,
        theme: &Theme,
        parameters: &[AnimationParameter],
        live: Option<&LiveValues>,
    ) -> Element {
        let header = row()
            .width(UiLength::Fill)
            .flex_shrink(0.0)
            .align_items(AlignItems::Center)
            .padding(EdgeInsets {
                left: PANEL_MARGIN,
                ..EdgeInsets::all(theme.spacing.xs)
            })
            .children([
                strong(theme, "Parameters").width(UiLength::Fill),
                tool(theme, "plus").id(ADD).tooltip(text("Add a parameter")),
            ]);
        let drop_line = |index: usize| {
            let line = sized_box()
                .width(UiLength::Fill)
                .height(UiLength::Px(ROW_GAP))
                .flex_shrink(0.0);
            if self.drop_at == Some(index) {
                line.background(theme.colors.primary.color)
            } else {
                line
            }
        };
        let rows = parameters
            .iter()
            .enumerate()
            .flat_map(|(index, parameter)| {
                let value = live.and_then(|live| live.get(&parameter.id));
                let value = value.unwrap_or(&parameter.value);
                [
                    drop_line(index),
                    self.parameter(ui, theme, parameter, value),
                ]
            });
        let list = ScrollArea::new("animator/parameters")
            .build()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .padding(EdgeInsets {
                top: 0.0,
                ..EdgeInsets::symmetric(theme.spacing.sm, theme.spacing.sm)
            })
            .children(rows)
            .child(drop_line(parameters.len()));
        column()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .children([header, list])
    }

    fn parameter(
        &self,
        ui: &UiContext,
        theme: &Theme,
        parameter: &AnimationParameter,
        value: &AnimationParameterValue,
    ) -> Element {
        let id = parameter.id;
        let kind = kind_name(&parameter.value);
        let kinds = (self.choosing_kind == Some(id))
            .then(|| name_list(ui, &part(id, "kinds"), KINDS.map(|(name, _)| name), kind));
        let kind = field(theme, Combobox::new(part(id, "kind"), kind).build()).children(kinds);
        let number = |value: f64| NumberField::new(part(id, "value"), value);
        let value = match *value {
            AnimationParameterValue::Float(value) => {
                let (min, max) = (f32::MIN.into(), f32::MAX.into());
                let shown = number(value.into())
                    .range(min..=max)
                    .step(0.01)
                    .decimals(3)
                    .min_decimals(1);
                field(theme, shown.build())
            }
            AnimationParameterValue::Int(value) => {
                let (min, max) = (i32::MIN.into(), i32::MAX.into());
                let shown = number(value.into()).range(min..=max).decimals(0);
                field(theme, shown.build())
            }
            AnimationParameterValue::Bool(is_on) => {
                mark(check_box("", is_on).id(part(id, "value")))
            }
            AnimationParameterValue::Trigger => {
                let is_lit = self.triggered.is_some_and(|(triggered, since)| {
                    triggered == id && since.elapsed() < TRIGGER_TIME
                });
                mark(radio_button("", is_lit).id(part(id, "value")))
            }
        };
        let name = TextField::new(part(id, "name"), &parameter.name).placeholder("Name");
        let remove = tool(theme, "bin")
            .id(part(id, "remove"))
            .tooltip(text("Remove the parameter"));
        let line = || row().width(UiLength::Fill).gap(theme.spacing.xs);
        let grip = row()
            .width(UiLength::Px(GRIP))
            .height(UiLength::Px(CONTROL_HEIGHT))
            .flex_shrink(0.0)
            .cursor(UiCursor::Grab)
            .align_items(AlignItems::Center)
            .child(icon("grip", GRIP, theme.colors.muted.on));
        row()
            .id(part(id, "row"))
            .tab_stop(false)
            .draggable(PARAMETER, id.to_string())
            .accept_drops([PARAMETER])
            .width(UiLength::Fill)
            .flex_shrink(0.0)
            .padding(EdgeInsets::symmetric(0.0, theme.spacing.xs))
            .gap(theme.spacing.xs)
            .children([
                grip,
                column()
                    .width(UiLength::Fill)
                    .gap(theme.spacing.xs)
                    .children([
                        line().children([field(theme, name.build()), remove]),
                        line().children([kind, value]),
                    ]),
            ])
    }

    /// Changes `parameters` as the user did in `frame`. Returns the changed values that
    /// belong in `live`, if there is one, and not in the graph.
    pub fn update(
        &mut self,
        frame: &UiFrame,
        parameters: &mut Vec<AnimationParameter>,
        live: Option<&LiveValues>,
    ) -> LiveValues {
        let mut changed = LiveValues::new();
        if frame.clicked(ADD) {
            parameters.push(AnimationParameter::default());
        }
        parameters.retain(|parameter| !frame.clicked(part(parameter.id, "remove")));
        for parameter in parameters.iter_mut() {
            let id = parameter.id;
            if let Some(name) = frame.text(part(id, "name")) {
                if name != parameter.name {
                    parameter.name = name.to_owned();
                }
            }
            if frame.clicked(part(id, "kind")) {
                self.choosing_kind = Some(id);
            }
            if let Some(name) = frame.picked(part(id, "kinds")) {
                let kind = KINDS.into_iter().find(|kind| kind.0 == name);
                if let Some((_, value)) = kind.filter(|kind| kind.0 != kind_name(&parameter.value))
                {
                    parameter.value = value;
                }
            }
            if frame.close_requested(part(id, "kinds")) {
                self.choosing_kind = None;
            }
            let shown = live.and_then(|live| live.get(&id));
            let value = part(id, "value");
            let number = frame.number(value.as_str());
            let is_clicked = frame.clicked(value);
            let value = match *shown.unwrap_or(&parameter.value) {
                AnimationParameterValue::Float(_) => {
                    number.map(|number| AnimationParameterValue::Float(number as f32))
                }
                AnimationParameterValue::Int(_) => {
                    number.map(|number| AnimationParameterValue::Int(number as i32))
                }
                AnimationParameterValue::Bool(is_on) => {
                    is_clicked.then_some(AnimationParameterValue::Bool(!is_on))
                }
                AnimationParameterValue::Trigger => {
                    if is_clicked {
                        self.triggered = Some((id, Instant::now()));
                    }
                    None
                }
            };
            if let Some(value) = value {
                if live.is_some() {
                    changed.insert(id, value);
                } else {
                    parameter.value = value;
                }
            }
        }
        self.update_drag(frame, parameters);
        changed
    }

    /// Moves the parameter the user drops on another before or after that one.
    fn update_drag(&mut self, frame: &UiFrame, parameters: &mut Vec<AnimationParameter>) {
        self.drop_at = None;
        let drag = frame.drag.as_ref();
        let Some(drag) = drag.filter(|drag| drag.value.kind == PARAMETER) else {
            return;
        };
        let at = |id: &str| {
            let mut ids = parameters.iter().map(|parameter| parameter.id);
            ids.position(|parameter| part(parameter, "row") == id)
        };
        let Some(from) = at(drag.source.as_str()) else {
            return;
        };
        let target = drag.target.as_ref();
        let Some((over, place)) =
            target.and_then(|target| Some((at(target.id.as_str())?, target.at)))
        else {
            return;
        };
        let to = over + usize::from(place.y >= 0.5);
        match drag.phase {
            DragPhase::Moving => self.drop_at = Some(to),
            DragPhase::Dropped => {
                let parameter = parameters.remove(from);
                parameters.insert(if to > from { to - 1 } else { to }, parameter);
            }
            DragPhase::Cancelled => {}
        }
    }
}

/// A box to click, in the place of a field.
fn mark(control: Element) -> Element {
    row()
        .width(UiLength::Fill)
        .height(UiLength::Px(CONTROL_HEIGHT))
        .align_items(AlignItems::Center)
        .child(control)
}
