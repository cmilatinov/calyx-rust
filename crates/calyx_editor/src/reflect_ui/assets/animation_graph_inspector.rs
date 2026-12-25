//! Editing animation graphs: their parameters, and the states and transitions that the
//! user selects in the Animator.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use calyx_engine::assets::animation::Animation;
use calyx_engine::assets::animation_graph::{
    AnimationClip, AnimationCondition, AnimationGraph, AnimationMotion, AnimationNode,
    AnimationParameter, AnimationParameterCondition, AnimationParameterValue, BlendTree,
    BlendTreeMotion, BoolCondition, FloatCondition, IntCondition,
};
use calyx_engine::assets::{AssetAccess, AssetRegistry};
use calyx_engine::reflect::ReflectDefault;
use calyx_engine::ui::ListOption;
use calyx_engine::utils::TypeUuid;
use calyx_engine::Reflect;
use egui::{ComboBox, DragValue, Id, Ui};
use re_ui::list_item::{LabelContent, ListItem, PropertyContent};
use re_ui::UiExt;
use uuid::Uuid;

use crate::asset_open::{AssetOpenOutcome, AssetOpener, ReflectAssetOpener};
use crate::panel::PanelId;
use crate::reflect_ui::asset_inspector::{
    AssetInspector, AssetInspectorContext, ReflectAssetInspector,
};
use crate::reflect_ui::inspector_ui::{InspectorUi, Number, Picker};
use crate::session::EditorSession;
use crate::widgets::{List, ListItemContext};

/// The room for the parameter of a condition, what it is compared with and how.
const CONDITION_WIDTH: f32 = 250.0;

#[derive(Default, Clone, TypeUuid, Reflect)]
#[reflect(Default, AssetInspector, AssetOpener)]
pub struct AnimationGraphInspector;

/// An animation graph opens in the Animator panel, which draws the selected
/// graph.
impl AssetOpener for AnimationGraphInspector {
    fn target_type_uuid(&self) -> Uuid {
        AnimationGraph::type_uuid()
    }

    fn open(&self, session: &mut EditorSession, asset_id: Uuid) -> AssetOpenOutcome {
        session.select_asset(asset_id);
        session.focus_panel(PanelId::Animator);
        AssetOpenOutcome::Opened
    }
}

impl AssetInspector for AnimationGraphInspector {
    fn target_type_uuid(&self) -> Uuid {
        AnimationGraph::type_uuid()
    }

    fn show(&self, ui: &mut InspectorUi, ctx: &AssetInspectorContext) {
        let assets = ctx.game.registries.assets();
        if let Ok(graph) = assets.load_by_id::<AnimationGraph>(ctx.asset_id) {
            Self::show_graph(ui, &mut graph.write());
        }
    }
}

impl AnimationGraphInspector {
    fn show_graph(ui: &mut InspectorUi, graph: &mut AnimationGraph) {
        let nodes: Vec<_> = graph.graph.node_weights().collect();
        let named = nodes.iter().map(|node| (node.id, node.name.as_str()));
        let mut start = graph.start_node.unwrap_or_default();
        ui.named("Start Node", |ui| pick(ui, &mut start, named));
        if graph.start_node.unwrap_or_default() != start {
            graph.start_node = Some(start);
        }
        ui.value("parameters", "Parameters", |ui| {
            let new = AnimationParameter::default;
            ui.list(&mut graph.parameters, "Parameter", new, |ui, parameter| {
                ui.fold(|_| {}, |ui| Self::parameter(ui, parameter));
            });
        });
    }

    fn parameter(ui: &mut InspectorUi, parameter: &mut AnimationParameter) {
        ui.named("Name", |ui| ui.text(&mut parameter.name));
        let kinds = [
            AnimationParameterValue::Float(0.0),
            AnimationParameterValue::Int(0),
            AnimationParameterValue::Bool(false),
            AnimationParameterValue::Trigger,
        ];
        let chosen = match parameter.value {
            AnimationParameterValue::Float(_) => 0,
            AnimationParameterValue::Int(_) => 1,
            AnimationParameterValue::Bool(_) => 2,
            AnimationParameterValue::Trigger => 3,
        };
        let mut picked = None;
        ui.named("Type", |ui| {
            picked = ui.choice(chosen, &["Float", "Integer", "Boolean", "Trigger"]);
        });
        // A trigger has no value to set.
        match &mut parameter.value {
            AnimationParameterValue::Float(value) => {
                ui.named("Value", |ui| ui.float(value, Number::step(0.01)));
            }
            AnimationParameterValue::Int(value) => ui.named("Value", |ui| integer(ui, value)),
            AnimationParameterValue::Bool(value) => ui.named("Value", |ui| ui.toggle(value)),
            AnimationParameterValue::Trigger => {}
        }
        if let Some(picked) = picked {
            parameter.value = kinds[picked];
            ui.report_change();
        }
    }

    /// Shows the state `id` of `graph`.
    pub fn show_node(
        ui: &mut InspectorUi,
        assets: &AssetRegistry,
        graph: &mut AnimationGraph,
        id: Uuid,
    ) {
        let AnimationGraph {
            graph, parameters, ..
        } = graph;
        let Some(AnimationNode { name, motion, .. }) =
            graph.node_weights_mut().find(|node| node.id == id)
        else {
            return;
        };
        ui.named("ID", |ui| ui.fixed_text(&id.to_string()));
        ui.named("Name", |ui| ui.text(name));
        Self::motion(ui, assets, parameters, motion);
    }

    fn motion(
        ui: &mut InspectorUi,
        assets: &AssetRegistry,
        parameters: &[AnimationParameter],
        motion: &mut AnimationMotion,
    ) {
        match motion {
            AnimationMotion::AnimationClip(AnimationClip { animation, speed }) => {
                ui.named("Animation", |ui| {
                    if ui.asset(animation.id_mut(), Animation::type_uuid(), assets) {
                        animation.clear_cache();
                    }
                });
                ui.named("Speed", |ui| ui.float(speed, Number::step(0.01)));
            }
            AnimationMotion::BlendTree1D(BlendTree {
                parameters: axes,
                motions,
            }) => {
                axes.resize(1, Uuid::nil());
                let floats = parameters.iter().filter(|it| it.value.is_float());
                let floats = floats.map(|it| (it.id, it.name.as_str()));
                let options = std::iter::once((Uuid::nil(), "None")).chain(floats);
                ui.named("Parameter", |ui| pick(ui, &mut axes[0], options));
                ui.value("motions", "Motions", |ui| {
                    let new = BlendTreeMotion::default;
                    ui.list(motions, "Motion", new, |ui, blended| {
                        ui.fold(
                            |_| {},
                            |ui| {
                                Self::motion(ui, assets, parameters, &mut blended.motion);
                                let [threshold] = &mut blended.threshold;
                                ui.named("Threshold", |ui| {
                                    ui.float(threshold, Number::step(0.1));
                                });
                            },
                        );
                    });
                });
            }
            AnimationMotion::BlendTree2D(_) => {}
        }
    }

    /// Shows the transition `id` of `graph`.
    pub fn show_transition(ui: &mut InspectorUi, graph: &mut AnimationGraph, id: Uuid) {
        let AnimationGraph {
            graph, parameters, ..
        } = graph;
        let Some(edge) = graph.edge_indices().find(|edge| graph[*edge].id == id) else {
            return;
        };
        let Some((source, target)) = graph.edge_endpoints(edge) else {
            return;
        };
        ui.note(&format!("{} -> {}", graph[source].name, graph[target].name));
        let transition = &mut graph[edge];
        ui.named("Name", |ui| ui.text(&mut transition.name));
        ui.named("Has Exit Time", |ui| {
            ui.toggle(&mut transition.has_exit_time)
        });
        ui.disabled_if(!transition.has_exit_time, |ui| {
            ui.named("Exit Time", |ui| {
                ui.float(&mut transition.exit_time, Number::step(0.01));
            });
        });
        ui.named("Duration", |ui| {
            ui.float(&mut transition.duration, Number::step(0.01));
        });
        ui.value("conditions", "Conditions", |ui| {
            let new = AnimationParameterCondition::default;
            ui.list(&mut transition.conditions, "Condition", new, |ui, it| {
                ui.row(|ui| Self::condition(ui, parameters, it));
            });
        });
    }

    /// The parameter of a condition, and what is asked of its value.
    fn condition(
        ui: &mut InspectorUi,
        parameters: &[AnimationParameter],
        AnimationParameterCondition {
            parameter,
            condition,
        }: &mut AnimationParameterCondition,
    ) {
        ui.needs(CONDITION_WIDTH);
        let named = parameters.iter().map(|it| (it.id, it.name.as_str()));
        ui.disabled_if(parameters.is_empty(), |ui| {
            ui.value("parameter", "", |ui| pick(ui, parameter, named));
        });
        let Some(found) = parameters.iter().find(|it| it.id == *parameter) else {
            return;
        };
        fit_condition(condition, found.value);
        let mut kind = |ui: &mut InspectorUi, chosen: usize, names: &[&str]| {
            let mut picked = None;
            ui.kind(|ui| picked = ui.value("condition", "", |ui| ui.choice(chosen, names)));
            if picked.is_some() {
                ui.report_change();
            }
            picked
        };
        // Another comparison starts from zero.
        match condition {
            AnimationCondition::Float(compared) => {
                let (chosen, value) = match compared {
                    FloatCondition::Less(value) => (0, value),
                    FloatCondition::Greater(value) => (1, value),
                };
                let picked = kind(ui, chosen, &["<", ">"]);
                ui.value("value", "", |ui| ui.float(value, Number::step(1.0)));
                match picked {
                    Some(0) => *compared = FloatCondition::Less(0.0),
                    Some(_) => *compared = FloatCondition::Greater(0.0),
                    None => {}
                }
            }
            AnimationCondition::Int(compared) => {
                let (chosen, value) = match compared {
                    IntCondition::Less(value) => (0, value),
                    IntCondition::Greater(value) => (1, value),
                    IntCondition::Equal(value) => (2, value),
                    IntCondition::NotEqual(value) => (3, value),
                };
                let picked = kind(ui, chosen, &["<", ">", "==", "!="]);
                ui.value("value", "", |ui| integer(ui, value));
                match picked {
                    Some(0) => *compared = IntCondition::Less(0),
                    Some(1) => *compared = IntCondition::Greater(0),
                    Some(2) => *compared = IntCondition::Equal(0),
                    Some(_) => *compared = IntCondition::NotEqual(0),
                    None => {}
                }
            }
            AnimationCondition::Bool(asked) => {
                let chosen = usize::from(matches!(asked, BoolCondition::False));
                match kind(ui, chosen, &["true", "false"]) {
                    Some(0) => *asked = BoolCondition::True,
                    Some(_) => *asked = BoolCondition::False,
                    None => {}
                }
            }
            AnimationCondition::Trigger | AnimationCondition::None => {}
        }
    }

    /// The parameters of a graph in the Animator, with `values` in place of their own.
    pub fn parameters(
        ui: &mut Ui,
        parameters: &mut Vec<AnimationParameter>,
        mut values: Option<&mut HashMap<Uuid, AnimationParameterValue>>,
    ) {
        let list_id = Id::new("animation_graph").with("parameters");
        List::new("Parameters", parameters, |p| p.id).show(
            ui,
            move |ui,
                  ListItemContext {
                      value,
                      index,
                      selected,
                  }| {
                let item_id = list_id.with(index);
                ListItem::new()
                    .selected(selected)
                    .interactive(true)
                    .draggable(true)
                    .show_hierarchical_with_children(
                        ui,
                        item_id,
                        true,
                        LabelContent::new(format!("Parameter {}", index + 1)),
                        |ui| {
                            ui.list_item_flat_noninteractive(
                                PropertyContent::new("Name").value_text_mut(&mut value.name),
                            );
                            ui.list_item_flat_noninteractive(
                                PropertyContent::new("Type").value_fn(|ui, _| {
                                    ComboBox::new(item_id.with("type"), "")
                                        .selected_text(match value.value {
                                            AnimationParameterValue::Float(_) => "Float",
                                            AnimationParameterValue::Int(_) => "Integer",
                                            AnimationParameterValue::Bool(_) => "Boolean",
                                            AnimationParameterValue::Trigger => "Trigger",
                                        })
                                        .show_ui(ui, |ui| {
                                            if ui
                                                .selectable_label(value.value.is_float(), "Float")
                                                .clicked()
                                            {
                                                value.value = AnimationParameterValue::Float(0.0);
                                            }
                                            if ui
                                                .selectable_label(value.value.is_int(), "Integer")
                                                .clicked()
                                            {
                                                value.value = AnimationParameterValue::Int(0);
                                            }
                                            if ui
                                                .selectable_label(value.value.is_bool(), "Boolean")
                                                .clicked()
                                            {
                                                value.value = AnimationParameterValue::Bool(false);
                                            }
                                            if ui
                                                .selectable_label(
                                                    value.value.is_trigger(),
                                                    "Trigger",
                                                )
                                                .clicked()
                                            {
                                                value.value = AnimationParameterValue::Trigger;
                                            }
                                        });
                                }),
                            );
                            let param_value = values
                                .as_mut()
                                .map(|values| {
                                    values
                                        .entry(value.id)
                                        .or_insert(AnimationParameterValue::Float(0.0))
                                })
                                .unwrap_or_else(|| &mut value.value);
                            ui.list_item_flat_noninteractive(
                                PropertyContent::new("Value").value_fn(|ui, _| match param_value {
                                    AnimationParameterValue::Float(value) => {
                                        ui.add(DragValue::new(value).speed(0.01));
                                    }
                                    AnimationParameterValue::Int(value) => {
                                        ui.add(DragValue::new(value));
                                    }
                                    AnimationParameterValue::Bool(value) => {
                                        ui.checkbox(value, "");
                                    }
                                    AnimationParameterValue::Trigger => {
                                        let trigger_id = item_id.with("trigger");
                                        let last_trigger = ui.memory_mut(|mem| {
                                            mem.data
                                                .get_temp::<Option<Instant>>(trigger_id)
                                                .unwrap_or_default()
                                        });
                                        let selected = last_trigger
                                            .map(|time| {
                                                (Instant::now() - time) < Duration::from_secs(3)
                                            })
                                            .unwrap_or(false);
                                        if ui.radio(selected, "").clicked() && !selected {
                                            ui.memory_mut(|mem| {
                                                mem.data
                                                    .insert_temp(trigger_id, Some(Instant::now()))
                                            });
                                        }
                                    }
                                }),
                            );
                        },
                    )
            },
        );
    }
}

/// Gives `condition` the kind that a parameter with `value` needs, if it has another.
fn fit_condition(condition: &mut AnimationCondition, value: AnimationParameterValue) {
    use AnimationCondition as Condition;
    use AnimationParameterValue as Value;
    match (value, &condition) {
        (Value::Float(_), Condition::Float(_))
        | (Value::Int(_), Condition::Int(_))
        | (Value::Bool(_), Condition::Bool(_))
        | (Value::Trigger, Condition::Trigger) => {}
        (Value::Float(_), _) => *condition = Condition::Float(FloatCondition::Less(0.0)),
        (Value::Int(_), _) => *condition = Condition::Int(IntCondition::Less(0)),
        (Value::Bool(_), _) => *condition = Condition::Bool(BoolCondition::True),
        (Value::Trigger, _) => *condition = Condition::Trigger,
    }
}

fn integer(ui: &mut InspectorUi, value: &mut i32) {
    let number = Number {
        whole: true,
        ..Number::step(1.0).range(i32::MIN.into(), i32::MAX.into())
    };
    if let Some(changed) = ui.number(f64::from(*value), number) {
        *value = changed as i32;
    }
}

/// A list of the `named` ids. A pick writes one to `id`.
fn pick<'a>(
    ui: &mut InspectorUi,
    id: &mut Uuid,
    named: impl Iterator<Item = (Uuid, &'a str)> + Clone,
) {
    let chosen = named.clone().find(|(it, _)| it == id);
    let picker = Picker {
        label: chosen.map(|(_, name)| name.to_owned()).unwrap_or_default(),
        chosen: vec![id.to_string()],
        ..Default::default()
    };
    let options = |_: &_| {
        named
            .map(|(id, name)| ListOption::new(id.to_string(), name))
            .collect()
    };
    ui.pick_id(id, picker, options);
}

#[cfg(test)]
mod tests;
