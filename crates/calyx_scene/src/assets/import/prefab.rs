//! Model-to-prefab import: turns an FBX, glTF or GLB file into a [`Prefab`] of its node tree,
//! with its meshes, animations, materials and textures as sub-assets of the model.

use crate::assets::animation::Animation;
use crate::assets::error::AssetError;
use crate::assets::import::{self, ImportedNode};
use crate::assets::material::Material;
use crate::assets::mesh::Mesh;
use crate::assets::texture::Texture;
use crate::assets::AssetHandle;
use crate::assets::{Asset, AssetMeta, AssetRegistry, LoadedAsset};
use crate::component::{
    ComponentBone, ComponentID, ComponentMesh, ComponentSkinnedMesh, ComponentTransform,
};
use crate::math::Transform;
use crate::registries::Registries;
use crate::render::Shader;
use crate::scene::{Prefab, SceneData};
use crate::utils::{self, TypeUuid};
use nalgebra_glm::Mat4;
use serde_json::json;
use std::collections::HashSet;
use std::path::Path;
use uuid::Uuid;

/// Material of an imported mesh whose primitive names no material.
const DEFAULT_MATERIAL_NAME: &str = AssetRegistry::DEFAULT_MATERIAL;
/// Shader of the materials imported from a model file.
const IMPORTED_MATERIAL_SHADER_NAME: &str = "engine/shaders/mesh/pbr";

/// Loads the model file at `path`, registered as `meta`, as a prefab of its node tree, and
/// creates or updates its meshes, animations, materials and textures as sub-assets of the model.
pub(crate) fn import_model(
    game: &Registries,
    path: &Path,
    meta: AssetMeta,
) -> Result<LoadedAsset<Prefab>, AssetError> {
    let asset_registry = game.assets();
    let mut scene = import::import(asset_registry.source().as_ref(), path)
        .map_err(|err| err.with_type(Prefab::asset_name()))?;
    import::lods::group(&mut scene);

    // Every sub-asset of the model shares one namespace, so names are taken in a fixed
    // order, meshes first, and each keeps its id across reimports of the same file.
    let groups = [
        (
            scene
                .meshes
                .iter()
                .map(|m| m.name.as_str())
                .collect::<Vec<_>>(),
            "mesh",
            Mesh::type_uuid(),
        ),
        (
            scene.animations.iter().map(|a| a.name.as_str()).collect(),
            "animation",
            Animation::type_uuid(),
        ),
        (
            scene.materials.iter().map(|m| m.name.as_str()).collect(),
            "material",
            Material::type_uuid(),
        ),
        (
            scene.textures.iter().map(|t| t.name.as_str()).collect(),
            "texture",
            Texture::type_uuid(),
        ),
    ];
    let mut sub_asset_names = SubAssetNames::new(
        asset_registry,
        &meta,
        groups.iter().flat_map(|(names, fallback, _)| {
            names.iter().map(|name| sub_asset_stem(name, fallback))
        }),
    );
    let [mesh_names, animation_names, material_names, texture_names] =
        groups.map(|(names, fallback, type_uuid)| {
            names
                .into_iter()
                .map(|name| sub_asset_names.allocate(name, fallback, type_uuid))
                .collect::<Vec<_>>()
        });

    let mut textures = Vec::new();
    for (texture, name) in scene.textures.iter().zip(&texture_names) {
        textures.push(match Texture::from_imported(game, name, texture) {
            Ok(texture) => Some(
                asset_registry
                    .create_or_update_sub_asset(meta.id, &meta.name, name, texture)?
                    .id(),
            ),
            Err(error) => {
                log::warn!(
                    "Texture {name} of {} did not upload, so the slots sampling it keep \
                     their default: {error}",
                    meta.name
                );
                None
            }
        });
    }

    let mut materials = Vec::new();
    if !scene.materials.is_empty() {
        let shader = asset_registry.load::<Shader>(IMPORTED_MATERIAL_SHADER_NAME)?;
        for (material, name) in scene.materials.iter().zip(&material_names) {
            let material = Material::from_imported(game, shader.clone(), material, &textures);
            materials.push(
                asset_registry
                    .create_or_update_sub_asset(meta.id, &meta.name, name, material)?
                    .id(),
            );
        }
    }

    let mut bones = HashSet::new();
    let mut meshes = Vec::new();
    for (mesh, name) in scene.meshes.iter_mut().zip(&mesh_names) {
        let mut asset = Mesh::from_imported(mesh);
        asset.lods = mesh.lods.take();
        let mesh_ref =
            asset_registry.create_or_update_sub_asset(meta.id, &meta.name, name, asset)?;
        let material_id = match mesh.material.and_then(|index| materials.get(index)) {
            Some(id) => *id,
            None => default_material_id(asset_registry)?,
        };
        meshes.push((mesh_ref, material_id));
        bones.extend(mesh.bones.iter().map(|bone| bone.name.clone()));
    }

    let (data, root) = Prefab::scene_data(&bones, &meshes, &scene.root);

    let mut animations = Vec::new();
    for (anim, name) in scene.animations.into_iter().zip(&animation_names) {
        let anim_ref = asset_registry.create_or_update_sub_asset(
            meta.id,
            &meta.name,
            name,
            Animation::from_imported(anim),
        )?;
        animations.push(anim_ref.id());
    }

    Ok(LoadedAsset {
        asset: Prefab { data, root },
        sub_assets: meshes
            .into_iter()
            .map(|(mesh_ref, _)| mesh_ref.id())
            .chain(animations)
            .chain(materials)
            .chain(textures.into_iter().flatten())
            .collect(),
    })
}

/// The name a sub-asset takes before it is made unique: its source name, or `fallback_name`.
fn sub_asset_stem<'a>(source_name: &'a str, fallback_name: &'a str) -> &'a str {
    if source_name.is_empty() {
        fallback_name
    } else {
        source_name
    }
}

/// Allocates the unique local names of a model's sub-assets for one import.
///
/// A name is the [`sub_asset_stem`] with the lowest `_N` suffix that no earlier sub-asset of this
/// import took and that the registry does not hold as another type, under another parent, or as
/// a file asset, since the registry would refuse it. When that name is new to the model, a
/// sub-asset of the same type that the model had under a suffix of this stem keeps that name, and
/// so its id: a texture suffixed `Paint_1` because a material held `Paint` stays `Paint_1` after
/// the material is renamed. A suffixed name that is also the stem of another sub-asset in this
/// import is left to that sub-asset. When the model's sub-assets already have the names this
/// import gives them, every one keeps its name.
struct SubAssetNames<'a> {
    registry: &'a AssetRegistry,
    parent: &'a AssetMeta,
    /// The model's sub-assets before this import.
    previous: Vec<AssetMeta>,
    /// The stem of every sub-asset in this import.
    stems: HashSet<String>,
    used: HashSet<String>,
}

impl<'a> SubAssetNames<'a> {
    fn new<'s>(
        registry: &'a AssetRegistry,
        parent: &'a AssetMeta,
        stems: impl IntoIterator<Item = &'s str>,
    ) -> Self {
        Self {
            registry,
            parent,
            previous: parent
                .children
                .iter()
                .filter_map(|id| registry.asset_meta_from_id(*id))
                .collect(),
            stems: stems.into_iter().map(str::to_string).collect(),
            used: HashSet::new(),
        }
    }

    fn allocate(&mut self, source_name: &str, fallback_name: &str, type_uuid: Uuid) -> String {
        let stem = sub_asset_stem(source_name, fallback_name);
        let available = (0..)
            .map(|suffix| match suffix {
                0 => stem.to_string(),
                suffix => format!("{stem}_{suffix}"),
            })
            .find(|name| !self.used.contains(name) && self.is_free(name, type_uuid))
            .expect("some suffix is free");
        let is_previous = |name: &str| {
            self.previous
                .iter()
                .any(|meta| meta.type_uuid == type_uuid && meta.name == name)
        };
        let name = if is_previous(&available) {
            available
        } else {
            let suffix = |name: &str| -> Option<usize> {
                let digits = name.strip_prefix(stem)?.strip_prefix('_')?;
                let suffix = digits.parse::<usize>().ok()?;
                (suffix > 0 && suffix.to_string() == digits).then_some(suffix)
            };
            self.previous
                .iter()
                .filter(|meta| {
                    meta.type_uuid == type_uuid
                        && !self.used.contains(&meta.name)
                        && !self.stems.contains(&meta.name)
                })
                .filter_map(|meta| suffix(&meta.name).map(|suffix| (suffix, &meta.name)))
                .min_by_key(|(suffix, _)| *suffix)
                .map_or(available, |(_, name)| name.clone())
        };
        self.used.insert(name.clone());
        name
    }

    /// Whether the registry would accept `name` for a sub-asset of this model of `type_uuid`.
    fn is_free(&self, name: &str, type_uuid: Uuid) -> bool {
        self.registry
            .asset_meta(&format!("{}/{name}", self.parent.name))
            .is_none_or(|meta| {
                meta.type_uuid == type_uuid
                    && meta.parent == Some(self.parent.id)
                    && meta.path.is_none()
            })
    }
}

/// Resolves the default material assigned to imported meshes.
fn default_material_id(registry: &AssetRegistry) -> Result<Uuid, AssetError> {
    registry.asset_id(DEFAULT_MATERIAL_NAME).ok_or_else(|| {
        AssetError::NotFound
            .with_type(Material::asset_name())
            .with_source(format!(
                "default material '{DEFAULT_MATERIAL_NAME}' not found"
            ))
    })
}

impl Prefab {
    /// The component showing `mesh_ref` with the material `material_id`: a skinned mesh driven
    /// by the bones under `root_id` when the mesh has bones, else a static mesh.
    fn mesh_component(
        mesh_ref: &AssetHandle<Mesh>,
        material_id: Uuid,
        root_id: Uuid,
    ) -> (Uuid, serde_json::Value) {
        if mesh_ref.read().bones.is_empty() {
            (
                ComponentMesh::type_uuid(),
                json!({
                    "material": material_id.to_string(),
                    "mesh": mesh_ref.id().to_string()
                }),
            )
        } else {
            (
                ComponentSkinnedMesh::type_uuid(),
                json!({
                    "material": material_id.to_string(),
                    "mesh": mesh_ref.id().to_string(),
                    "root_bone": root_id
                }),
            )
        }
    }

    /// Builds the scene data of an imported node tree and returns it with the root's id.
    /// `meshes` holds each imported mesh with the id of its material. Each object's id is
    /// seeded from its node's path, so nodes that share a name or have none stay distinct, and
    /// the same file always produces the same ids.
    fn scene_data(
        bones: &HashSet<String>,
        meshes: &[(AssetHandle<Mesh>, Uuid)],
        root: &ImportedNode,
    ) -> (SceneData, Uuid) {
        let root_id = utils::uuid_from_str(&root.name);
        let mut data = SceneData {
            roots: vec![root_id],
            ..Default::default()
        };
        Self::traverse(bones, meshes, root_id, root, &root.name, None, &mut data);
        (data, root_id)
    }

    fn traverse(
        bones: &HashSet<String>,
        meshes: &[(AssetHandle<Mesh>, Uuid)],
        root_id: Uuid,
        node: &ImportedNode,
        path: &str,
        mut parent: Option<Uuid>,
        data: &mut SceneData,
    ) {
        let matrix: Mat4 = node.transform;
        let id = utils::uuid_from_str(path);
        if let Some(parent_id) = parent {
            data.hierarchy.entry(parent_id).or_default().push(id);
        }
        parent = Some(id);
        let entry = data.components.entry(id).or_default();
        entry.insert(
            ComponentID::type_uuid(),
            json!({
                "id": id.to_string(),
                "name": node.name.clone()
            }),
        );
        entry.insert(
            ComponentTransform::type_uuid(),
            json!({
                "transform": Transform::from(matrix)
            }),
        );
        // The node's first mesh goes on its own object; each further mesh, such as another
        // material's part, goes on a child object at the node's origin.
        let node_meshes = node
            .meshes
            .iter()
            .filter_map(|&index| meshes.get(index))
            .collect::<Vec<_>>();
        if let Some((mesh_ref, material_id)) = node_meshes.first() {
            let (type_uuid, component) = Self::mesh_component(mesh_ref, *material_id, root_id);
            entry.insert(type_uuid, component);
        }
        for (part, (mesh_ref, material_id)) in node_meshes.iter().enumerate().skip(1) {
            let part_id = utils::uuid_from_str(&format!("{path}#{part}"));
            data.hierarchy.entry(id).or_default().push(part_id);
            let (type_uuid, component) = Self::mesh_component(mesh_ref, *material_id, root_id);
            data.components.insert(
                part_id,
                [
                    (
                        ComponentID::type_uuid(),
                        json!({
                            "id": part_id.to_string(),
                            "name": format!("{}_{part}", node.name)
                        }),
                    ),
                    (
                        ComponentTransform::type_uuid(),
                        json!({ "transform": Transform::default() }),
                    ),
                    (type_uuid, component),
                ]
                .into_iter()
                .collect(),
            );
        }
        let entry = data.components.entry(id).or_default();
        // Each skinned mesh keeps its own bone indices and inverse bind matrices, and finds its
        // bones by name.
        if bones.contains(&node.name) {
            entry.insert(
                ComponentBone::type_uuid(),
                json!({ "name": node.name.clone() }),
            );
        }
        for (index, child) in node.children.iter().enumerate() {
            if child.only_lods {
                continue;
            }
            let child_path = format!("{path}/{index}:{}", child.name);
            Self::traverse(bones, meshes, root_id, child, &child_path, parent, data);
        }
    }
}

#[cfg(test)]
mod tests;
