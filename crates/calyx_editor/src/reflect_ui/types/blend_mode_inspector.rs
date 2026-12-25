use calyx_engine::component::ParticleBlendMode;
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::utils::TypeUuid;
use uuid::Uuid;

use crate::reflect_ui::inspector_ui::InspectorUi;
use crate::reflect_ui::slot::Slot;
use crate::reflect_ui::type_inspector::{InspectorContext, ReflectTypeInspector, TypeInspector};

const MODES: [(ParticleBlendMode, &str); 2] = [
    (ParticleBlendMode::Alpha, "Alpha"),
    (ParticleBlendMode::Additive, "Additive"),
];

#[derive(Default, Clone, TypeUuid, Reflect)]
#[uuid = "4f16380d-093c-412c-b73a-f33ea8f4dc4f"]
#[reflect(Default, TypeInspector)]
pub struct ParticleBlendModeInspector;

impl TypeInspector for ParticleBlendModeInspector {
    fn target_type_uuids(&self) -> Vec<Uuid> {
        vec![ParticleBlendMode::type_uuid()]
    }

    fn show(&self, ui: &mut InspectorUi, _ctx: &InspectorContext, value: &mut Slot) {
        value.with(|mode: &mut ParticleBlendMode| ui.one_of(mode, MODES));
    }
}
