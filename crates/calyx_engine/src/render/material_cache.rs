use crate::assets::material::{BindingType, Material};
use crate::assets::texture::Texture;
use crate::assets::{AssetAccess, AssetHandle, AssetId};
use crate::registries::Registries;
use crate::render::{CachedBindGroup, LockedAssetRenderState};
use egui_wgpu::wgpu;
use std::collections::HashMap;

/// Each material's bind groups, by material, then by group index.
pub(crate) type MaterialBindGroups = HashMap<AssetId, HashMap<u32, wgpu::BindGroup>>;

/// A view's GPU state for the materials it draws: each material's uniform
/// buffers and bind groups, by material id. The [`Material`] asset holds the
/// values; the cache writes them into its buffers when they change.
///
/// A material's buffers are made again when its shader's layout changes,
/// and a bind group is built again when what it binds does: a buffer, a
/// texture view or sampler, or the shader's group layout. A material the
/// frame does not draw is dropped.
#[derive(Default)]
pub(crate) struct MaterialCache {
    materials: HashMap<AssetId, MaterialGpu>,
}

/// One material's uniform buffers and bind groups.
#[derive(Default)]
struct MaterialGpu {
    /// The layout [`Self::buffers`] were made for.
    layout: Option<BufferLayout>,
    /// A uniform buffer per buffer binding, by group and binding.
    buffers: HashMap<(u32, u32), wgpu::Buffer>,
    /// The bytes last written at each group, binding and offset, so a frame
    /// whose values did not change writes nothing.
    uploaded: HashMap<(u32, u32, u32), Vec<u8>>,
    groups: HashMap<u32, CachedBindGroup<GroupKey>>,
}

/// What a material's buffers are made for.
#[derive(PartialEq)]
struct BufferLayout {
    shader_id: AssetId,
    /// The shader's layout generation. A reload can keep every buffer's size
    /// and still move the variables inside it, so the size alone does not
    /// tell that the buffers must start over.
    generation: Option<u64>,
    /// Each buffer binding's size, by group and binding.
    sizes: Vec<((u32, u32), u64)>,
}

/// What one bind group binds: the shader's group layout and each binding's
/// resource, in binding order. wgpu handles compare by identity.
type GroupKey = (wgpu::BindGroupLayout, Vec<GroupResource>);

#[derive(Clone, PartialEq)]
enum GroupResource {
    Buffer(wgpu::Buffer),
    Texture(wgpu::TextureView),
    Sampler(wgpu::Sampler),
}

impl GroupResource {
    fn binding(&self) -> wgpu::BindingResource<'_> {
        match self {
            Self::Buffer(buffer) => buffer.as_entire_binding(),
            Self::Texture(view) => wgpu::BindingResource::TextureView(view),
            Self::Sampler(sampler) => wgpu::BindingResource::Sampler(sampler),
        }
    }
}

impl MaterialCache {
    /// Writes each drawn material's changed values into its buffers and
    /// returns its bind groups, by group index, reusing those built in
    /// earlier frames while they bind the same resources. The scene pass and
    /// the masked shadow pass bind them.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        asset_context: &Registries,
        default_texture: AssetHandle<Texture>,
        assets: &LockedAssetRenderState,
    ) -> MaterialBindGroups {
        self.materials
            .retain(|id, _| assets.materials.contains_key(id));
        assets
            .materials
            .iter()
            .map(|(id, material)| {
                let gpu = self.materials.entry(*id).or_default();
                gpu.write_buffers(device, queue, material);
                let groups =
                    gpu.bind_groups(device, asset_context, assets, material, &default_texture);
                (*id, groups)
            })
            .collect()
    }

    /// Drops every material's buffers and bind groups, and the texture views
    /// they hold.
    pub fn clear(&mut self) {
        self.materials.clear();
    }

    /// Whether the cache holds `material_id`'s buffers.
    #[cfg(test)]
    fn contains(&self, material_id: AssetId) -> bool {
        self.materials.contains_key(&material_id)
    }
}

impl MaterialGpu {
    fn write_buffers(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, material: &Material) {
        let layout = BufferLayout {
            shader_id: material.shader.id(),
            generation: material.shader_layout_generation(),
            sizes: material
                .bind_group_entries
                .iter()
                .flat_map(|(group, entries)| {
                    entries
                        .iter()
                        .filter(|(_, entry)| entry.ty() == BindingType::Buffer)
                        .map(|(binding, entry)| ((*group, *binding), entry.size() as u64))
                })
                .collect(),
        };
        if self.layout.as_ref() != Some(&layout) {
            self.buffers = layout
                .sizes
                .iter()
                .map(|((group, binding), size)| {
                    log::trace!(
                        "Creating material buffer for group {group}, binding {binding}, size {size}"
                    );
                    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("material_uniform_buffer"),
                        size: *size,
                        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                    ((*group, *binding), buffer)
                })
                .collect();
            self.uploaded.clear();
            self.layout = Some(layout);
        }
        for variable in &material.variables {
            let Some(buffer) = self.buffers.get(&(variable.group, variable.binding)) else {
                continue;
            };
            let offset = variable.offset.unwrap_or_default();
            let bytes = variable.value.as_slice();
            let key = (variable.group, variable.binding, offset);
            if self.uploaded.get(&key).is_some_and(|last| last == bytes) {
                continue;
            }
            queue.write_buffer(buffer, offset as wgpu::BufferAddress, bytes);
            self.uploaded.insert(key, bytes.to_vec());
        }
    }

    fn bind_groups(
        &mut self,
        device: &wgpu::Device,
        asset_context: &Registries,
        assets: &LockedAssetRenderState,
        material: &Material,
        default_texture: &AssetHandle<Texture>,
    ) -> HashMap<u32, wgpu::BindGroup> {
        self.groups
            .retain(|group, _| material.bind_group_entries.contains_key(group));
        let Some(shader) = assets.shader(material.shader.id()) else {
            return Default::default();
        };
        material
            .bind_group_entries
            .iter()
            .filter_map(|(group, entries)| {
                let layout = shader.group_layout(*group)?;
                let resources = entries
                    .iter()
                    .map(|(binding, entry)| {
                        self.resource(
                            asset_context,
                            assets,
                            material,
                            default_texture,
                            (*group, *binding),
                            entry.ty(),
                        )
                    })
                    .collect::<Option<Vec<_>>>()?;
                let bind_group = self
                    .groups
                    .entry(*group)
                    .or_default()
                    .get_or_create((layout.clone(), resources.clone()), || {
                        let entries = entries
                            .keys()
                            .zip(&resources)
                            .map(|(binding, resource)| wgpu::BindGroupEntry {
                                binding: *binding,
                                resource: resource.binding(),
                            })
                            .collect::<Vec<_>>();
                        device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("material_bind_group"),
                            layout,
                            entries: &entries,
                        })
                    })
                    .clone();
                Some((*group, bind_group))
            })
            .collect()
    }

    /// The resource `material` binds at `(group, binding)`, or `None` when
    /// its buffer or texture is missing.
    fn resource(
        &self,
        asset_context: &Registries,
        assets: &LockedAssetRenderState,
        material: &Material,
        default_texture: &AssetHandle<Texture>,
        (group, binding): (u32, u32),
        ty: BindingType,
    ) -> Option<GroupResource> {
        Some(match ty {
            BindingType::Buffer => {
                GroupResource::Buffer(self.buffers.get(&(group, binding))?.clone())
            }
            BindingType::Texture => {
                let texture = material
                    .find_variable(group, binding)?
                    .value
                    .as_texture(asset_context, default_texture.clone());
                let color_space = material.texture_color_space(group, binding);
                GroupResource::Texture(assets.texture(texture.id())?.view_as(color_space).clone())
            }
            BindingType::Sampler => {
                let texture = material.find_closest_texture_in_group(
                    asset_context,
                    group,
                    binding,
                    default_texture.clone(),
                );
                GroupResource::Sampler(assets.texture(texture.id())?.sampler.clone())
            }
        })
    }
}

#[cfg(test)]
mod tests;
