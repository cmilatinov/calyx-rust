use calyx_engine::component::ParticleSpawnShape;
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::utils::TypeUuid;
use uuid::Uuid;

use crate::reflect_ui::inspector_ui::{InspectorUi, Number};
use crate::reflect_ui::slot::Slot;
use crate::reflect_ui::type_inspector::{InspectorContext, ReflectTypeInspector, TypeInspector};
use nalgebra_glm::Vec3;

use super::vec_inspector::STEP;

#[derive(Default, Clone, TypeUuid, Reflect)]
#[reflect(Default, TypeInspector)]
#[uuid = "41339285-5516-4e83-ae27-8003f26f1922"]
pub struct ParticleSpawnShapeInspector;

/// `shape` and the other one it can become.
fn shapes(shape: ParticleSpawnShape) -> [(ParticleSpawnShape, &'static str); 2] {
    let sphere = ParticleSpawnShape::Sphere { radius: 0.5 };
    let as_box = ParticleSpawnShape::Box {
        extents: Vec3::from_element(0.5),
    };
    match shape {
        ParticleSpawnShape::Sphere { .. } => [(shape, "Sphere"), (as_box, "Box")],
        ParticleSpawnShape::Box { .. } => [(sphere, "Sphere"), (shape, "Box")],
    }
}

impl TypeInspector for ParticleSpawnShapeInspector {
    fn target_type_uuids(&self) -> Vec<Uuid> {
        vec![ParticleSpawnShape::type_uuid()]
    }

    fn draws_own_rows(&self) -> bool {
        true
    }

    fn show(&self, ui: &mut InspectorUi, _ctx: &InspectorContext, value: &mut Slot) {
        value.with(|value: &mut ParticleSpawnShape| {
            let before = *value;
            let mut shape = before;
            ui.fold(
                |ui| ui.one_of(&mut shape, shapes(before)),
                |ui| match value {
                    ParticleSpawnShape::Sphere { radius } => ui.named("Radius", |ui| {
                        ui.float(radius, Number::step(STEP).range(0.0, f64::INFINITY));
                    }),
                    ParticleSpawnShape::Box { extents } => ui.named("Extents", |ui| {
                        ui.vector(extents, Number::step(STEP));
                    }),
                },
            );
            if shape != before {
                *value = shape;
            }
        });
    }
}
