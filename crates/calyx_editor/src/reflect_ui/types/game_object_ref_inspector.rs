use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::scene::GameObjectRef;
use calyx_engine::type_uuids;
use calyx_engine::utils::TypeUuid;
use uuid::Uuid;

use crate::reflect_ui::inspector_ui::InspectorUi;
use crate::reflect_ui::slot::Slot;
use crate::reflect_ui::type_inspector::{InspectorContext, ReflectTypeInspector, TypeInspector};

#[derive(Default, Clone, TypeUuid, Reflect)]
#[reflect(Default, TypeInspector)]
pub struct GameObjectRefInspector;

impl TypeInspector for GameObjectRefInspector {
    fn target_type_uuids(&self) -> Vec<Uuid> {
        type_uuids!(GameObjectRef)
    }

    fn show(&self, ui: &mut InspectorUi, ctx: &InspectorContext, value: &mut Slot) {
        value.with(|object: &mut GameObjectRef| ui.object(object, ctx.scene));
    }
}
