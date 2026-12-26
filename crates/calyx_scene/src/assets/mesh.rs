use std::collections::HashMap;
use std::path::Path;

use egui_wgpu::wgpu;
use nalgebra_glm::{vec4, IVec4, Mat4, Vec2, Vec3, Vec4};

use super::LoadedAsset;
use crate as calyx_engine;
use crate::assets::error::AssetError;
use crate::assets::import::{self, ImportedMesh};
use crate::assets::Asset;
use crate::registries::Registries;
use crate::render::buffer::BufferLayout;
use crate::utils::TypeUuid;

const CX_MESH_NUM_UV_CHANNELS: usize = 4;

/// Packed GPU vertex layout used by mesh rendering.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
    uv0: [f32; 2],
    uv1: [f32; 2],
    uv2: [f32; 2],
    uv3: [f32; 2],
    bone_indices: [i32; 4],
    bone_weights: [f32; 4],
    tangent: [f32; 4],
}

impl Vertex {
    const ATTRIBUTES: [wgpu::VertexAttribute; 9] = wgpu::vertex_attr_array![
        0 => Float32x3,
        1 => Float32x3,
        2 => Float32x2,
        3 => Float32x2,
        4 => Float32x2,
        5 => Float32x2,
        6 => Sint32x4,
        7 => Float32x4,
        8 => Float32x4
    ];
}

impl BufferLayout for Vertex {
    const ATTRIBS: &'static [wgpu::VertexAttribute] = &Vertex::ATTRIBUTES;
}

/// Header of the mesh instance storage buffer, followed by its instances.
#[repr(C)]
#[derive(Default, Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MeshInstancesHeader {
    /// Number of bones stored in the bone buffer.
    pub num_bones: u32,
    /// Padding to the 16-byte alignment of the instance array.
    pub _padding: [u32; 3],
}

/// Per-instance mesh draw data.
#[repr(C)]
#[derive(Default, Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Instance {
    /// Starting index into the shared bone transform buffer.
    pub bone_transform_index: i32,
    /// Editor/runtime object id associated with this draw instance.
    pub object_id: u32,
    /// Padding for alignment.
    pub _padding: [u32; 2],
    /// Model transform matrix.
    pub transform: [[f32; 4]; 4],
}

/// Skinning transform uploaded for one bone.
#[repr(C)]
#[derive(Default, Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct BoneTransform {
    /// Final bone matrix used by the skinning shader.
    pub transform: [[f32; 4]; 4],
}

/// Skeleton metadata for one mesh bone.
#[derive(Debug)]
pub struct BoneInfo {
    /// Bone index in the mesh skeleton.
    pub index: usize,
    /// Inverse bind pose matrix.
    pub inverse_bind_transform: Mat4,
}

/// The simpler levels of a mesh, which a view draws in its place when the object is small on
/// screen.
pub struct MeshLods {
    /// The levels after the mesh itself, from the most detailed to the least, in its space and
    /// drawn with its material. A level without geometry draws nothing.
    pub levels: Vec<Mesh>,
    /// Center of the sphere the object's size on screen is measured by, in the mesh's space. The
    /// meshes of one object, one per material, share the sphere, so they change level together.
    pub center: Vec3,
    /// Radius of that sphere.
    pub radius: f32,
}

/// Mesh asset holding CPU geometry and skinning only. Its vertex and index
/// buffers live in the renderer's `MeshCache`.
#[derive(TypeUuid)]
#[uuid = "792d264b-de6f-4431-b59f-76f18fdb3bfe"]
pub struct Mesh {
    /// Triangle index buffer.
    pub indices: Vec<u32>,
    /// Vertex positions.
    pub vertices: Vec<Vec3>,
    /// Vertex normals.
    pub normals: Vec<Vec3>,
    /// Vertex tangents for normal mapping: `xyz` along increasing U, `w` the handedness of the
    /// bitangent `cross(normal, tangent.xyz) * w`, which points up the image. Imported meshes
    /// carry the file's or generated ones; a vertex without one gets [`Mesh::DEFAULT_TANGENT`].
    pub tangents: Vec<Vec4>,
    /// Up to four UV channels.
    pub uvs: [Vec<Vec2>; CX_MESH_NUM_UV_CHANNELS],
    /// Bone indices per vertex.
    pub bone_indices: Vec<IVec4>,
    /// Bone weights per vertex.
    pub bone_weights: Vec<Vec4>,
    /// Bone metadata keyed by bone name.
    pub bones: HashMap<String, BoneInfo>,
    /// The mesh's simpler levels, or `None` for a mesh with one level. The arrays above hold the
    /// most detailed level, which is all that anything but the scene renderer reads.
    pub lods: Option<MeshLods>,
}

impl Mesh {
    /// Maximum number of bones expected by the skinning path.
    pub const MAX_BONES: usize = 100;
    /// Tangent given to a vertex that has none.
    pub const DEFAULT_TANGENT: Vec4 = Vec4::new(1.0, 0.0, 0.0, 1.0);
    // const ATTRIBUTE_VERTEX: u32 = 0;
    // const ATTRIBUTE_NORMAL: u32 = 1;
    // const ATTRIBUTE_UV0: u32 = 2;
    // const ATTRIBUTE_UV1: u32 = 3;
    // const ATTRIBUTE_UV2: u32 = 4;
    // const ATTRIBUTE_UV3: u32 = 5;
    // const ATTRIBUTE_BONE_INDICES: u32 = 6;
    // const ATTRIBUTE_BONE_WEIGHTS: u32 = 7;
    // const ATTRIBUTE_MODEL0: u32 = 6;
    // const ATTRIBUTE_MODEL1: u32 = 7;
    // const ATTRIBUTE_MODEL2: u32 = 8;
    // const ATTRIBUTE_MODEL3: u32 = 9;
}

impl Mesh {
    /// Creates an empty mesh.
    pub fn new() -> Self {
        Self {
            indices: Default::default(),
            vertices: Default::default(),
            normals: Default::default(),
            tangents: Default::default(),
            uvs: [
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
            ],
            bone_indices: Default::default(),
            bone_weights: Default::default(),
            bones: Default::default(),
            lods: None,
        }
    }
}

impl Default for Mesh {
    fn default() -> Self {
        Self::new()
    }
}

impl Asset for Mesh {
    fn asset_name() -> &'static str
    where
        Self: Sized,
    {
        "Mesh"
    }

    fn file_extensions() -> &'static [&'static str] {
        &["obj"]
    }

    fn from_file(game: &Registries, path: &Path) -> Result<LoadedAsset<Self>, AssetError> {
        let scene = import::import(game.assets().source().as_ref(), path)
            .map_err(|err| err.with_type(Self::asset_name()))?;

        // A mesh asset holds the whole file: every object and material part is merged into one.
        let mesh = ImportedMesh::merge(scene.meshes).ok_or(
            AssetError::NotFound
                .with_path(path)
                .with_type(Self::asset_name()),
        )?;
        log::info!(
            "Loaded mesh {} ({} vertices, {} faces, {} bones)",
            path.display(),
            mesh.positions.len(),
            mesh.indices.len() / 3,
            mesh.bones.len()
        );
        Ok(LoadedAsset::new(Mesh::from_imported(&mesh)))
    }
}

impl Mesh {
    fn insert_bone_weight(
        bone_index: i32,
        weight: f32,
        bone_ids: &mut [i32],
        bone_weights: &mut [f32],
    ) {
        if let Some(index) = bone_weights
            .iter()
            .enumerate()
            .find(|(i, w)| bone_ids[*i] == -1 || **w < weight)
            .map(|(i, _)| i)
        {
            if bone_ids[index] != -1 {
                bone_ids[index..].rotate_right(1);
                bone_weights[index..].rotate_right(1);
            }
            bone_ids[index] = bone_index;
            bone_weights[index] = weight;
        }
    }

    /// Keeps the four heaviest bone influences of each vertex, normalised to sum to one.
    /// `bones` yields each bone's `(vertex, weight)` influences, in bone index order.
    fn bind_bone_weights(
        vertex_count: usize,
        bones: impl IntoIterator<Item = impl IntoIterator<Item = (u32, f32)>>,
    ) -> (Vec<IVec4>, Vec<Vec4>) {
        let mut bone_indices = vec![vec4::<i32>(-1, -1, -1, -1); vertex_count];
        let mut bone_weights = vec![vec4(0.0, 0.0, 0.0, 0.0); vertex_count];
        for (bone_index, weights) in bones.into_iter().enumerate() {
            for (vertex, weight) in weights {
                Self::insert_bone_weight(
                    bone_index as i32,
                    weight,
                    bone_indices[vertex as usize].as_mut_slice(),
                    bone_weights[vertex as usize].as_mut_slice(),
                );
            }
        }
        for (indices, weights) in bone_indices.iter().zip(bone_weights.iter_mut()) {
            let sum: f32 = indices
                .iter()
                .zip(weights.iter())
                .filter(|(index, _)| **index >= 0)
                .map(|(_, weight)| *weight)
                .sum();
            if sum > 0.00001 {
                *weights /= sum;
            }
        }
        (bone_indices, bone_weights)
    }

    /// Builds a mesh asset from an imported mesh.
    pub(crate) fn from_imported(mesh: &ImportedMesh) -> Self {
        let indices = mesh.indices.clone();
        let vertices = mesh.positions.clone();
        let normals = mesh.normals.clone();
        let tangents = mesh.tangents.clone();
        let mut uvs: [Vec<Vec2>; CX_MESH_NUM_UV_CHANNELS] =
            std::array::from_fn(|_| vec![Vec2::zeros(); mesh.positions.len()]);
        for (channel, imported) in uvs.iter_mut().zip(&mesh.uvs) {
            channel.clone_from(imported);
        }

        let bones = mesh
            .bones
            .iter()
            .enumerate()
            .map(|(bone_index, bone)| {
                (
                    bone.name.clone(),
                    BoneInfo {
                        index: bone_index,
                        inverse_bind_transform: bone.inverse_bind_transform,
                    },
                )
            })
            .collect();
        let (bone_indices, bone_weights) = Self::bind_bone_weights(
            mesh.positions.len(),
            mesh.bones.iter().map(|bone| bone.weights.iter().copied()),
        );

        Self {
            indices,
            vertices,
            normals,
            tangents,
            uvs,
            bones,
            bone_indices,
            bone_weights,
            lods: None,
        }
    }
}

impl Mesh {
    /// Clears all CPU-side geometry arrays.
    pub fn clear(&mut self) {
        self.indices.clear();
        self.vertices.clear();
        self.normals.clear();
        self.tangents.clear();
        for uv in &mut self.uvs {
            uv.clear();
        }
    }

    /// The vertex attributes interleaved as a vertex buffer holds them. A
    /// vertex missing an attribute gets zero, [`Self::DEFAULT_TANGENT`] or no
    /// bones.
    #[doc(hidden)]
    pub fn interleaved_vertices(&self) -> Vec<Vertex> {
        fn get<T: Copy>(values: &[T], index: usize, default: T) -> T {
            values.get(index).copied().unwrap_or(default)
        }
        let no_bones = IVec4::new(-1, -1, -1, -1);
        (0..self.vertices.len())
            .map(|i| Vertex {
                position: self.vertices[i].into(),
                normal: get(&self.normals, i, Vec3::zeros()).into(),
                uv0: get(&self.uvs[0], i, Vec2::zeros()).into(),
                uv1: get(&self.uvs[1], i, Vec2::zeros()).into(),
                uv2: get(&self.uvs[2], i, Vec2::zeros()).into(),
                uv3: get(&self.uvs[3], i, Vec2::zeros()).into(),
                bone_indices: get(&self.bone_indices, i, no_bones).into(),
                bone_weights: get(&self.bone_weights, i, Vec4::zeros()).into(),
                tangent: get(&self.tangents, i, Self::DEFAULT_TANGENT).into(),
            })
            .collect()
    }
}

/// Identifies the geometry a mesh holds by its vertex and index arrays. A
/// reload writes new geometry into the same mesh, in arrays allocated while
/// the old ones were still held, so the reloaded mesh's signature differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[doc(hidden)]
pub struct GeometrySignature {
    vertices: (usize, usize),
    indices: (usize, usize),
}

impl GeometrySignature {
    pub fn of(mesh: &Mesh) -> Self {
        Self {
            vertices: (mesh.vertices.as_ptr() as usize, mesh.vertices.len()),
            indices: (mesh.indices.as_ptr() as usize, mesh.indices.len()),
        }
    }
}

#[cfg(test)]
mod tests;
