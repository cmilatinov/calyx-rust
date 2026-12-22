use super::*;
use crate::reflect_ui::test_harness::{any_changed, InspectorHarness};
use crate::reflect_ui::type_inspector::{InspectorContext, InspectorResponse};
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
fn draw(
    variable: &mut ShaderVariable,
) -> impl FnMut(&mut Ui, &InspectorContext) -> InspectorResponse + '_ {
    let enums = [blend_mode()];
    move |ui, ctx| {
        if MaterialInspector::show_variable_inspector(ui, ctx.assets, None, &enums, variable) {
            InspectorResponse::CHANGED
        } else {
            InspectorResponse::NONE
        }
    }
}

#[test]
fn a_variable_of_an_enum_is_picked_from_its_variants() {
    let mut harness = InspectorHarness::new();
    let mut variable = uint(Some("BlendMode"), 0);
    harness.idle(3, &mut draw(&mut variable));

    let combo = harness.widget(Role::ComboBox, 0);
    assert!(!any_changed(
        &harness.click(combo, &mut draw(&mut variable))
    ));
    let alpha = harness.labelled(Role::Button, "Alpha");
    assert!(any_changed(&harness.click(alpha, &mut draw(&mut variable))));
    assert!(matches!(variable.value, ShaderVariableValue::Uint(1)));
}

#[test]
fn a_plain_integer_is_dragged() {
    let mut harness = InspectorHarness::new();
    let mut variable = uint(None, 7);
    harness.idle(3, &mut draw(&mut variable));
    assert!(harness.widgets(Role::ComboBox).is_empty());
    assert_eq!(harness.widgets(Role::SpinButton).len(), 1);
}
