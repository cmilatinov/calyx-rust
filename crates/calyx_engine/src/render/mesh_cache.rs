//! The GPU vertex and index buffers meshes draw from. The [`Mesh`] asset
//! holds CPU geometry only: a draw collection's [`MeshCache`] keeps the
//! buffers of the asset meshes it draws, and the meshes the renderer builds
//! itself (static batches, water, terrain, the sky cube and the gizmos)
//! hold a [`GpuMesh`] of their own.

use std::collections::HashMap;
use std::ops::Range;

use egui_wgpu::wgpu;
use egui_wgpu::wgpu::util::DeviceExt;
use uuid::Uuid;

use crate::assets::mesh::{Mesh, Vertex};
use crate::assets::{AssetHandle, AssetId};
use crate::render::buffer::wgpu_buffer_init_desc;

/// A mesh's vertex and index buffers on the GPU. A clone shares the buffers.
#[derive(Clone)]
pub(crate) struct GpuMesh {
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    vertex_count: u32,
    index_count: u32,
}

impl GpuMesh {
    /// Uploads `mesh`'s geometry, its vertices interleaved by
    /// [`Mesh::interleaved_vertices`].
    pub fn new(device: &wgpu::Device, mesh: &Mesh) -> Self {
        Self::from_vertices(device, &mesh.interleaved_vertices(), &mesh.indices)
    }

    /// Uploads interleaved `vertices` and `indices`.
    pub fn from_vertices(device: &wgpu::Device, vertices: &[Vertex], indices: &[u32]) -> Self {
        Self {
            vertex_buffer: device
                .create_buffer_init(&wgpu_buffer_init_desc(wgpu::BufferUsages::VERTEX, vertices)),
            index_buffer: device
                .create_buffer_init(&wgpu_buffer_init_desc(wgpu::BufferUsages::INDEX, indices)),
            vertex_count: vertices.len() as u32,
            index_count: indices.len() as u32,
        }
    }

    /// How many vertices the vertex buffer holds.
    pub fn vertex_count(&self) -> u32 {
        self.vertex_count
    }

    /// How many indices the index buffer holds.
    pub fn index_count(&self) -> u32 {
        self.index_count
    }

    /// Binds the vertex buffer to slot 0, and the index buffer when the mesh
    /// has indices.
    pub fn bind(&self, render_pass: &mut wgpu::RenderPass<'_>) {
        if self.index_count > 0 {
            render_pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        }
        render_pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
    }

    /// Draws every index of the mesh, once bound, for `instances`.
    pub fn draw_instanced(&self, render_pass: &mut wgpu::RenderPass<'_>, instances: Range<u32>) {
        render_pass.draw_indexed(0..self.index_count, 0, instances);
    }
}

/// A mesh the renderer built itself, such as a static batch, a water or a
/// terrain, with the id the draw list knows it by.
#[derive(Clone)]
pub(crate) struct BuiltMesh {
    pub id: AssetId,
    pub gpu: GpuMesh,
}

impl BuiltMesh {
    /// Uploads `mesh` under a new id: the draw list batches and looks meshes
    /// up by id, so each built mesh gets its own.
    pub fn new(device: &wgpu::Device, mesh: &Mesh) -> Self {
        Self {
            id: Uuid::new_v4(),
            gpu: GpuMesh::new(device, mesh),
        }
    }
}

/// Identifies the geometry a mesh holds by its vertex and index arrays. A
/// reload writes new geometry into the same mesh, in arrays allocated while
/// the old ones were still held, so the reloaded mesh's signature differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GeometrySignature {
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

/// The asset mesh a cached mesh's buffers were built from. Holding the
/// handle keeps its address, and its geometry's, from being reused while the
/// buffers are cached.
struct MeshSource {
    mesh: AssetHandle<Mesh>,
    geometry: GeometrySignature,
}

struct CachedMesh {
    gpu: GpuMesh,
    /// `None` for a mesh the renderer built.
    source: Option<MeshSource>,
    seen: bool,
}

/// The GPU meshes a draw collection draws in a frame, by mesh id. An asset
/// mesh's buffers are built on its first draw and again when its vertex or
/// index arrays are replaced, as a hot reload does; a mesh the renderer built
/// comes with its own. A mesh not drawn in a frame is dropped at its end.
#[derive(Default)]
pub(crate) struct MeshCache {
    meshes: HashMap<AssetId, CachedMesh>,
}

impl MeshCache {
    /// Starts a frame, after which [`Self::end_frame`] drops every mesh not
    /// added again.
    pub fn begin_frame(&mut self) {
        for mesh in self.meshes.values_mut() {
            mesh.seen = false;
        }
    }

    /// Adds the asset mesh `mesh` for this frame, building its buffers when
    /// it has none, or its handle or geometry changed since they were built.
    pub fn add_asset(&mut self, device: &wgpu::Device, mesh: &AssetHandle<Mesh>) {
        let geometry = GeometrySignature::of(&mesh.read());
        let current = self.meshes.get_mut(&mesh.id()).filter(|cached| {
            cached.source.as_ref().is_some_and(|source| {
                source.mesh.ptr_id() == mesh.ptr_id() && source.geometry == geometry
            })
        });
        if let Some(cached) = current {
            cached.seen = true;
            return;
        }
        self.meshes.insert(
            mesh.id(),
            CachedMesh {
                gpu: GpuMesh::new(device, &mesh.read()),
                source: Some(MeshSource {
                    mesh: mesh.clone(),
                    geometry,
                }),
                seen: true,
            },
        );
    }

    /// Adds `mesh`, which the renderer built, for this frame.
    pub fn add_built(&mut self, mesh: &BuiltMesh) {
        let cached = self.meshes.entry(mesh.id).or_insert_with(|| CachedMesh {
            gpu: mesh.gpu.clone(),
            source: None,
            seen: true,
        });
        cached.seen = true;
    }

    /// Drops every mesh not added since [`Self::begin_frame`].
    pub fn end_frame(&mut self) {
        self.meshes.retain(|_, mesh| mesh.seen);
    }

    /// Drops every mesh.
    pub fn clear(&mut self) {
        self.meshes.clear();
    }

    /// The buffers of the mesh `id`, when it was added this frame.
    pub fn get(&self, id: AssetId) -> Option<&GpuMesh> {
        self.meshes.get(&id).map(|cached| &cached.gpu)
    }
}

#[cfg(test)]
mod tests;
