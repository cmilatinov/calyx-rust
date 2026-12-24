use super::curve_inspector::CurveInspector;
use super::float_inspector::FloatInspector;
use crate::reflect_ui::type_inspector::{
    InspectorContext, InspectorResponse, ReflectTypeInspector, TypeInspector,
};
use crate::reflect_ui::widgets::{PropChildrenPhase, Widgets};
use calyx_engine::math::{Curve, ScalarValue};
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::utils::TypeUuid;
use convert_case::{Case, Casing};
use egui::{Ui, WidgetInfo, WidgetType};
use uuid::Uuid;

/// Shows a [`ScalarValue`] field as a dropdown of its forms, over the numbers
/// or the curve of the chosen one. The field's `min`, `max` and `speed`
/// attributes apply to the numbers.
#[derive(Default, Clone, TypeUuid, Reflect)]
#[uuid = "04e335ff-2fb5-47a1-bd79-e064073e5293"]
#[reflect(Default, TypeInspector)]
pub struct ScalarValueInspector;

fn form_name(value: &ScalarValue) -> &'static str {
    match value {
        ScalarValue::Constant(_) => "Constant",
        ScalarValue::RandomBetween { .. } => "Random Between",
        ScalarValue::Curve(_) => "Curve",
    }
}

/// `value` in each form. Another form starts from the numbers of the current
/// one: a curve gives its first value and its range, a range its smallest
/// value and a line between its ends.
fn forms(value: &ScalarValue) -> [ScalarValue; 3] {
    let (start, min, max, curve) = match value {
        ScalarValue::Constant(value) => (*value, *value, *value, Curve::constant(*value)),
        ScalarValue::RandomBetween { min, max } => (*min, *min, *max, Curve::linear(*min, *max)),
        ScalarValue::Curve(curve) => {
            let (min, max) = curve.value_range().unwrap_or_default();
            (curve.evaluate(0.0), min, max, curve.clone())
        }
    };
    [
        ScalarValue::Constant(start),
        ScalarValue::RandomBetween { min, max },
        ScalarValue::Curve(curve),
    ]
}

impl TypeInspector for ScalarValueInspector {
    fn target_type_uuids(&self) -> Vec<Uuid> {
        vec![ScalarValue::type_uuid()]
    }

    fn show_inspector(
        &self,
        ui: &mut Ui,
        ctx: &InspectorContext,
        instance: &mut dyn Reflect,
    ) -> InspectorResponse {
        let Some(value) = instance.downcast_mut::<ScalarValue>() else {
            return InspectorResponse::NONE;
        };
        let id = ui.id().with(ctx.field_name).with("scalar_value");
        let label = ctx
            .field_name
            .map(|name| name.from_case(Case::Snake).to_case(Case::Title))
            .unwrap_or_else(|| String::from("Value"));
        let mut response = InspectorResponse::NONE;
        Widgets::inspector_prop_value_children(ui, label.as_str(), |phase| match phase {
            PropChildrenPhase::Value { ui, .. } => {
                let dropdown = egui::ComboBox::from_id_salt(id)
                    .selected_text(form_name(value))
                    .show_ui(ui, |ui| {
                        for form in forms(value) {
                            let name = form_name(&form);
                            response |= ui.selectable_value(value, form, name);
                        }
                    });
                let enabled = ui.is_enabled();
                dropdown.response.widget_info(|| {
                    let mut widget =
                        WidgetInfo::labeled(WidgetType::ComboBox, enabled, label.as_str());
                    widget.current_text_value = Some(form_name(value).to_owned());
                    widget
                });
            }
            PropChildrenPhase::Children { ui } => {
                let mut number = |ui: &mut Ui, label: &str, number: &mut f32| {
                    Widgets::inspector_prop_value(ui, label, |ui, _| {
                        response |= FloatInspector.show_inspector(ui, ctx, number);
                    });
                };
                match value {
                    ScalarValue::Constant(value) => number(ui, "Value", value),
                    ScalarValue::RandomBetween { min, max } => {
                        number(ui, "Min", min);
                        number(ui, "Max", max);
                    }
                    ScalarValue::Curve(curve) => {
                        response |= CurveInspector::show_editor(ui, id, curve);
                    }
                }
            }
        });
        response
    }

    fn draws_own_rows(&self) -> bool {
        true
    }
}
