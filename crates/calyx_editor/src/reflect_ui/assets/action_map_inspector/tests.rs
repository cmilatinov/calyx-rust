use super::*;
use crate::reflect_ui::test_harness::InspectorHarness;
use crate::reflect_ui::type_inspector::{InspectorContext, InspectorResponse};
use egui::accesskit::Role;

fn draw(map: &mut ActionMap) -> impl FnMut(&mut Ui, &InspectorContext) -> InspectorResponse + '_ {
    |ui, _| {
        ActionMapInspector::show_map(ui, map);
        InspectorResponse::NONE
    }
}

fn saved(map: &ActionMap) -> serde_json::Value {
    serde_json::to_value(map).unwrap()
}

#[test]
fn the_editor_finds_the_inspector_of_an_action_map() {
    let harness = InspectorHarness::new();
    assert!(harness
        .inspector_registry()
        .asset_inspector_lookup(ActionMap::type_uuid())
        .is_some());
}

#[test]
fn an_action_can_be_bound_to_a_picked_gamepad_button() {
    let mut harness = InspectorHarness::new();
    let mut map = ActionMap::new();
    map.bind_action("jump", InputBinding::Key(Key::Space));
    harness.idle(3, &mut draw(&mut map));

    // The binding's first drop-down picks its device, the second its button.
    let device = harness.widget(Role::ComboBox, 0);
    harness.click(device, &mut draw(&mut map));
    let gamepad = harness.labelled(Role::Button, "Gamepad");
    harness.click(gamepad, &mut draw(&mut map));
    harness.idle(2, &mut draw(&mut map));
    let button = harness.widget(Role::ComboBox, 1);
    harness.click(button, &mut draw(&mut map));
    let east = harness.labelled(Role::Button, "East (B, Circle)");
    harness.click(east, &mut draw(&mut map));

    assert_eq!(
        saved(&map)["actions"]["jump"],
        serde_json::json!([{ "GamepadButton": "East" }])
    );
}

#[test]
fn an_axis_can_be_bound_to_a_picked_stick() {
    let mut harness = InspectorHarness::new();
    let mut map = ActionMap::new();
    map.bind_axis("move", InputBinding::Key(Key::W), InputBinding::Key(Key::S));
    harness.idle(3, &mut draw(&mut map));

    let add = harness.labelled(Role::Button, "Add Gamepad Binding");
    harness.click(add, &mut draw(&mut map));
    let stick = harness.labelled(Role::Button, "Stick");
    harness.click(stick, &mut draw(&mut map));
    harness.idle(2, &mut draw(&mut map));
    // After the device and key drop-downs of both sides.
    let axis = harness.widget(Role::ComboBox, 4);
    harness.click(axis, &mut draw(&mut map));
    let left_y = harness.labelled(Role::Button, "Left Stick Y");
    harness.click(left_y, &mut draw(&mut map));

    let axis = &saved(&map)["axes"]["move"];
    assert_eq!(axis["positive"], serde_json::json!({ "Key": "W" }));
    assert_eq!(axis["gamepad"][0]["Stick"]["axis"], "LeftY");
}
