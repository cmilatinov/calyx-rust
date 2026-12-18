use crate::reflect_ui::type_inspector::{
    InspectorContext, InspectorResponse, ReflectTypeInspector, TypeInspector,
};
use crate::reflect_ui::widgets::Widgets;
use calyx_engine::component::ComponentTransform;
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::type_uuids;
use calyx_engine::utils::TypeUuid;
use egui::Ui;
use nalgebra::UnitQuaternion;
use nalgebra_glm::Vec3;
use uuid::Uuid;

#[derive(Default, Clone, TypeUuid, Reflect)]
#[reflect(Default, TypeInspector)]
pub struct TransformInspector;

impl TypeInspector for TransformInspector {
    fn target_type_uuids(&self) -> Vec<Uuid> {
        type_uuids!(ComponentTransform)
    }

    fn show_inspector(
        &self,
        ui: &mut Ui,
        _ctx: &InspectorContext,
        instance: &mut dyn Reflect,
    ) -> InspectorResponse {
        let Some(t_comp) = instance.downcast_mut::<ComponentTransform>() else {
            return InspectorResponse::NONE;
        };
        let mut response = InspectorResponse::NONE;
        let mut transform = t_comp.transform;
        Widgets::inspector_prop_value(ui, "Position", |ui, _| {
            response |= Widgets::drag_float3(ui, 0.1, &mut transform.position);
        });
        Widgets::inspector_prop_value(ui, "Rotation", |ui, _| {
            let (z, y, x) = transform.rotation.euler_angles();
            let mut euler_rot = Vec3::new(x, y, z);
            let rotation = Widgets::drag_angle3(ui, &mut euler_rot);
            if rotation.changed {
                transform.rotation =
                    UnitQuaternion::from_euler_angles(euler_rot.z, euler_rot.y, euler_rot.x);
            }
            response |= rotation;
        });
        Widgets::inspector_prop_value(ui, "Scale", |ui, _| {
            response |= Widgets::drag_float3(ui, 0.1, &mut transform.scale);
        });
        if response.changed {
            t_comp.transform = transform;
        }
        response
    }

    fn show_inspector_context(
        &self,
        ui: &mut Ui,
        _ctx: &InspectorContext,
        instance: &mut dyn Reflect,
    ) -> InspectorResponse {
        if let Some(t_comp) = instance.downcast_mut::<ComponentTransform>() {
            if ui.button("Reset").clicked() {
                t_comp.transform = Default::default();
                ui.close_menu();
                return InspectorResponse::CHANGED;
            }
        }
        InspectorResponse::NONE
    }
}
