use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::type_uuids;
use calyx_engine::utils::TypeUuid;
use uuid::Uuid;

use crate::reflect_ui::inspector_ui::{InspectorUi, Number};
use crate::reflect_ui::slot::Slot;
use crate::reflect_ui::type_inspector::{InspectorContext, ReflectTypeInspector, TypeInspector};

/// Shows a number with the `min`, `max`, `speed` and `unit` attributes of its field. One with the
/// `angle` attribute holds radians and shows degrees.
#[derive(Default, Clone, TypeUuid, Reflect)]
#[reflect(Default, TypeInspector)]
pub struct FloatInspector;

impl TypeInspector for FloatInspector {
    fn target_type_uuids(&self) -> Vec<Uuid> {
        type_uuids!(f32, f64)
    }

    fn show(&self, ui: &mut InspectorUi, ctx: &InspectorContext, value: &mut Slot) {
        value.with(|value: &mut f32| Self::number(ui, ctx, value));
        value.with(|value: &mut f64| {
            if let Some(changed) = Self::changed(ui, ctx, *value) {
                *value = changed;
            }
        });
    }
}

impl FloatInspector {
    /// Shows a number of the field that `ctx` describes.
    pub fn number(ui: &mut InspectorUi, ctx: &InspectorContext, value: &mut f32) {
        if let Some(changed) = Self::changed(ui, ctx, f64::from(*value)) {
            *value = changed as f32;
        }
    }

    fn changed(ui: &mut InspectorUi, ctx: &InspectorContext, value: f64) -> Option<f64> {
        let mut number = Number::of_field(ctx.field(), 1.0);
        let is_angle = ctx
            .field()
            .is_some_and(|field| field.attr("angle").is_some());
        if !is_angle {
            return ui.number(value, number);
        }
        number.unit = "°";
        let changed = ui.number(value.to_degrees(), number)?;
        Some(changed.to_radians())
    }
}
