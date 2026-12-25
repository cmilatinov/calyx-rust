use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::type_uuids;
use calyx_engine::utils::TypeUuid;
use nalgebra_glm::{Vec2, Vec3, Vec4};
use uuid::Uuid;

use crate::reflect_ui::inspector_ui::{InspectorUi, Number};
use crate::reflect_ui::slot::Slot;
use crate::reflect_ui::type_inspector::{InspectorContext, ReflectTypeInspector, TypeInspector};

/// How much a drag changes a part of a vector for each point.
pub const STEP: f64 = 0.1;

/// Shows the parts of a vector with the `min`, `max` and `speed` attributes of its field.
#[derive(Default, Clone, TypeUuid, Reflect)]
#[reflect(Default, TypeInspector)]
pub struct VecInspector;

impl TypeInspector for VecInspector {
    fn target_type_uuids(&self) -> Vec<Uuid> {
        type_uuids!(Vec2, Vec3, Vec4)
    }

    fn show(&self, ui: &mut InspectorUi, ctx: &InspectorContext, value: &mut Slot) {
        let number = Number::of_field(ctx.field(), STEP);
        value.with(|value: &mut Vec2| ui.vector(value, number));
        value.with(|value: &mut Vec3| ui.vector(value, number));
        value.with(|value: &mut Vec4| ui.vector(value, number));
    }
}
