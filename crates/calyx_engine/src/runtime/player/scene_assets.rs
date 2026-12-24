//! The assets a scene needs before the player shows its first frame.

use crate::assets::animation_graph::AnimationGraph;
use crate::assets::material::Material;
use crate::assets::post_process_profile::PostProcessProfile;
use crate::assets::{Asset, AssetHandle, AssetRegistry, BackgroundLoad};
use crate::registries::Registries;
use crate::scene::{Prefab, Scene, SceneData, SceneId};
use serde_json::Value;
use std::collections::HashSet;
use uuid::Uuid;

/// Loads the assets a scene's components refer to, and the assets those refer
/// to in turn, on the registry's background threads.
///
/// It finds references by id in what a component or asset saves, because
/// reflection does not reach the fields of enum variants, such as a
/// collider's mesh or a material's textures.
#[derive(Default)]
pub(super) struct SceneAssets {
    /// The scene these are the assets of.
    scene: Option<SceneId>,
    /// Every asset found so far, so none is followed twice.
    found: HashSet<Uuid>,
    loading: Vec<Uuid>,
}

impl SceneAssets {
    /// Starts loading the assets of `scene` the first time it is given, and
    /// follows the references of those that have loaded since the last call.
    /// Returns whether every asset has loaded or failed to. The registry logs
    /// a failure.
    pub fn poll(&mut self, scene: &Scene, registries: &Registries) -> bool {
        let assets = registries.assets();
        if self.scene != Some(scene.id()) {
            *self = Self {
                scene: Some(scene.id()),
                ..Default::default()
            };
            for component in SceneData::from(scene)
                .components
                .values()
                .flat_map(|components| components.values())
            {
                self.find(component, assets);
            }
        }
        let mut index = 0;
        while let Some(&id) = self.loading.get(index) {
            match assets.load_dyn_by_id_in_background(id) {
                BackgroundLoad::Loading => index += 1,
                BackgroundLoad::Failed(_) => {
                    self.loading.swap_remove(index);
                }
                BackgroundLoad::Loaded(asset) => {
                    self.loading.swap_remove(index);
                    if let Some(saved) = saved_references(&asset) {
                        self.find(&saved, assets);
                    }
                }
            }
        }
        self.is_loaded(scene)
    }

    /// Whether [`Self::poll`] has found every asset of `scene` settled.
    pub fn is_loaded(&self, scene: &Scene) -> bool {
        self.scene == Some(scene.id()) && self.loading.is_empty()
    }

    /// Adds every asset id in `saved` that is new. Other ids, such as those of
    /// objects, are not registered as assets.
    fn find(&mut self, saved: &Value, assets: &AssetRegistry) {
        match saved {
            Value::String(text) => {
                let id = Uuid::try_parse(text).ok();
                if let Some(id) = id.filter(|id| assets.is_registered(*id)) {
                    if self.found.insert(id) {
                        self.loading.push(id);
                    }
                }
            }
            Value::Array(values) => values.iter().for_each(|value| self.find(value, assets)),
            Value::Object(fields) => fields.values().for_each(|value| self.find(value, assets)),
            _ => {}
        }
    }
}

/// What `asset` saves, for the asset types that refer to other assets.
fn saved_references(asset: &AssetHandle<dyn Asset>) -> Option<Value> {
    let saved = if let Some(material) = asset.try_downcast::<Material>() {
        serde_json::to_value(&*material.read())
    } else if let Some(prefab) = asset.try_downcast::<Prefab>() {
        serde_json::to_value(&*prefab.read())
    } else if let Some(graph) = asset.try_downcast::<AnimationGraph>() {
        serde_json::to_value(&*graph.read())
    } else {
        let profile = asset.try_downcast::<PostProcessProfile>()?;
        let saved = serde_json::to_value(&*profile.read());
        saved
    };
    saved
        .inspect_err(|error| {
            log::warn!(
                "Cannot read what asset {} refers to, so it loads when it is drawn: {error}",
                asset.id()
            )
        })
        .ok()
}

#[cfg(test)]
mod tests;
