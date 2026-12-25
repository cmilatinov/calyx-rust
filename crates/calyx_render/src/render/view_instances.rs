use crate::assets::mesh::{BoneTransform, Instance, MeshInstancesHeader};
use crate::assets::AssetId;
use crate::render::buffer::ResizableBuffer;
use crate::render::CachedBindGroup;
use egui_wgpu::wgpu;
use std::collections::HashMap;

/// One view's instance lists, by mesh, with the instance and bone storage
/// buffers each mesh draws from and the bind group over them.
///
/// The view batches the draws into these lists every frame, so two views
/// that draw the same mesh keep their own instances. A mesh's buffers are
/// kept from frame to frame while the view draws it, and dropped after a
/// frame that drew none of its instances.
pub(crate) struct ViewInstances {
    layout: wgpu::BindGroupLayout,
    meshes: HashMap<AssetId, MeshInstances>,
}

/// The instances a view draws of one mesh.
struct MeshInstances {
    instances: Vec<Instance>,
    /// A [`MeshInstancesHeader`] followed by `instances`.
    instance_buffer: ResizableBuffer,
    /// The number of bone transforms, padded to 16 bytes, followed by them.
    bone_buffer: ResizableBuffer,
    bind_group: CachedBindGroup<(wgpu::Buffer, wgpu::Buffer)>,
    /// What the buffers hold, so a frame that draws the same instances
    /// writes nothing.
    uploaded: Option<Uploaded>,
}

/// The contents of a mesh's instance and bone buffers, as last written.
struct Uploaded {
    /// The `(instance, bone)` buffer generations written to; a reallocated
    /// buffer holds nothing.
    generations: (u64, u64),
    num_bones: u32,
    instances: Vec<Instance>,
    bone_transforms: Vec<BoneTransform>,
}

impl ViewInstances {
    pub fn new(device: &wgpu::Device) -> Self {
        let storage = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("instance_bind_group_layout"),
            entries: &[storage(0), storage(1)],
        });
        Self {
            layout,
            meshes: Default::default(),
        }
    }

    /// Empties every instance list for the frame's batching, first dropping
    /// the meshes the previous frame drew nothing of.
    pub fn begin_frame(&mut self) {
        self.meshes.retain(|_, mesh| !mesh.instances.is_empty());
        for mesh in self.meshes.values_mut() {
            mesh.instances.clear();
        }
    }

    /// Appends `instance` to `mesh_id`'s list and returns its index there.
    pub fn push(&mut self, mesh_id: AssetId, instance: Instance) -> u32 {
        let instances = &mut self
            .meshes
            .entry(mesh_id)
            .or_insert_with(MeshInstances::new)
            .instances;
        instances.push(instance);
        instances.len() as u32 - 1
    }

    /// The ids of the meshes this frame draws instances of.
    pub fn mesh_ids(&self) -> impl Iterator<Item = AssetId> + '_ {
        self.meshes
            .iter()
            .filter(|(_, mesh)| !mesh.instances.is_empty())
            .map(|(id, _)| *id)
    }

    /// Writes `mesh_id`'s instances and `bone_transforms`, its skinned
    /// instances' bone palettes, into its buffers, unless they hold them
    /// already, and keeps the bind group over them.
    pub fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        mesh_id: AssetId,
        num_bones: u32,
        bone_transforms: &[BoneTransform],
    ) {
        let Some(mesh) = self.meshes.get_mut(&mesh_id) else {
            return;
        };
        mesh.upload(device, queue, num_bones, bone_transforms);
        let instance_buffer = mesh.instance_buffer.get_wgpu_buffer().clone();
        let bone_buffer = mesh.bone_buffer.get_wgpu_buffer().clone();
        let layout = &self.layout;
        mesh.bind_group
            .get_or_create((instance_buffer.clone(), bone_buffer.clone()), || {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("instance_bind_group"),
                    layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: instance_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: bone_buffer.as_entire_binding(),
                        },
                    ],
                })
            });
    }

    /// The bind group over `mesh_id`'s instance and bone buffers, built by
    /// the last [`Self::upload`]. Draws index its instances with ranges over
    /// the whole list.
    pub fn bind_group(&self, mesh_id: AssetId) -> Option<&wgpu::BindGroup> {
        self.meshes.get(&mesh_id)?.bind_group.get()
    }

    /// The number of instances of `mesh_id` this frame draws.
    #[cfg(test)]
    pub fn count(&self, mesh_id: AssetId) -> usize {
        self.meshes
            .get(&mesh_id)
            .map_or(0, |mesh| mesh.instances.len())
    }
}

impl MeshInstances {
    fn new() -> Self {
        let usage = wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::STORAGE;
        Self {
            instances: Vec::new(),
            instance_buffer: ResizableBuffer::new(usage),
            bone_buffer: ResizableBuffer::new(usage),
            bind_group: Default::default(),
            uploaded: None,
        }
    }

    fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        num_bones: u32,
        bone_transforms: &[BoneTransform],
    ) {
        // Sized up front so the header written first survives a growth, and
        // for at least one element: a binding must hold its header and one
        // element of its runtime-sized array.
        let header_size = std::mem::size_of::<MeshInstancesHeader>() as u64;
        self.instance_buffer.resize(
            device,
            header_size + (self.instances.len().max(1) * std::mem::size_of::<Instance>()) as u64,
        );
        self.bone_buffer.resize(
            device,
            16 + (bone_transforms.len().max(1) * std::mem::size_of::<BoneTransform>()) as u64,
        );
        let generations = (
            self.instance_buffer.generation(),
            self.bone_buffer.generation(),
        );
        let unchanged = self.uploaded.as_ref().is_some_and(|uploaded| {
            uploaded.generations == generations
                && uploaded.num_bones == num_bones
                && bytemuck::cast_slice::<_, u8>(&uploaded.instances)
                    == bytemuck::cast_slice::<_, u8>(&self.instances)
                && bytemuck::cast_slice::<_, u8>(&uploaded.bone_transforms)
                    == bytemuck::cast_slice::<_, u8>(bone_transforms)
        });
        if unchanged {
            return;
        }
        let header = MeshInstancesHeader {
            num_bones,
            _padding: Default::default(),
        };
        self.instance_buffer
            .write_buffer(device, queue, &[header], None);
        self.instance_buffer
            .write_buffer(device, queue, &self.instances, Some(header_size));
        self.bone_buffer
            .write_buffer(device, queue, &[bone_transforms.len() as u32], None);
        self.bone_buffer
            .write_buffer(device, queue, bone_transforms, Some(16));
        self.uploaded = Some(Uploaded {
            generations,
            num_bones,
            instances: self.instances.clone(),
            bone_transforms: bone_transforms.to_vec(),
        });
    }
}

#[cfg(test)]
mod tests;
