//! Editing action map assets: what each action and axis is bound to.

use calyx_engine::input::{
    ActionMap, AxisBinding, GamepadAxisBinding, GamepadButton, GamepadStickAxis, InputBinding,
};
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::utils::TypeUuid;
use egui::{Key, ModifierNames, PointerButton, Ui};
use re_ui::UiExt;
use uuid::Uuid;

use crate::reflect_ui::asset_inspector::{
    AssetInspector, AssetInspectorContext, ReflectAssetInspector,
};
use crate::reflect_ui::widgets::Widgets;

/// Edits an [`ActionMap`]'s bindings. Edits apply to the loaded map, so a
/// running game reads them on the next frame; Save in the asset's menu writes
/// the file. Actions and axes themselves are added and named in the file.
#[derive(Default, Clone, TypeUuid, Reflect)]
#[reflect(Default, AssetInspector)]
pub struct ActionMapInspector;

impl AssetInspector for ActionMapInspector {
    fn target_type_uuid(&self) -> Uuid {
        ActionMap::type_uuid()
    }

    fn show_inspector(&self, ui: &mut Ui, ctx: &AssetInspectorContext) {
        let assets = ctx.game.registries.assets();
        if let Ok(map) = assets.load_by_id::<ActionMap>(ctx.asset_id) {
            Self::show_map(ui, &mut map.write());
        }
    }
}

impl ActionMapInspector {
    fn show_map(ui: &mut Ui, map: &mut ActionMap) {
        ui.strong("Actions");
        for (name, bindings) in map.actions_mut() {
            ui.push_id(("action", name), |ui| Self::action(ui, name, bindings));
        }
        ui.strong("Axes");
        for (name, axis) in map.axes_mut() {
            ui.push_id(("axis", name), |ui| Self::axis(ui, name, axis));
        }
    }

    fn action(ui: &mut Ui, name: &str, bindings: &mut Vec<InputBinding>) {
        Widgets::inspector_prop_value(ui, name, |ui, _| {
            if ui.button("Add Binding").clicked() {
                bindings.push(InputBinding::GamepadButton(GamepadButton::South));
            }
        });
        let mut index = 0;
        bindings.retain_mut(|binding| {
            index += 1;
            let mut keep = true;
            Widgets::inspector_prop_value(ui, format!("    Binding {index}"), |ui, _| {
                binding_kind(ui, index, binding);
                binding_input(ui, index, binding);
                keep = !remove_button(ui);
            });
            keep
        });
    }

    fn axis(ui: &mut Ui, name: &str, axis: &mut AxisBinding) {
        Widgets::inspector_prop_value(ui, name, |ui, _| {
            ui.menu_button("Add Gamepad Binding", |ui| {
                let added = [
                    ("Stick", GamepadAxisBinding::stick(GamepadStickAxis::LeftX)),
                    (
                        "Buttons",
                        GamepadAxisBinding::Buttons {
                            positive: GamepadButton::DPadRight,
                            negative: GamepadButton::DPadLeft,
                        },
                    ),
                ];
                for (label, binding) in added {
                    if ui.button(label).clicked() {
                        axis.gamepad.push(binding);
                        ui.close_menu();
                    }
                }
            });
        });
        for (label, side) in [
            ("    Positive", &mut axis.positive),
            ("    Negative", &mut axis.negative),
        ] {
            Widgets::inspector_prop_value(ui, label, |ui, _| match side {
                Some(binding) => {
                    binding_kind(ui, label, binding);
                    binding_input(ui, label, binding);
                    if remove_button(ui) {
                        *side = None;
                    }
                }
                None => {
                    if ui.button("Bind").clicked() {
                        *side = Some(InputBinding::Key(Key::Space));
                    }
                }
            });
        }
        let mut index = 0;
        axis.gamepad.retain_mut(|binding| {
            index += 1;
            let mut keep = true;
            let label = match binding {
                GamepadAxisBinding::Stick { .. } => "    Stick",
                GamepadAxisBinding::Buttons { .. } => "    Buttons + / -",
            };
            Widgets::inspector_prop_value(ui, label, |ui, _| {
                match binding {
                    GamepadAxisBinding::Stick { axis, dead_zone } => {
                        pick(
                            ui,
                            (index, "stick"),
                            axis,
                            GamepadStickAxis::ALL,
                            stick_label,
                        );
                        ui.add(
                            egui::DragValue::new(dead_zone)
                                .speed(0.01)
                                .range(0.0..=1.0)
                                .prefix("Dead zone "),
                        );
                    }
                    GamepadAxisBinding::Buttons { positive, negative } => {
                        for (side, button) in [("+", positive), ("-", negative)] {
                            pick(
                                ui,
                                (index, side),
                                button,
                                GamepadButton::all(),
                                button_label,
                            );
                        }
                    }
                }
                keep = !remove_button(ui);
            });
            keep
        });
    }
}

fn remove_button(ui: &mut Ui) -> bool {
    ui.small_icon_button(&re_ui::icons::REMOVE)
        .on_hover_text("Remove")
        .clicked()
}

/// A drop-down of `options`.
fn pick<T: Copy + PartialEq>(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    value: &mut T,
    options: impl IntoIterator<Item = T>,
    label: impl Fn(T) -> &'static str,
) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(label(*value))
        .show_ui(ui, |ui| {
            for option in options {
                ui.selectable_value(value, option, label(option));
            }
        });
}

/// A drop-down of the devices a binding can read. Picking another device
/// replaces the binding.
fn binding_kind(ui: &mut Ui, id: impl std::hash::Hash, binding: &mut InputBinding) {
    let kinds = [
        ("Key", InputBinding::Key(Key::Space)),
        ("Mouse", InputBinding::PointerButton(PointerButton::Primary)),
        ("Gamepad", InputBinding::GamepadButton(GamepadButton::South)),
    ];
    let selected = match binding {
        InputBinding::Key(_) | InputBinding::ModifiedKey { .. } | InputBinding::Modifier(_) => {
            "Key"
        }
        InputBinding::PointerButton(_) | InputBinding::ModifiedPointerButton { .. } => "Mouse",
        InputBinding::GamepadButton(_) => "Gamepad",
    };
    egui::ComboBox::from_id_salt((id, "kind"))
        .selected_text(selected)
        .width(80.0)
        .show_ui(ui, |ui| {
            for (label, default) in kinds {
                if ui.selectable_label(label == selected, label).clicked() && label != selected {
                    *binding = default;
                }
            }
        });
}

/// A drop-down of the keys or buttons of the binding's device. Modifiers the
/// binding needs are shown, and stay when its key or button changes.
fn binding_input(ui: &mut Ui, id: impl std::hash::Hash, binding: &mut InputBinding) {
    let modifiers = match binding {
        InputBinding::ModifiedKey { modifiers, .. }
        | InputBinding::ModifiedPointerButton { modifiers, .. } => Some(modifiers.modifiers),
        InputBinding::Modifier(modifiers) => Some(*modifiers),
        _ => None,
    };
    if let Some(modifiers) = modifiers {
        ui.label(ModifierNames::NAMES.format(&modifiers, cfg!(target_os = "macos")));
    }
    let id = (id, "input");
    match binding {
        InputBinding::Key(key) | InputBinding::ModifiedKey { key, .. } => {
            pick(ui, id, key, Key::ALL.iter().copied(), Key::name);
        }
        InputBinding::PointerButton(button)
        | InputBinding::ModifiedPointerButton { button, .. } => {
            pick(ui, id, button, POINTER_BUTTONS, pointer_button_label);
        }
        InputBinding::GamepadButton(button) => {
            pick(ui, id, button, GamepadButton::all(), button_label);
        }
        InputBinding::Modifier(_) => {}
    }
}

const POINTER_BUTTONS: [PointerButton; 5] = [
    PointerButton::Primary,
    PointerButton::Secondary,
    PointerButton::Middle,
    PointerButton::Extra1,
    PointerButton::Extra2,
];

fn pointer_button_label(button: PointerButton) -> &'static str {
    match button {
        PointerButton::Primary => "Primary",
        PointerButton::Secondary => "Secondary",
        PointerButton::Middle => "Middle",
        PointerButton::Extra1 => "Extra 1",
        PointerButton::Extra2 => "Extra 2",
    }
}

fn button_label(button: GamepadButton) -> &'static str {
    match button {
        GamepadButton::South => "South (A, Cross)",
        GamepadButton::East => "East (B, Circle)",
        GamepadButton::West => "West (X, Square)",
        GamepadButton::North => "North (Y, Triangle)",
        GamepadButton::LeftShoulder => "Left Shoulder",
        GamepadButton::RightShoulder => "Right Shoulder",
        GamepadButton::LeftTrigger => "Left Trigger",
        GamepadButton::RightTrigger => "Right Trigger",
        GamepadButton::Select => "Select",
        GamepadButton::Start => "Start",
        GamepadButton::LeftStick => "Left Stick Press",
        GamepadButton::RightStick => "Right Stick Press",
        GamepadButton::DPadUp => "D-Pad Up",
        GamepadButton::DPadDown => "D-Pad Down",
        GamepadButton::DPadLeft => "D-Pad Left",
        GamepadButton::DPadRight => "D-Pad Right",
    }
}

fn stick_label(axis: GamepadStickAxis) -> &'static str {
    match axis {
        GamepadStickAxis::LeftX => "Left Stick X",
        GamepadStickAxis::LeftY => "Left Stick Y",
        GamepadStickAxis::RightX => "Right Stick X",
        GamepadStickAxis::RightY => "Right Stick Y",
    }
}

#[cfg(test)]
mod tests;
