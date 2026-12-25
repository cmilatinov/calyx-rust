//! Editing action map assets: what each action and axis is bound to.

use calyx_engine::input::{
    ActionMap, AxisBinding, GamepadAxisBinding, GamepadButton, GamepadStickAxis, InputBinding, Key,
    PointerButton,
};
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::ui::{Anchor, UiLength};
use calyx_engine::utils::TypeUuid;
use egui::ModifierNames;
use uuid::Uuid;

use crate::reflect_ui::asset_inspector::{
    AssetInspector, AssetInspectorContext, ReflectAssetInspector,
};
use crate::reflect_ui::inspector_ui::{InspectorUi, Number};
use crate::ui::theme::{quiet, CONTROL_HEIGHT};

/// The room for the device of a binding and its key or button.
const BINDING_WIDTH: f32 = 210.0;
/// The devices a binding can read.
const DEVICES: [&str; 3] = ["Key", "Mouse", "Gamepad"];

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

    fn show(&self, ui: &mut InspectorUi, ctx: &AssetInspectorContext) {
        let assets = ctx.game.registries.assets();
        if let Ok(map) = assets.load_by_id::<ActionMap>(ctx.asset_id) {
            Self::show_map(ui, &mut map.write());
        }
    }
}

impl ActionMapInspector {
    fn show_map(ui: &mut InspectorUi, map: &mut ActionMap) {
        ui.group("Actions", |ui| {
            for (name, bindings) in map.actions_mut() {
                let new = || InputBinding::GamepadButton(GamepadButton::South);
                ui.value(&format!("action:{name}"), name, |ui| {
                    ui.list(bindings, "Binding", new, |ui, binding| {
                        ui.row(|ui| Self::binding(ui, binding));
                    });
                });
            }
        });
        ui.group("Axes", |ui| {
            for (name, axis) in map.axes_mut() {
                ui.value(&format!("axis:{name}"), name, |ui| {
                    ui.fold(|_| {}, |ui| Self::axis(ui, axis));
                });
            }
        });
    }

    fn axis(ui: &mut InspectorUi, axis: &mut AxisBinding) {
        for (name, side) in [
            ("Positive", &mut axis.positive),
            ("Negative", &mut axis.negative),
        ] {
            ui.named(name, |ui| Self::optional_binding(ui, side));
        }
        let new = || GamepadAxisBinding::stick(GamepadStickAxis::LeftX);
        ui.value("gamepad", "Gamepad", |ui| {
            ui.list(&mut axis.gamepad, "Binding", new, Self::gamepad_axis);
        });
    }

    fn gamepad_axis(ui: &mut InspectorUi, binding: &mut GamepadAxisBinding) {
        let is_buttons = matches!(binding, GamepadAxisBinding::Buttons { .. });
        let mut kind = is_buttons;
        ui.fold(
            |ui| ui.one_of(&mut kind, [(false, "Stick"), (true, "Buttons")]),
            |ui| match binding {
                GamepadAxisBinding::Stick { axis, dead_zone } => {
                    ui.named("Axis", |ui| {
                        pick(ui, axis, GamepadStickAxis::ALL, stick_label);
                    });
                    ui.named("Dead zone", |ui| {
                        ui.float(dead_zone, Number::step(0.01).range(0.0, 1.0));
                    });
                }
                GamepadAxisBinding::Buttons { positive, negative } => {
                    for (name, button) in [("Positive", positive), ("Negative", negative)] {
                        ui.named(name, |ui| {
                            pick(ui, button, GamepadButton::all(), button_label);
                        });
                    }
                }
            },
        );
        if kind != is_buttons {
            *binding = match kind {
                true => GamepadAxisBinding::Buttons {
                    positive: GamepadButton::DPadRight,
                    negative: GamepadButton::DPadLeft,
                },
                false => GamepadAxisBinding::stick(GamepadStickAxis::LeftX),
            };
        }
    }

    fn binding(ui: &mut InspectorUi, binding: &mut InputBinding) {
        ui.needs(BINDING_WIDTH);
        let mut picked = None;
        ui.kind(|ui| {
            picked = ui.value("device", "", |ui| ui.choice(device(binding), &DEVICES));
        });
        ui.value("input", "", |ui| binding_input(ui, binding));
        if let Some(device) = picked {
            *binding = binding_of(device);
            ui.report_change();
        }
    }

    /// The binding of a side of an axis, or none.
    fn optional_binding(ui: &mut InspectorUi, side: &mut Option<InputBinding>) {
        ui.needs(BINDING_WIDTH);
        let [key, mouse, gamepad] = DEVICES;
        let chosen = side.as_ref().map_or(0, |binding| 1 + device(binding));
        let mut picked = None;
        ui.kind(|ui| {
            let names = ["None", key, mouse, gamepad];
            picked = ui.value("device", "", |ui| ui.choice(chosen, &names));
        });
        if let Some(binding) = side {
            ui.value("input", "", |ui| binding_input(ui, binding));
        }
        if let Some(picked) = picked {
            *side = picked.checked_sub(1).map(binding_of);
            ui.report_change();
        }
    }
}

/// A list of `options`, by the names `label` gives them.
fn pick<T: Copy + PartialEq>(
    ui: &mut InspectorUi,
    value: &mut T,
    options: impl IntoIterator<Item = T>,
    label: impl Fn(T) -> &'static str,
) {
    let options: Vec<T> = options.into_iter().collect();
    let names: Vec<&str> = options.iter().map(|option| label(*option)).collect();
    let chosen = options.iter().position(|option| option == value);
    if let Some(picked) = ui.choice(chosen.unwrap_or(options.len()), &names) {
        *value = options[picked];
        ui.report_change();
    }
}

/// The place in [`DEVICES`] of what `binding` reads.
fn device(binding: &InputBinding) -> usize {
    match binding {
        InputBinding::Key(_) | InputBinding::ModifiedKey { .. } | InputBinding::Modifier(_) => 0,
        InputBinding::PointerButton(_) | InputBinding::ModifiedPointerButton { .. } => 1,
        InputBinding::GamepadButton(_) => 2,
    }
}

/// What a binding starts as when the user picks its device.
fn binding_of(device: usize) -> InputBinding {
    match device {
        0 => InputBinding::Key(Key::Space),
        1 => InputBinding::PointerButton(PointerButton::Primary),
        _ => InputBinding::GamepadButton(GamepadButton::South),
    }
}

/// A list of the keys or buttons of the binding's device. Modifiers the
/// binding needs are shown, and stay when its key or button changes.
fn binding_input(ui: &mut InspectorUi, binding: &mut InputBinding) {
    let modifiers = match binding {
        InputBinding::ModifiedKey { modifiers, .. }
        | InputBinding::ModifiedPointerButton { modifiers, .. } => Some(modifiers.modifiers),
        InputBinding::Modifier(modifiers) => Some(*modifiers),
        _ => None,
    };
    if let Some(modifiers) = modifiers {
        let names = ModifierNames::NAMES.format(&modifiers, cfg!(target_os = "macos"));
        ui.add(|ui, _| {
            quiet(ui.theme(), names)
                .height(UiLength::Px(CONTROL_HEIGHT))
                .flex_shrink(0.0)
                .text_anchor(Anchor::CenterLeft)
        });
    }
    match binding {
        InputBinding::Key(key) | InputBinding::ModifiedKey { key, .. } => {
            pick(ui, key, Key::ALL.iter().copied(), Key::name);
        }
        InputBinding::PointerButton(button)
        | InputBinding::ModifiedPointerButton { button, .. } => {
            pick(ui, button, POINTER_BUTTONS, pointer_button_label);
        }
        InputBinding::GamepadButton(button) => {
            pick(ui, button, GamepadButton::all(), button_label);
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
