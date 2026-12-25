use crate::session::EditorSession;
use calyx_engine::context::GameContext;
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::scene::Prefab;
use calyx_engine::utils::TypeUuid;

use uuid::Uuid;

use crate::asset_open::{AssetOpenOutcome, AssetOpener, ReflectAssetOpener, OPEN_DURING_PLAY};
use crate::panel::PanelId;
use crate::prefab_instances;
use crate::prefab_mode::PrefabOpenRequest;
use crate::reflect_ui::asset_inspector::{
    AssetInspector, AssetInspectorAction, AssetMenuItem, ReflectAssetInspector,
};
use crate::scene_edit::SceneEdit;

#[derive(Default, Clone, TypeUuid, Reflect)]
#[reflect(Default, AssetInspector, AssetOpener)]
pub struct PrefabInspector;

impl AssetInspector for PrefabInspector {
    fn target_type_uuid(&self) -> Uuid {
        Prefab::type_uuid()
    }

    fn menu_items(&self, session: &EditorSession, asset_id: Uuid) -> Vec<AssetMenuItem> {
        let scene = session.game.scenes.simulation_scene();
        let has_instances = scene.linked_prefabs().contains(&asset_id);
        vec![
            AssetMenuItem {
                label: "Import",
                unavailable: None,
                action: AssetInspectorAction::ImportPrefab(asset_id),
            },
            AssetMenuItem {
                label: "Update Instances",
                unavailable: (!has_instances)
                    .then_some("The open scene has no linked instances of this prefab"),
                action: AssetInspectorAction::UpdatePrefabInstances(asset_id),
            },
        ]
    }
}

/// A prefab opens in prefab mode, asking first about the open prefab's
/// unsaved changes.
impl AssetOpener for PrefabInspector {
    fn target_type_uuid(&self) -> Uuid {
        Prefab::type_uuid()
    }

    fn open_unavailable_reason(
        &self,
        session: &EditorSession,
        asset_id: Uuid,
    ) -> Option<&'static str> {
        if session.in_play_mode() {
            return Some(OPEN_DURING_PLAY);
        }
        if !session.assemblies_loaded() {
            return Some("Build project assemblies before opening prefabs");
        }
        let editable = session
            .game
            .registries
            .assets()
            .asset_meta_from_id(asset_id)
            .and_then(|meta| meta.path)
            .is_some_and(|path| path.extension().is_some_and(|ext| ext == "cxprefab"));
        (!editable).then_some("Prefabs imported from model files cannot be edited")
    }

    fn open(&self, session: &mut EditorSession, asset_id: Uuid) -> AssetOpenOutcome {
        match session.request_prefab_open(asset_id) {
            Ok(PrefabOpenRequest::Opened) => {
                session.focus_panel(PanelId::Viewport);
                AssetOpenOutcome::Opened
            }
            Ok(PrefabOpenRequest::Prompted) => AssetOpenOutcome::Prompted,
            Err(error) => {
                log::error!("{error}");
                AssetOpenOutcome::Refused(error)
            }
        }
    }
}

impl PrefabInspector {
    /// Instantiates the prefab asset `asset_id` at the scene root through
    /// `edit`, linked to the prefab.
    pub fn import(edit: &mut SceneEdit, game: &mut GameContext, asset_id: Uuid) {
        if let Err(err) = prefab_instances::instantiate_prefab(edit, game, asset_id) {
            log::error!("{err}");
        }
    }
}
