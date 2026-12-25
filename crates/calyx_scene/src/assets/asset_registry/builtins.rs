//! Built-in assets: the default textures and meshes every project gets from
//! the shared `assets` root, and the fallback textures, material colour
//! textures and default scene the registry creates in memory.

use std::collections::HashMap;

use eframe::wgpu;

use super::AssetRegistry;
use crate::assets::error::AssetError;
use crate::assets::material::MaterialTexture;
use crate::assets::mesh::Mesh;
use crate::assets::texture::Texture;
use crate::assets::AssetHandle;
use crate::component::ComponentMesh;
use crate::input::PROJECT_ACTION_MAP_NAME;
use crate::scene::Scene;
use crate::utils;

pub(super) type ColorTextureCache = HashMap<[u8; 4], AssetHandle<Texture>>;

/// Every asset that engine code loads by name, which a package always holds. A
/// name that ends in `/` is a folder: all shaders together are small, and
/// project shaders include them. A test fails when engine code names an engine
/// asset that is not here.
pub(super) const LOADED_BY_ENGINE: &[&str] = &[
    "engine/shaders/",
    AssetRegistry::MISSING_TEXTURE,
    AssetRegistry::WHITE_TEXTURE,
    AssetRegistry::CUBE_MESH,
    AssetRegistry::SPHERE_MESH,
    AssetRegistry::CYLINDER_MESH,
    AssetRegistry::DEFAULT_MATERIAL,
    PROJECT_ACTION_MAP_NAME,
];

impl AssetRegistry {
    #[doc(hidden)]
    pub const BLACK_TEXTURE_CUBE: &'static str = "black_texture_cube";
    const DEFAULT_SCENE: &'static str = "default_scene";
    const MISSING_TEXTURE: &'static str = "engine/textures/missing";
    #[doc(hidden)]
    pub const WHITE_TEXTURE: &'static str = "engine/textures/white";
    #[doc(hidden)]
    pub const CUBE_MESH: &'static str = "engine/meshes/cube";
    const SPHERE_MESH: &'static str = "engine/meshes/sphere";
    const CYLINDER_MESH: &'static str = "engine/meshes/cylinder";
    pub(crate) const DEFAULT_MATERIAL: &'static str = "engine/materials/default";

    /// Returns the built-in "missing texture" asset, or why it did not load.
    pub fn missing_texture(&self) -> Result<AssetHandle<Texture>, AssetError> {
        self.load::<Texture>(Self::MISSING_TEXTURE)
    }

    /// Returns the built-in white texture asset, or why it did not load.
    pub fn white_texture(&self) -> Result<AssetHandle<Texture>, AssetError> {
        self.load::<Texture>(Self::WHITE_TEXTURE)
    }

    /// Returns or creates an in-memory 1x1 texture for a material color.
    pub fn color_texture_2d(&self, color: [f32; 4]) -> AssetHandle<Texture> {
        let rgba = MaterialTexture::color_key(color);
        if let Some(texture) = self.color_texture_cache.read().unwrap().get(&rgba) {
            return texture.clone();
        }

        let name = format!(
            "material_color_texture_{:02x}{:02x}{:02x}{:02x}",
            rgba[0], rgba[1], rgba[2], rgba[3]
        );
        let texture = AssetHandle::from_id_value(
            utils::uuid_from_str(name.as_str()),
            Texture::solid_color_2d(self.render_context.clone(), name.as_str(), rgba),
        );
        let mut cache = self.color_texture_cache.write().unwrap();
        if let Some(texture) = cache.get(&rgba) {
            return texture.clone();
        }
        cache.insert(rgba, texture.clone());
        texture
    }

    /// Returns the 2D transparent black fallback texture, the material colour
    /// texture for `[0, 0, 0, 0]`.
    pub fn black_texture_2d(&self) -> AssetHandle<Texture> {
        self.color_texture_2d([0.0; 4])
    }

    /// Returns or creates a cubemap black fallback texture.
    pub fn black_texture_cube(&self) -> Option<AssetHandle<Texture>> {
        self.load_or_create(Self::BLACK_TEXTURE_CUBE, || {
            Texture::new(
                self.render_context.clone(),
                &wgpu::TextureDescriptor {
                    label: Some(Self::BLACK_TEXTURE_CUBE),
                    size: wgpu::Extent3d {
                        width: 16,
                        height: 16,
                        depth_or_array_layers: 6,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                None,
                Some(wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::Cube),
                    ..Default::default()
                }),
            )
        })
    }

    /// Returns the built-in cube mesh, or why it did not load.
    pub fn cube(&self) -> Result<AssetHandle<Mesh>, AssetError> {
        self.load::<Mesh>(Self::CUBE_MESH)
    }

    /// Returns the built-in sphere mesh, or why it did not load.
    pub fn sphere(&self) -> Result<AssetHandle<Mesh>, AssetError> {
        self.load::<Mesh>(Self::SPHERE_MESH)
    }

    /// Returns the built-in cylinder mesh, or why it did not load.
    pub fn cylinder(&self) -> Result<AssetHandle<Mesh>, AssetError> {
        self.load::<Mesh>(Self::CYLINDER_MESH)
    }

    /// Creates a new empty scene bound to this registry's type contexts.
    pub fn new_empty_scene(&self) -> Scene {
        self.registries().scene()
    }

    /// Returns or creates the default scene asset.
    pub fn default_scene(&self) -> Option<AssetHandle<Scene>> {
        self.load_or_create(Self::DEFAULT_SCENE, || {
            let mut scene = self.new_empty_scene();
            let game_object = scene.create(None, None);
            scene.add_component(
                game_object,
                ComponentMesh {
                    mesh: self.load(Self::CUBE_MESH).ok().into(),
                    material: self.load(Self::DEFAULT_MATERIAL).ok().into(),
                    ..Default::default()
                },
            );
            scene
        })
    }
}
