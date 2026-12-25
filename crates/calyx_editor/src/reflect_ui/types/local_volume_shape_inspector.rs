use calyx_engine::component::LocalVolumeShape;
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::utils::TypeUuid;
use uuid::Uuid;

use crate::reflect_ui::inspector_ui::{InspectorUi, Number};
use crate::reflect_ui::slot::Slot;
use crate::reflect_ui::type_inspector::{InspectorContext, ReflectTypeInspector, TypeInspector};
use nalgebra_glm::Vec3;

use super::vec_inspector::STEP;

/// Edits a local post-process volume's shape: a choice of box or sphere,
/// then its size.
#[derive(Default, Clone, TypeUuid, Reflect)]
#[uuid = "b6f1d0a4-7c2e-4f59-8a3d-5e9c1b2f7a60"]
#[reflect(Default, TypeInspector)]
pub struct LocalVolumeShapeInspector;

/// `shape` as a box and as a sphere of its size: the largest half extent of a box is the
/// radius of the sphere, and the radius of a sphere is every half extent.
fn shapes(shape: LocalVolumeShape) -> [(LocalVolumeShape, &'static str); 2] {
    let (as_box, as_sphere) = match shape {
        LocalVolumeShape::Box { half_extents } => {
            let radius = half_extents.abs().max();
            (shape, LocalVolumeShape::Sphere { radius })
        }
        LocalVolumeShape::Sphere { radius } => {
            let half_extents = Vec3::from_element(radius);
            (LocalVolumeShape::Box { half_extents }, shape)
        }
    };
    [(as_box, "Box"), (as_sphere, "Sphere")]
}

impl TypeInspector for LocalVolumeShapeInspector {
    fn target_type_uuids(&self) -> Vec<Uuid> {
        vec![LocalVolumeShape::type_uuid()]
    }

    fn draws_own_rows(&self) -> bool {
        true
    }

    fn show(&self, ui: &mut InspectorUi, _ctx: &InspectorContext, value: &mut Slot) {
        value.with(|value: &mut LocalVolumeShape| {
            let before = *value;
            let mut shape = before;
            ui.fold(
                |ui| ui.one_of(&mut shape, shapes(before)),
                |ui| match value {
                    LocalVolumeShape::Box { half_extents } => ui.named("Half Extents", |ui| {
                        ui.vector(half_extents, Number::step(STEP));
                    }),
                    LocalVolumeShape::Sphere { radius } => ui.named("Radius", |ui| {
                        ui.float(radius, Number::step(STEP).range(0.0, f64::INFINITY));
                    }),
                },
            );
            if shape != before {
                *value = shape;
            }
        });
    }
}
