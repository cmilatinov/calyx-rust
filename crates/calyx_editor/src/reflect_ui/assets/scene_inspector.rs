use crate::session::EditorSession;
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::scene::Scene;
use calyx_engine::utils::TypeUuid;
use uuid::Uuid;

use crate::asset_open::{AssetOpenOutcome, AssetOpener, ReflectAssetOpener, SceneOpenTarget};
use crate::reflect_ui::asset_inspector::{AssetInspector, ReflectAssetInspector};

#[derive(Default, Clone, TypeUuid, Reflect)]
#[reflect(Default, AssetInspector, AssetOpener)]
pub struct SceneInspector;

impl AssetInspector for SceneInspector {
    fn target_type_uuid(&self) -> Uuid {
        Scene::type_uuid()
    }
}

/// A scene opens as the authoring scene, as the Open scene command does.
impl AssetOpener for SceneInspector {
    fn target_type_uuid(&self) -> Uuid {
        Scene::type_uuid()
    }

    fn open_unavailable_reason(
        &self,
        session: &EditorSession,
        _asset_id: Uuid,
    ) -> Option<&'static str> {
        if !session.assemblies_loaded() {
            return Some("Build project assemblies before opening scenes");
        }
        session.scene_switch_refusal()
    }

    fn open(&self, session: &mut EditorSession, asset_id: Uuid) -> AssetOpenOutcome {
        session.request_scene_open(SceneOpenTarget::Asset(asset_id))
    }
}
