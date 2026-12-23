use crate::assets::material::Material;
use crate::assets::mesh::Mesh;
use crate::assets::skybox::Skybox;
use crate::assets::texture::Texture;
use crate::assets::AssetHandle;
use crate::assets::AssetId;
use crate::render::mesh_cache::{GpuMesh, MeshCache};
use crate::render::Shader;
use std::collections::HashMap;
use std::sync::RwLockReadGuard;

/// The assets one scene renderer draws in the current frame.
///
/// It is rebuilt every frame: [`Self::clear`] runs before the frame collects
/// its assets, so an asset no longer drawn, or deleted from the registry, is
/// no longer held.
#[derive(Default)]
pub(crate) struct AssetRenderState {
    pub meshes: HashMap<AssetId, AssetHandle<Mesh>>,
    pub materials: HashMap<AssetId, AssetHandle<Material>>,
    pub textures: HashMap<AssetId, AssetHandle<Texture>>,
    pub shaders: HashMap<AssetId, AssetHandle<Shader>>,
    pub skyboxes: HashMap<AssetId, AssetHandle<Skybox>>,
}

fn lock_read<T>(
    refs: &HashMap<AssetId, AssetHandle<T>>,
) -> HashMap<AssetId, RwLockReadGuard<'_, T>> {
    refs.iter().map(|(id, r)| (*id, r.read())).collect()
}

#[allow(unused)]
impl AssetRenderState {
    /// Forgets every asset of the previous frame.
    pub fn clear(&mut self) {
        self.meshes.clear();
        self.materials.clear();
        self.textures.clear();
        self.shaders.clear();
        self.skyboxes.clear();
    }

    /// Whether the state holds the asset `id` of any type.
    pub fn contains(&self, id: AssetId) -> bool {
        self.meshes.contains_key(&id)
            || self.materials.contains_key(&id)
            || self.textures.contains_key(&id)
            || self.shaders.contains_key(&id)
            || self.skyboxes.contains_key(&id)
    }

    /// Locks these assets, drawing their meshes from `meshes`.
    pub fn lock<'a>(&'a self, meshes: &'a MeshCache) -> LockedAssetRenderState<'a> {
        LockedAssetRenderState {
            meshes,
            materials: lock_read(&self.materials),
            textures: lock_read(&self.textures),
            shaders: lock_read(&self.shaders),
            skyboxes: lock_read(&self.skyboxes),
        }
    }
    /// Locks these assets together with `extra`, as one state: a view locks
    /// the draw collection's assets with its own sky's. An asset both hold
    /// is locked once. The meshes draw from `meshes`.
    pub fn lock_with<'a>(
        &'a self,
        extra: &'a AssetRenderState,
        meshes: &'a MeshCache,
    ) -> LockedAssetRenderState<'a> {
        fn lock_both<'a, T>(
            first: &'a HashMap<AssetId, AssetHandle<T>>,
            second: &'a HashMap<AssetId, AssetHandle<T>>,
        ) -> HashMap<AssetId, RwLockReadGuard<'a, T>> {
            let mut locked = lock_read(first);
            for (id, asset) in second {
                locked.entry(*id).or_insert_with(|| asset.read());
            }
            locked
        }
        LockedAssetRenderState {
            meshes,
            materials: lock_both(&self.materials, &extra.materials),
            textures: lock_both(&self.textures, &extra.textures),
            shaders: lock_both(&self.shaders, &extra.shaders),
            skyboxes: lock_both(&self.skyboxes, &extra.skyboxes),
        }
    }

    pub fn mesh(&self, id: AssetId) -> Option<&AssetHandle<Mesh>> {
        self.meshes.get(&id)
    }
    pub fn material(&self, id: AssetId) -> Option<&AssetHandle<Material>> {
        self.materials.get(&id)
    }
    pub fn shader(&self, id: AssetId) -> Option<&AssetHandle<Shader>> {
        self.shaders.get(&id)
    }
    pub fn texture(&self, id: AssetId) -> Option<&AssetHandle<Texture>> {
        self.textures.get(&id)
    }
    pub fn skybox(&self, id: AssetId) -> Option<&AssetHandle<Skybox>> {
        self.skyboxes.get(&id)
    }
}

pub(crate) struct LockedAssetRenderState<'a> {
    /// The GPU meshes the draws use.
    pub meshes: &'a MeshCache,
    pub materials: HashMap<AssetId, RwLockReadGuard<'a, Material>>,
    pub textures: HashMap<AssetId, RwLockReadGuard<'a, Texture>>,
    pub shaders: HashMap<AssetId, RwLockReadGuard<'a, Shader>>,
    pub skyboxes: HashMap<AssetId, RwLockReadGuard<'a, Skybox>>,
}

#[allow(unused)]
impl LockedAssetRenderState<'_> {
    pub fn mesh(&self, id: AssetId) -> Option<&GpuMesh> {
        self.meshes.get(id)
    }
    pub fn material(&self, id: AssetId) -> Option<&RwLockReadGuard<'_, Material>> {
        self.materials.get(&id)
    }
    pub fn texture(&self, id: AssetId) -> Option<&RwLockReadGuard<'_, Texture>> {
        self.textures.get(&id)
    }
    pub fn shader(&self, id: AssetId) -> Option<&RwLockReadGuard<'_, Shader>> {
        self.shaders.get(&id)
    }
    pub fn skybox(&self, id: AssetId) -> Option<&RwLockReadGuard<'_, Skybox>> {
        self.skyboxes.get(&id)
    }
}
