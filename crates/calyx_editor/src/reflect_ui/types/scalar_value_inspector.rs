use calyx_engine::math::{Curve, ScalarValue};
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::utils::TypeUuid;
use uuid::Uuid;

use crate::reflect_ui::curve_editor::KEY_STEP;
use crate::reflect_ui::inspector_ui::{InspectorUi, Number};
use crate::reflect_ui::slot::Slot;
use crate::reflect_ui::type_inspector::{InspectorContext, ReflectTypeInspector, TypeInspector};

use super::float_inspector::FloatInspector;

/// Shows a [`ScalarValue`] as a choice of its forms, over the numbers or the curve of the
/// chosen one. The field's `min`, `max`, `speed` and `unit` attributes apply to the numbers
/// and to the values of the curve.
#[derive(Default, Clone, TypeUuid, Reflect)]
#[uuid = "04e335ff-2fb5-47a1-bd79-e064073e5293"]
#[reflect(Default, TypeInspector)]
pub struct ScalarValueInspector;

const FORMS: [&str; 3] = ["Constant", "Random Between", "Curve"];

/// The place of the form of `value` in [`FORMS`].
fn form(value: &ScalarValue) -> usize {
    match value {
        ScalarValue::Constant(_) => 0,
        ScalarValue::RandomBetween { .. } => 1,
        ScalarValue::Curve(_) => 2,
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

    fn draws_own_rows(&self) -> bool {
        true
    }

    fn show(&self, ui: &mut InspectorUi, ctx: &InspectorContext, value: &mut Slot) {
        value.with(|value: &mut ScalarValue| {
            let chosen = form(value);
            let mut picked = None;
            ui.fold(
                |ui| picked = ui.choice(chosen, &FORMS),
                |ui| {
                    let mut number = |name: &str, number: &mut f32| {
                        ui.named(name, |ui| FloatInspector::number(ui, ctx, number));
                    };
                    match value {
                        ScalarValue::Constant(value) => number("Value", value),
                        ScalarValue::RandomBetween { min, max } => {
                            number("Min", min);
                            number("Max", max);
                        }
                        ScalarValue::Curve(curve) => {
                            ui.curve(curve, Number::of_field(ctx.field(), KEY_STEP));
                        }
                    }
                },
            );
            if let Some(form) = picked {
                let [constant, random, curve] = forms(value);
                *value = match form {
                    0 => constant,
                    1 => random,
                    _ => curve,
                };
                ui.report_change();
            }
        });
    }
}
