use calyx_engine::math::Gradient;
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::utils::TypeUuid;
use uuid::Uuid;

use crate::reflect_ui::inspector_ui::InspectorUi;
use crate::reflect_ui::slot::Slot;
use crate::reflect_ui::type_inspector::{InspectorContext, ReflectTypeInspector, TypeInspector};

/// Shows a [`Gradient`] with its editor under its name, and as a small picture beside the name
/// while the editor is closed.
#[derive(Default, Clone, TypeUuid, Reflect)]
#[uuid = "4b9e2c71-0d3a-4f6e-8a15-c27d9e6b3f08"]
#[reflect(Default, TypeInspector)]
pub struct GradientInspector;

impl TypeInspector for GradientInspector {
    fn target_type_uuids(&self) -> Vec<Uuid> {
        vec![Gradient::type_uuid()]
    }

    fn draws_own_rows(&self) -> bool {
        true
    }

    fn show(&self, ui: &mut InspectorUi, _ctx: &InspectorContext, value: &mut Slot) {
        value.with(|value: &mut Gradient| {
            let shown = value.clone();
            ui.fold(
                |ui| {
                    if !ui.is_open() {
                        ui.gradient_preview(&shown);
                    }
                },
                |ui| ui.gradient(value),
            );
        });
    }
}
