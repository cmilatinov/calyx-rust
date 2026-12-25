use calyx_engine::component::{ComponentRigidBody, RigidBodyType};
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::type_uuids;
use calyx_engine::utils::TypeUuid;
use uuid::Uuid;

use crate::reflect_ui::inspector_ui::{InspectorUi, Number};
use crate::reflect_ui::slot::Slot;
use crate::reflect_ui::type_inspector::{InspectorContext, ReflectTypeInspector, TypeInspector};

const TYPES: [(RigidBodyType, &str); 4] = [
    (RigidBodyType::Dynamic, "Dynamic"),
    (RigidBodyType::Fixed, "Fixed"),
    (
        RigidBodyType::KinematicPositionBased,
        "Kinematic Position Based",
    ),
    (
        RigidBodyType::KinematicVelocityBased,
        "Kinematic Velocity Based",
    ),
];

#[derive(Default, Clone, TypeUuid, Reflect)]
#[reflect(Default, TypeInspector)]
pub struct RigidBodyInspector;

impl TypeInspector for RigidBodyInspector {
    fn target_type_uuids(&self) -> Vec<Uuid> {
        type_uuids!(ComponentRigidBody)
    }

    fn show(&self, ui: &mut InspectorUi, ctx: &InspectorContext, value: &mut Slot) {
        value.with(|body: &mut ComponentRigidBody| {
            ui.named("Type", |ui| ui.one_of(&mut body.ty, TYPES));
            ui.named("Mass", |ui| ui.float(&mut body.mass, Number::step(0.1)));
            ui.named("Gravity Scale", |ui| {
                let field = ctx.type_info.field("gravity_scale");
                ui.float(&mut body.gravity_scale, Number::of_field(field, 0.01));
            });
            ui.named("Can Sleep", |ui| ui.toggle(&mut body.can_sleep));
        });
    }
}
