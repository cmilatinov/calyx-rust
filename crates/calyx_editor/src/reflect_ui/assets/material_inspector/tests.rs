use super::*;
use crate::reflect_ui::assets::test_harness::AssetInspectorHarness;
use egui::accesskit::Role;
use std::path::PathBuf;

fn uint(type_name: Option<&str>, value: u32) -> ShaderVariable {
    ShaderVariable {
        group: 3,
        binding: 2,
        offset: Some(64),
        name: "blend_mode".into(),
        span: Some(4),
        type_name: type_name.map(str::to_owned),
        value: ShaderVariableValue::Uint(value),
    }
}

fn blend_mode() -> ShaderEnum {
    ShaderEnum {
        name: "BlendMode".into(),
        host_enum: Some("blend_mode".into()),
        variants: vec!["Opaque".into(), "Alpha".into()],
        file: PathBuf::from("blend_mode.wgsl"),
        line: 1,
    }
}

/// Draws the inspector of `variable` in a shader with the enum
/// [`blend_mode`].
fn draw<'a>(
    registries: &'a Registries,
    variable: &'a mut ShaderVariable,
) -> impl FnMut(&mut Ui) -> bool + 'a {
    let enums = [blend_mode()];
    move |ui| MaterialInspector::show_variable_inspector(ui, registries, None, &enums, variable)
}

#[test]
fn a_variable_of_an_enum_is_picked_from_its_variants() {
    let mut harness = AssetInspectorHarness::new();
    let registries = harness.registries.clone();
    let mut variable = uint(Some("BlendMode"), 0);
    harness.idle(3, &mut draw(&registries, &mut variable));

    let combo = harness.widget(Role::ComboBox, 0);
    assert!(!harness.click(combo, &mut draw(&registries, &mut variable)));
    let alpha = harness.labelled(Role::Button, "Alpha");
    assert!(harness.click(alpha, &mut draw(&registries, &mut variable)));
    assert!(matches!(variable.value, ShaderVariableValue::Uint(1)));
}

#[test]
fn a_plain_integer_is_dragged() {
    let mut harness = AssetInspectorHarness::new();
    let registries = harness.registries.clone();
    let mut variable = uint(None, 7);
    harness.idle(3, &mut draw(&registries, &mut variable));
    assert!(harness.widgets(Role::ComboBox).is_empty());
    assert_eq!(harness.widgets(Role::SpinButton).len(), 1);
}
