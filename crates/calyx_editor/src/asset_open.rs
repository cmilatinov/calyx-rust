//! Opening assets: the one dispatch that double-click and Enter in the content
//! browser, its context menu's "Open" and `calyx_ctl asset open` all go
//! through.
//!
//! Each asset type that opens somewhere registers an [`AssetOpener`] next to
//! its asset inspector, reflected like the inspector, and
//! [`AssetOpenerRegistry`] finds it by asset type UUID. A type without one is
//! opened by selecting it, so the inspector shows it.
//!
//! Scene opens wait on the unsaved-scene prompt (`scene_switch.rs`) when the
//! open scene has unsaved changes. Scene and prefab openers refuse during
//! play, while the authoring scene cannot change under the simulation.

use std::collections::HashMap;

use calyx_engine::context::GameContext;
use calyx_engine::reflect::type_registry::TypeRegistry;
use calyx_engine::reflect::ReflectDefault;
use calyx_engine::{reflect_trait, type_uuids};
use uuid::Uuid;

use crate::selection::{Selection, SelectionType};
use crate::session::EditorSession;
use crate::EditorAppState;

mod scene_switch;
#[cfg(test)]
mod tests;

pub(crate) use self::scene_switch::{
    show_unsaved_scene_prompt, SceneOpenTarget, SceneSwitch, SceneSwitchAnswer,
};

/// Why scene and prefab opens are refused during play.
pub(crate) const OPEN_DURING_PLAY: &str = "Stop play mode before opening a scene or prefab";

/// What an asset open did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AssetOpenOutcome {
    /// The asset opened where it belongs: as the scene, in prefab mode, in
    /// its panel or in the OS default app.
    Opened,
    /// The asset is selected, so the inspector shows it. What a type without
    /// an opener gets.
    Selected,
    /// The open waits on the user's answer about unsaved changes.
    Prompted,
    /// The open was refused or failed, for the reason given, which is also
    /// logged.
    Refused(String),
}

/// How one asset type opens. Implemented next to the type's asset inspector
/// and registered with `#[reflect(Default, AssetOpener)]`.
#[reflect_trait]
pub(crate) trait AssetOpener: Send + Sync {
    /// The asset type this opener opens.
    fn target_type_uuid(&self) -> Uuid;

    /// Why the asset `asset_id` cannot open now, if it cannot. The context
    /// menu disables "Open" with it as hover text, and the dispatch refuses
    /// with it.
    fn open_unavailable_reason(
        &self,
        session: &EditorSession,
        asset_id: Uuid,
    ) -> Option<&'static str> {
        let _ = (session, asset_id);
        None
    }

    /// Opens the asset `asset_id`.
    fn open(&self, session: &mut EditorSession, asset_id: Uuid) -> AssetOpenOutcome;
}

/// The asset openers, by the asset type UUID they open.
#[derive(Default)]
pub(crate) struct AssetOpenerRegistry {
    openers: HashMap<Uuid, Box<dyn AssetOpener>>,
}

impl AssetOpenerRegistry {
    /// Collects every reflected type that registers an [`AssetOpener`].
    pub(crate) fn new(registry: &TypeRegistry) -> Self {
        let mut openers = HashMap::new();
        for type_id in registry.all_of(type_uuids!(ReflectDefault, ReflectAssetOpener)) {
            let (Some(meta_default), Some(meta_opener)) = (
                registry.trait_meta::<ReflectDefault>(type_id),
                registry.trait_meta::<ReflectAssetOpener>(type_id),
            ) else {
                continue;
            };
            let Ok(opener) = meta_opener.get_boxed(meta_default.default()) else {
                continue;
            };
            openers.insert(opener.target_type_uuid(), opener);
        }
        Self { openers }
    }

    /// The opener of the asset type `type_uuid`, if it has one.
    pub(crate) fn lookup(&self, type_uuid: Uuid) -> Option<&dyn AssetOpener> {
        self.openers.get(&type_uuid).map(|opener| opener.as_ref())
    }

    /// The opener of the asset `asset_id`'s type, if it has one.
    fn opener_of(&self, game: &GameContext, asset_id: Uuid) -> Option<&dyn AssetOpener> {
        let type_uuid = game
            .assets
            .registries
            .assets
            .read()
            .asset_meta_from_id(asset_id)?
            .type_uuid;
        self.lookup(type_uuid)
    }

    /// Why the asset `asset_id` cannot open now, if it cannot. Assets without
    /// an opener can always be selected.
    pub(crate) fn open_unavailable_reason(
        &self,
        session: &EditorSession,
        asset_id: Uuid,
    ) -> Option<&'static str> {
        self.opener_of(&session.game, asset_id)?
            .open_unavailable_reason(session, asset_id)
    }

    /// Opens the asset `asset_id` through its type's opener, or selects it
    /// when its type has none.
    pub(crate) fn open(&self, session: &mut EditorSession, asset_id: Uuid) -> AssetOpenOutcome {
        let Some(opener) = self.opener_of(&session.game, asset_id) else {
            session.select_asset(asset_id);
            return AssetOpenOutcome::Selected;
        };
        if let Some(reason) = opener.open_unavailable_reason(session, asset_id) {
            log::warn!(
                "Cannot open asset {}: {reason}",
                session.asset_label(asset_id)
            );
            return AssetOpenOutcome::Refused(reason.to_string());
        }
        opener.open(session, asset_id)
    }
}

impl EditorSession {
    /// Selects the asset `asset_id`, so the inspector shows it.
    pub(crate) fn select_asset(&mut self, asset_id: Uuid) {
        self.selection = Selection::from_id(SelectionType::Asset, asset_id);
    }

    /// Whether a simulation copy of the scene exists, playing or paused.
    pub(crate) fn in_play_mode(&self) -> bool {
        self.game.scenes.has_simulation_scene()
    }

    /// The asset's path for log messages, else its id.
    pub(crate) fn asset_label(&self, asset_id: Uuid) -> String {
        self.game
            .assets
            .registries
            .assets
            .read()
            .asset_meta_from_id(asset_id)
            .and_then(|meta| meta.path)
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| asset_id.to_string())
    }
}

impl EditorAppState {
    /// Opens the asset `asset_id` where it belongs, or selects it when its
    /// type has no opener.
    pub(crate) fn open_asset(&mut self, asset_id: Uuid) -> AssetOpenOutcome {
        self.asset_openers.open(&mut self.session, asset_id)
    }

    /// Why the asset `asset_id` cannot open now, if it cannot.
    pub(crate) fn asset_open_unavailable_reason(&self, asset_id: Uuid) -> Option<&'static str> {
        self.asset_openers
            .open_unavailable_reason(&self.session, asset_id)
    }
}
