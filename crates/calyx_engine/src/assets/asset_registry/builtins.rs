//! Built-in assets: the default textures and meshes every project gets from
//! the shared `assets` root, the fallback textures, material colour textures
//! and default scene the registry creates in memory, and the gizmo meshes.

use std::collections::HashMap;

use eframe::wgpu;
use nalgebra_glm::vec3;

use super::AssetRegistry;
use crate::assets::material::MaterialTexture;
use crate::assets::mesh::Mesh;
use crate::assets::texture::Texture;
use crate::assets::AssetHandle;
use crate::component::ComponentMesh;
use crate::scene::Scene;
use crate::utils;

pub(super) type ColorTextureCache = HashMap<[u8; 4], AssetHandle<Texture>>;

impl AssetRegistry {
    pub(crate) const BLACK_TEXTURE_2D: &'static str = "black_texture_2d";
    pub(crate) const BLACK_TEXTURE_CUBE: &'static str = "black_texture_cube";
    const DEFAULT_SCENE: &'static str = "default_scene";
    const MISSING_TEXTURE: &'static str = "textures/missing";
    const WHITE_TEXTURE: &'static str = "textures/white";
    const CUBE_MESH: &'static str = "meshes/cube";
    const SPHERE_MESH: &'static str = "meshes/sphere";
    const CYLINDER_MESH: &'static str = "meshes/cylinder";
    pub(crate) const DEFAULT_MATERIAL: &'static str = "materials/default";

    /// Returns the built-in "missing texture" asset when available.
    pub fn missing_texture(&self) -> Option<AssetHandle<Texture>> {
        self.load::<Texture>(Self::MISSING_TEXTURE).ok()
    }

    /// Returns the built-in white texture asset when available.
    pub fn white_texture(&self) -> Option<AssetHandle<Texture>> {
        self.load::<Texture>(Self::WHITE_TEXTURE).ok()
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

    /// Returns or creates a 2D black fallback texture.
    pub fn black_texture_2d(&self) -> Option<AssetHandle<Texture>> {
        self.load_or_create(Self::BLACK_TEXTURE_2D, || {
            Texture::new(
                self.render_context.clone(),
                &wgpu::TextureDescriptor {
                    label: Some(Self::BLACK_TEXTURE_2D),
                    size: wgpu::Extent3d {
                        width: 16,
                        height: 16,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                None,
                None,
                false,
            )
        })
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
                false,
            )
        })
    }

    /// Returns the built-in cube mesh.
    pub fn cube(&self) -> Option<AssetHandle<Mesh>> {
        self.load::<Mesh>(Self::CUBE_MESH).ok()
    }

    /// Returns the built-in sphere mesh.
    pub fn sphere(&self) -> Option<AssetHandle<Mesh>> {
        self.load::<Mesh>(Self::SPHERE_MESH).ok()
    }

    /// Returns the built-in cylinder mesh.
    pub fn cylinder(&self) -> Option<AssetHandle<Mesh>> {
        self.load::<Mesh>(Self::CYLINDER_MESH).ok()
    }

    /// Builds a wireframe circle mesh used by gizmo rendering.
    pub fn wire_circle(&self) -> Mesh {
        const RESOLUTION: usize = 72;
        let mut circle = Mesh::new(&self.render_context);
        circle.vertices.resize(RESOLUTION + 1, vec3(0.0, 0.0, 0.0));
        circle.normals.resize(RESOLUTION + 1, vec3(0.0, 0.0, 0.0));
        for i in 0..RESOLUTION {
            let angle = (i as f32) * 360.0 / (RESOLUTION as f32);
            let vertex = vec3(angle.to_radians().cos(), angle.to_radians().sin(), 0.0);
            circle.vertices[i] = vertex;
            circle.normals[i] = vertex;
        }
        circle.vertices[RESOLUTION] = circle.vertices[0];
        circle.normals[RESOLUTION] = circle.normals[0];
        circle.mark_dirty();
        circle
    }

    /// Builds a wireframe cube mesh used by gizmo rendering.
    pub fn wire_cube(&self) -> Mesh {
        let mut cube = Mesh {
            indices: vec![
                0, 1, 1, 2, 2, 3, 3, 0, 4, 5, 5, 6, 6, 7, 7, 4, 0, 4, 1, 5, 2, 6, 3, 7,
            ],
            vertices: vec![
                vec3(-0.5, -0.5, -0.5),
                vec3(-0.5, 0.5, -0.5),
                vec3(0.5, 0.5, -0.5),
                vec3(0.5, -0.5, -0.5),
                vec3(-0.5, -0.5, 0.5),
                vec3(-0.5, 0.5, 0.5),
                vec3(0.5, 0.5, 0.5),
                vec3(0.5, -0.5, 0.5),
            ],
            normals: vec![
                vec3(0.0, 0.0, 0.0),
                vec3(0.0, 0.0, 0.0),
                vec3(0.0, 0.0, 0.0),
                vec3(0.0, 0.0, 0.0),
                vec3(0.0, 0.0, 0.0),
                vec3(0.0, 0.0, 0.0),
                vec3(0.0, 0.0, 0.0),
                vec3(0.0, 0.0, 0.0),
            ],
            ..Mesh::new(&self.render_context)
        };
        cube.mark_dirty();
        cube
    }

    /// Creates a new empty scene bound to this registry's type contexts.
    pub fn new_empty_scene(&self) -> Scene {
        self.registry_context().scene()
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
