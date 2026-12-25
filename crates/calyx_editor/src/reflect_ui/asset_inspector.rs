use std::cell::Cell;

use super::inspector_registry::InspectorRegistry;
use super::inspector_ui::InspectorUi;
use crate::session::EditorSession;
use calyx_engine::context::GameContext;
use calyx_engine::reflect_trait;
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

/// What an asset inspector draws with: the asset, the game it belongs to
/// and the inspectors of the values in it.
#[derive(Copy, Clone)]
pub struct AssetInspectorContext<'a> {
    pub game: &'a GameContext,
    pub inspectors: &'a InspectorRegistry,
    /// The audio clip to play in this frame. A preview ends in the first frame
    /// that leaves it `None`, so none goes on without a button to stop it.
    pub audio_preview: &'a Cell<Option<Uuid>>,
    /// The asset being inspected.
    pub asset_id: Uuid,
}

#[reflect_trait]
pub trait AssetInspector: Send + Sync {
    fn target_type_uuid(&self) -> Uuid;
    /// Shows the fields of the asset `ctx.asset_id`, under its name. Like
    /// [`TypeInspector::show`](super::type_inspector::TypeInspector::show) it runs once to
    /// build them and once to read what the user did.
    fn show(&self, ui: &mut InspectorUi, ctx: &AssetInspectorContext) {
        let _ = (ui, ctx);
    }
    /// Shows the parts of the asset that have a section each, below its fields. It runs
    /// twice too.
    fn show_sections(&self, ui: &mut InspectorUi, ctx: &AssetInspectorContext) {
        let _ = (ui, ctx);
    }
    /// Whether an edit is written to the asset's file soon after, without Save.
    fn saves_edits(&self) -> bool {
        false
    }
    /// The items the content browser shows in the menu of the asset, after "Open".
    fn menu_items(&self, session: &EditorSession, asset_id: Uuid) -> Vec<AssetMenuItem> {
        let _ = (session, asset_id);
        Vec::new()
    }
}
