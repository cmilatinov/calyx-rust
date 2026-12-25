use std::cell::Cell;

use super::inspector_registry::InspectorRegistry;
use crate::session::EditorSession;
use crate::thumbnail::ThumbnailHandle;
use calyx_engine::context::GameContext;
use calyx_engine::reflect_trait;
use egui::Ui;
use uuid::Uuid;

/// What an item of an asset's menu does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetInspectorAction {
    /// Instantiate the prefab asset into the scene, as one undo step.
    ImportPrefab(Uuid),
    /// Update the open scene's instances of the prefab asset from it, as one
    /// undo step.
    UpdatePrefabInstances(Uuid),
    /// Ask for a file and write a material with the shader asset to it.
    CreateMaterial(Uuid),
}

/// An item that an asset inspector adds to the menu of its assets in the content
/// browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetMenuItem {
    pub label: &'static str,
    /// Why the item cannot be picked now.
    pub unavailable: Option<&'static str>,
    pub action: AssetInspectorAction,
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
    /// The audio clip to play in this frame. A preview ends in the first frame
    /// that leaves it `None`, so none goes on without a button to stop it.
    pub audio_preview: &'a Cell<Option<Uuid>>,
    /// The asset being inspected.
    pub asset_id: Uuid,
}

#[reflect_trait]
pub trait AssetInspector: Send + Sync {
    fn target_type_uuid(&self) -> Uuid;
    /// Draws the editing widgets for the asset `ctx.asset_id`.
    fn show_inspector(&self, ui: &mut Ui, ctx: &AssetInspectorContext) {
        let _ = (ui, ctx);
    }
    /// The items the content browser shows in the menu of the asset, after "Open".
    fn menu_items(&self, session: &EditorSession, asset_id: Uuid) -> Vec<AssetMenuItem> {
        let _ = (session, asset_id);
        Vec::new()
    }
}
