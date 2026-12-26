use super::*;
use crate::reflect_ui::test_harness::InspectorHarness;
use crate::reflect_ui::type_inspector::InspectorContext;

fn show(map: &mut ActionMap) -> impl FnMut(&mut InspectorUi, &InspectorContext) + '_ {
    |ui, _| ActionMapInspector::show_map(ui, map)
}

fn saved(map: &ActionMap) -> serde_json::Value {
    serde_json::to_value(map).unwrap()
}

/// The place of `button` in the list of a gamepad's buttons.
fn button(button: GamepadButton) -> String {
    let place = GamepadButton::all().position(|it| it == button);
    place.unwrap().to_string()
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
    let mut h = InspectorHarness::new();
    let mut map = ActionMap::new();
    map.bind_action("jump", InputBinding::Key(Key::Space));
    h.idle(3, &mut show(&mut map));

    h.pick("/action:jump/0/device", "2", &mut show(&mut map));
    let east = button(GamepadButton::East);
    h.pick("/action:jump/0/input", &east, &mut show(&mut map));
    assert_eq!(h.text_of("/action:jump/0/input"), "East (B, Circle)");
    assert_eq!(
        saved(&map)["actions"]["jump"],
        serde_json::json!([{ "GamepadButton": "East" }])
    );
}

#[test]
fn bindings_of_an_action_are_added_and_removed() {
    let mut h = InspectorHarness::new();
    let mut map = ActionMap::new();
    map.bind_action("jump", InputBinding::Key(Key::Space));
    h.idle(3, &mut show(&mut map));

    h.click("/action:jump:add", &mut show(&mut map));
    h.click("/action:jump/0:remove", &mut show(&mut map));
    assert_eq!(
        saved(&map)["actions"]["jump"],
        serde_json::json!([{ "GamepadButton": "South" }])
    );
}

/// Picking another key keeps the modifiers, which show before it.
#[test]
fn a_binding_keeps_its_modifiers() {
    let mut h = InspectorHarness::new();
    let mut map = ActionMap::new();
    let modifiers = egui::Modifiers::CTRL;
    map.bind_action("save", InputBinding::key_combo(Key::S, modifiers));
    h.idle(3, &mut show(&mut map));
    assert!(h.texts().iter().any(|text| text == "Ctrl"));

    // The list opens at the chosen key.
    let place = Key::ALL.iter().position(|key| *key == Key::S).unwrap() + 1;
    h.pick(
        "/action:save/0/input",
        &place.to_string(),
        &mut show(&mut map),
    );
    let mut expected = ActionMap::new();
    expected.bind_action("save", InputBinding::key_combo(Key::T, modifiers));
    assert_eq!(saved(&map), saved(&expected));
}

#[test]
fn an_axis_can_be_bound_to_a_picked_stick() {
    let mut h = InspectorHarness::new();
    let mut map = ActionMap::new();
    map.bind_axis("move", InputBinding::Key(Key::W), InputBinding::Key(Key::S));
    h.idle(3, &mut show(&mut map));

    h.click("/axis:move/gamepad:add", &mut show(&mut map));
    let left_y = GamepadStickAxis::ALL
        .into_iter()
        .position(|axis| axis == GamepadStickAxis::LeftY);
    let left_y = left_y.unwrap().to_string();
    h.pick("/axis:move/gamepad/0/Axis", &left_y, &mut show(&mut map));

    let axis = &saved(&map)["axes"]["move"];
    assert_eq!(axis["positive"], serde_json::json!({ "Key": "W" }));
    assert_eq!(axis["gamepad"][0]["Stick"]["axis"], "LeftY");

    h.pick("/axis:move/gamepad/0", "1", &mut show(&mut map));
    let buttons = &saved(&map)["axes"]["move"]["gamepad"][0]["Buttons"];
    assert_eq!(buttons["positive"], "DPadRight");
}

#[test]
fn a_side_of_an_axis_is_unbound_and_bound_again() {
    let mut h = InspectorHarness::new();
    let mut map = ActionMap::new();
    map.bind_axis("move", InputBinding::Key(Key::W), InputBinding::Key(Key::S));
    h.idle(3, &mut show(&mut map));

    h.pick("/axis:move/Negative/device", "0", &mut show(&mut map));
    assert!(saved(&map)["axes"]["move"]["negative"].is_null());
    assert!(!h.shows("/axis:move/Negative/input"));
    h.pick("/axis:move/Negative/device", "2", &mut show(&mut map));
    let negative = &saved(&map)["axes"]["move"]["negative"];
    assert_eq!(*negative, serde_json::json!({ "PointerButton": "Primary" }));
}
