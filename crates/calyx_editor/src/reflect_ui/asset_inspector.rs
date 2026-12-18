use super::inspector_registry::InspectorRegistry;
use super::type_inspector::InspectorResponse;
use crate::session::EditorSession;
use crate::thumbnail::ThumbnailHandle;
use calyx_engine::context::GameContext;
use calyx_engine::reflect_trait;
use egui::Ui;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetInspectorAction {
    None,
    /// Instantiate the prefab asset into the scene, as one undo step.
    ImportPrefab(Uuid),
    /// Update the open scene's instances of the prefab asset from it, as one
    /// undo step.
    UpdatePrefabInstances(Uuid),
}

/// What an asset inspector draws with: the asset, the game it belongs to,
/// and the editor's type inspectors and thumbnails.
#[derive(Copy, Clone)]
pub struct AssetInspectorContext<'a> {
    pub game: &'a GameContext,
    /// Draws values as the components of an object are drawn.
    pub inspectors: &'a InspectorRegistry,
    /// Draws asset thumbnails in asset selectors. `None` draws them without.
    pub thumbnails: Option<&'a ThumbnailHandle>,
    /// The asset being inspected.
    pub asset_id: Uuid,
}

#[reflect_trait]
pub trait AssetInspector: Send + Sync {
    fn target_type_uuid(&self) -> Uuid;
    /// Draws the editing widgets for the asset `ctx.asset_id` and reports
    /// what they did to it this frame, as
    /// [`TypeInspector::show_inspector`](super::type_inspector::TypeInspector::show_inspector)
    /// does for a value.
    fn show_inspector(&self, ui: &mut Ui, ctx: &AssetInspectorContext) -> InspectorResponse {
        let _ = (ui, ctx);
        InspectorResponse::NONE
    }
    fn has_context_menu(&self) -> bool {
        false
    }
    fn show_context_menu(
        &self,
        ui: &mut Ui,
        session: &mut EditorSession,
        asset_id: Uuid,
    ) -> AssetInspectorAction {
        let _ = (ui, session, asset_id);
        AssetInspectorAction::None
    }
}
