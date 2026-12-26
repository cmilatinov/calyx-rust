use calyx_engine::component::ParticleBillboard;
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::utils::TypeUuid;
use nalgebra_glm::Vec3;
use uuid::Uuid;

use crate::reflect_ui::inspector_ui::{InspectorUi, Number};
use crate::reflect_ui::slot::Slot;
use crate::reflect_ui::type_inspector::{InspectorContext, ReflectTypeInspector, TypeInspector};

use super::vec_inspector::STEP;

#[derive(Default, Clone, TypeUuid, Reflect)]
#[reflect(Default, TypeInspector)]
#[uuid = "5b0a7d2e-6a35-4c0c-9a5e-0c0d3b7e9f41"]
pub struct ParticleBillboardInspector;

/// `billboard` and the other ones it can become, which keep its length and direction.
fn billboards(billboard: ParticleBillboard) -> [(ParticleBillboard, &'static str); 3] {
    let (direction, length_scale) = match billboard {
        ParticleBillboard::CameraFacing => (Vec3::z(), 1.0),
        ParticleBillboard::VelocityAligned { length_scale } => (Vec3::z(), length_scale),
        ParticleBillboard::Directional {
            direction,
            length_scale,
        } => (direction, length_scale),
    };
    let along_velocity = ParticleBillboard::VelocityAligned { length_scale };
    let along_direction = ParticleBillboard::Directional {
        direction,
        length_scale,
    };
    [
        (ParticleBillboard::CameraFacing, "Camera Facing"),
        (along_velocity, "Velocity Aligned"),
        (along_direction, "Directional"),
    ]
}

impl TypeInspector for ParticleBillboardInspector {
    fn target_type_uuids(&self) -> Vec<Uuid> {
        vec![ParticleBillboard::type_uuid()]
    }

    fn draws_own_rows(&self) -> bool {
        true
    }

    fn show(&self, ui: &mut InspectorUi, _ctx: &InspectorContext, value: &mut Slot) {
        value.with(|value: &mut ParticleBillboard| {
            let before = *value;
            let mut billboard = before;
            if before == ParticleBillboard::CameraFacing {
                ui.row(|ui| ui.one_of(&mut billboard, billboards(before)));
            } else {
                ui.fold(
                    |ui| ui.one_of(&mut billboard, billboards(before)),
                    |ui| {
                        let length = match value {
                            ParticleBillboard::CameraFacing => return,
                            ParticleBillboard::VelocityAligned { length_scale } => length_scale,
                            ParticleBillboard::Directional {
                                direction,
                                length_scale,
                            } => {
                                ui.named("Direction", |ui| {
                                    ui.vector(direction, Number::step(STEP));
                                });
                                length_scale
                            }
                        };
                        ui.named("Length Scale", |ui| {
                            ui.float(length, Number::step(STEP).range(1.0, f64::INFINITY));
                        });
                    },
                );
            }
            if billboard != before {
                *value = billboard;
            }
        });
    }
}
