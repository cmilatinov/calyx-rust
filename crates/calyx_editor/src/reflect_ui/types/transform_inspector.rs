use calyx_engine::component::ComponentTransform;
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::type_uuids;
use calyx_engine::utils::TypeUuid;
use uuid::Uuid;

use crate::reflect_ui::inspector_ui::{InspectorUi, Number};
use crate::reflect_ui::slot::Slot;
use crate::reflect_ui::type_inspector::{InspectorContext, ReflectTypeInspector, TypeInspector};
use nalgebra::UnitQuaternion;
use nalgebra_glm::Vec3;

use super::vec_inspector::STEP;
use crate::reflect_ui::type_inspector::ComponentAction;

/// How many degrees a drag turns the object for each point.
const DEGREES: f64 = 1.0;

#[derive(Default, Clone, TypeUuid, Reflect)]
#[reflect(Default, TypeInspector)]
pub struct TransformInspector;

impl TypeInspector for TransformInspector {
    fn target_type_uuids(&self) -> Vec<Uuid> {
        type_uuids!(ComponentTransform)
    }

    fn show(&self, ui: &mut InspectorUi, _ctx: &InspectorContext, value: &mut Slot) {
        value.with(|component: &mut ComponentTransform| {
            let transform = &mut component.transform;
            ui.named("Position", |ui| {
                ui.vector(&mut transform.position, Number::step(STEP));
            });
            ui.named("Rotation", |ui| {
                let (z, y, x) = transform.rotation.euler_angles();
                let mut degrees = Vec3::new(x, y, z).map(f32::to_degrees);
                if ui.vector(&mut degrees, Number::degrees(DEGREES)) {
                    let [x, y, z] = degrees.map(f32::to_radians).into();
                    transform.rotation = UnitQuaternion::from_euler_angles(z, y, x);
                }
            });
            ui.named("Scale", |ui| {
                ui.vector(&mut transform.scale, Number::step(STEP));
            });
        });
    }

    fn actions(&self) -> &'static [ComponentAction] {
        &[ComponentAction {
            name: "Reset",
            run: |component| {
                if let Some(component) = component.downcast_mut::<ComponentTransform>() {
                    component.transform = Default::default();
                }
            },
        }]
    }
}
