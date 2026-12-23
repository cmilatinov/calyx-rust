//! Prefab assets, and how a scene makes, validates and instantiates them.
//! `link` links instances to their prefab and updates them.

use std::collections::HashMap;
use std::io::BufReader;
use std::path::Path;

use bimap::BiHashMap;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate as calyx_engine;
use crate::assets::error::AssetError;
use crate::assets::import;
use crate::assets::{Asset, LoadedAsset};
use crate::component::ComponentID;
use crate::reflect::TypeInfo;
use crate::registries::Registries;
use crate::scene::dropped_components::{log_dropped_components, registered_type_name};
use crate::scene::{DropReason, DroppedComponent, GameObject, Scene, SceneData, SceneError};
use crate::utils::TypeUuid;

pub use self::link::{PrefabLink, PrefabUpdate};

mod link;

/// Serialized subtree asset that can be instantiated into a [`crate::scene::Scene`].
///
/// A model file (FBX, glTF or GLB) loads as a prefab of its node tree. Its meshes, animations,
/// and for glTF its materials and textures, become sub-assets of the model, named after their
/// source names and made unique, with ids that stay the same while the names do. Each mesh
/// component takes the material its primitive names, or `engine/materials/default`.
#[derive(Serialize, TypeUuid)]
#[uuid = "960f1d60-3ad4-4f1d-92d3-cceb0e0623d7"]
pub struct Prefab {
    /// Serialized scene subtree.
    pub data: SceneData,
    /// UUID of the root object inside `data`.
    pub root: Uuid,
}

/// Helper type used when loading a prefab from JSON.
#[derive(Deserialize)]
pub struct PrefabData {
    /// Serialized scene subtree.
    pub data: SceneData,
    /// UUID of the root object inside `data`.
    pub root: Uuid,
}

impl From<PrefabData> for Prefab {
    fn from(value: PrefabData) -> Self {
        Self {
            data: value.data,
            root: value.root,
        }
    }
}

impl Asset for Prefab {
    fn asset_name() -> &'static str
    where
        Self: Sized,
    {
        "Prefab"
    }

    fn file_extensions() -> &'static [&'static str]
    where
        Self: Sized,
    {
        &["cxprefab", "fbx", "gltf", "glb"]
    }

    fn from_file(game: &Registries, path: &Path) -> Result<LoadedAsset<Self>, AssetError>
    where
        Self: Sized,
    {
        let load_error = || {
            AssetError::LoadError
                .with_path(path)
                .with_type(Self::asset_name())
        };
        let ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .ok_or_else(|| load_error().with_source("path has no valid file extension"))?;
        let asset_registry = game.assets();
        let meta = asset_registry
            .asset_meta_from_path(path)
            .ok_or_else(|| load_error().with_source("asset metadata not found"))?;
        if ext != "cxprefab" {
            import::prefab::import_model(game, path, meta)
        } else {
            let file = std::fs::OpenOptions::new()
                .read(true)
                .open(path)
                .map_err(|err| {
                    AssetError::LoadError
                        .with_path(path)
                        .with_type(Self::asset_name())
                        .with_source(err)
                })?;
            let reader = BufReader::new(file);
            let data: PrefabData = serde_json::from_reader(reader).map_err(|err| {
                AssetError::LoadError
                    .with_path(path)
                    .with_type(Self::asset_name())
                    .with_source(err)
            })?;
            Ok(LoadedAsset::new(data.into()))
        }
    }
}

/// A new prefab instance's root object, the components skipped while
/// instantiating it, and the map from each prefab object's UUID to its
/// instance object's UUID.
pub(crate) type MappedInstance = (GameObject, Vec<DroppedComponent>, BiHashMap<Uuid, Uuid>);

impl Scene {
    /// Serializes `game_object` and its descendants into a prefab asset.
    pub fn create_prefab(&self, game_object: GameObject) -> Prefab {
        Prefab {
            data: (self, game_object).into(),
            root: self.uuid(game_object),
        }
    }

    /// Checks that `prefab` is a single well-formed tree rooted at its root
    /// object, so instantiation cannot fail midway or leave stray objects.
    pub(crate) fn validate_prefab(&self, prefab: &Prefab) -> Result<(), SceneError> {
        let invalid = |reason: String| Err(SceneError::InvalidPrefab(reason));
        let components = &prefab.data.components;
        if !components.contains_key(&prefab.root) {
            return invalid(format!("root object {} is missing", prefab.root));
        }
        let component_registry = self.registries.components();
        let id_component = component_registry.component(ComponentID::type_uuid());
        for (object_id, object_components) in components {
            let has_id = id_component.as_ref().is_some_and(|component| {
                object_components
                    .get(&ComponentID::type_uuid())
                    .is_some_and(|data| component.deserialize(data).is_ok())
            });
            if !has_id {
                return invalid(format!("object {object_id} has no valid ID component"));
            }
        }
        let mut parents = HashMap::new();
        for (parent_id, children) in prefab.data.hierarchy.iter() {
            if !components.contains_key(parent_id) {
                return invalid(format!("hierarchy parent {parent_id} is missing"));
            }
            for child_id in children {
                if !components.contains_key(child_id) {
                    return invalid(format!("hierarchy child {child_id} is missing"));
                }
                if *child_id == prefab.root {
                    return invalid(format!("root object {child_id} has a parent"));
                }
                if parents.insert(*child_id, *parent_id).is_some() {
                    return invalid(format!("object {child_id} has multiple parents"));
                }
            }
        }
        for object_id in components.keys() {
            let mut current = *object_id;
            let mut steps = 0;
            while current != prefab.root {
                let Some(parent_id) = parents.get(&current) else {
                    return invalid(format!("object {object_id} is not reachable from the root"));
                };
                steps += 1;
                if steps > components.len() {
                    return Err(SceneError::HierarchyCycle);
                }
                current = *parent_id;
            }
        }
        Ok(())
    }
    /// Instantiates `prefab` into the scene and remaps any embedded
    /// [`GameObjectRef`](crate::scene::GameObjectRef) values to the newly created objects. Remapping happens
    /// while each component is deserialized, so references inside nested
    /// structs, lists and enum variants are remapped too. A reference to an
    /// object outside the prefab is left unchanged with a warning.
    ///
    /// Returns [`SceneError::InvalidPrefab`] when the prefab data is malformed.
    /// Every component skipped because its type is not registered or its
    /// data does not deserialize is logged in one warning.
    pub fn instantiate_prefab(
        &mut self,
        prefab: &Prefab,
        parent: Option<GameObject>,
    ) -> Result<GameObject, SceneError> {
        let (game_object, dropped) = self.instantiate_prefab_reporting(prefab, parent)?;
        log_dropped_components("the prefab", &dropped);
        Ok(game_object)
    }

    /// [`Self::instantiate_prefab`], returning the skipped components instead
    /// of logging them.
    pub fn instantiate_prefab_reporting(
        &mut self,
        prefab: &Prefab,
        parent: Option<GameObject>,
    ) -> Result<(GameObject, Vec<DroppedComponent>), SceneError> {
        let (game_object, dropped, _) = self.instantiate_prefab_mapped(prefab, parent)?;
        Ok((game_object, dropped))
    }

    /// [`Self::instantiate_prefab_reporting`], also returning the map from
    /// each prefab object's UUID to its instance object's UUID.
    pub(crate) fn instantiate_prefab_mapped(
        &mut self,
        prefab: &Prefab,
        parent: Option<GameObject>,
    ) -> Result<MappedInstance, SceneError> {
        self.validate_prefab(prefab)?;
        let mut dropped = Vec::new();
        let mut names = HashMap::new();
        let id_mapping = prefab
            .data
            .components
            .keys()
            .map(|game_object_id| (*game_object_id, Uuid::new_v4()))
            .collect::<BiHashMap<_, _>>();

        let component_registry = self.registries.components();
        let type_registry = self.registries.types();
        for (game_object_id, components) in prefab.data.components.iter() {
            let new_game_object_id = *id_mapping.get_by_left(game_object_id).ok_or_else(|| {
                SceneError::InvalidPrefab(format!("object {game_object_id} has no mapped id"))
            })?;
            let id = components
                .get(&ComponentID::type_uuid())
                .and_then(|data| serde_json::from_value::<ComponentID>(data.clone()).ok())
                .ok_or_else(|| {
                    SceneError::InvalidPrefab(format!("object {game_object_id} has no valid id"))
                })?;
            names.insert(*game_object_id, id.name.clone());
            self.spawn(
                ComponentID {
                    id: new_game_object_id,
                    ..id
                },
                None,
            );
        }

        // Every `GameObjectRef` in the components is remapped to the
        // instance's objects, wherever serde reaches it.
        for (game_object_id, components) in prefab.data.components.iter() {
            let new_game_object_id = *id_mapping.get_by_left(game_object_id).ok_or_else(|| {
                SceneError::InvalidPrefab(format!("object {game_object_id} has no mapped id"))
            })?;
            let game_object = self.find(new_game_object_id).ok_or_else(|| {
                SceneError::InvalidPrefab(format!("object {game_object_id} was not created"))
            })?;
            let mut skip = |type_uuid: Uuid, type_name: Option<String>, reason: DropReason| {
                dropped.push(DroppedComponent {
                    object_id: *game_object_id,
                    object_name: names.get(game_object_id).cloned().unwrap_or_default(),
                    type_uuid,
                    type_name,
                    reason,
                })
            };
            for (component_id, data) in components {
                // The object was spawned with its id component.
                if *component_id == ComponentID::type_uuid() {
                    continue;
                }
                let component = match type_registry.type_info_by_id(*component_id) {
                    Some(TypeInfo::Struct(_)) => component_registry.component(*component_id),
                    _ => None,
                };
                let Some(component) = component else {
                    skip(
                        *component_id,
                        registered_type_name(&type_registry, *component_id),
                        DropReason::Unregistered,
                    );
                    continue;
                };
                let instance = match component.deserialize_remapped(data, &id_mapping) {
                    Ok(instance) => instance,
                    Err(err) => {
                        skip(
                            *component_id,
                            Some(component.type_name().to_owned()),
                            DropReason::Invalid(err.to_string()),
                        );
                        continue;
                    }
                };
                if self.bind_instance(game_object, component, instance)
                    && !prefab
                        .data
                        .is_component_enabled(*game_object_id, *component_id)
                {
                    self.disable_loaded(game_object, *component_id, component);
                }
            }
        }

        for (parent_id, children) in prefab.data.hierarchy.iter() {
            let Some(new_parent_id) = id_mapping.get_by_left(parent_id) else {
                continue;
            };
            let Some(parent) = self.find(*new_parent_id) else {
                continue;
            };
            for child_id in children {
                let Some(new_child_id) = id_mapping.get_by_left(child_id) else {
                    continue;
                };
                let Some(child) = self.find(*new_child_id) else {
                    continue;
                };
                self.set_parent(child, Some(parent))?;
            }
        }

        let prefab_uuid = id_mapping.get_by_left(&prefab.root).ok_or_else(|| {
            SceneError::InvalidPrefab(format!("root object {} is missing", prefab.root))
        })?;
        let game_object = self.find(*prefab_uuid).ok_or_else(|| {
            SceneError::InvalidPrefab(format!("root object {} was not created", prefab.root))
        })?;

        if let Some(parent) = parent {
            self.set_parent(game_object, Some(parent))?;
        }

        Ok((game_object, dropped, id_mapping))
    }
}

#[cfg(test)]
mod tests;
