use calyx_engine::math::Curve;
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::utils::TypeUuid;
use uuid::Uuid;

use crate::reflect_ui::curve_editor::KEY_STEP;
use crate::reflect_ui::inspector_ui::{InspectorUi, Number};
use crate::reflect_ui::slot::Slot;
use crate::reflect_ui::type_inspector::{InspectorContext, ReflectTypeInspector, TypeInspector};

/// Shows a [`Curve`] with its editor under its name, and as a small picture beside the name
/// while the editor is closed.
#[derive(Default, Clone, TypeUuid, Reflect)]
#[uuid = "fb42379b-3cb7-49fd-aedd-780a0fef6186"]
#[reflect(Default, TypeInspector)]
pub struct CurveInspector;

impl TypeInspector for CurveInspector {
    fn target_type_uuids(&self) -> Vec<Uuid> {
        vec![Curve::type_uuid()]
    }

    fn draws_own_rows(&self) -> bool {
        true
    }

    fn show(&self, ui: &mut InspectorUi, ctx: &InspectorContext, value: &mut Slot) {
        value.with(|value: &mut Curve| {
            let shown = value.clone();
            ui.fold(
                |ui| {
                    if !ui.is_open() {
                        ui.curve_preview(&shown);
                    }
                },
                |ui| ui.curve(value, Number::of_field(ctx.field(), KEY_STEP)),
            );
        });
    }
}
