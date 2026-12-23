//! Bind-group layout entries reflected from a parsed naga module. Nothing
//! here touches a device, so the reflection is tested on WGSL source alone.

use super::{BindGroupEntries, ShaderType};
use egui_wgpu::wgpu;
use std::collections::HashMap;

pub(super) fn shader_type(module: &naga::Module) -> ShaderType {
    if module
        .entry_points
        .iter()
        .any(|ep| ep.stage == naga::ShaderStage::Compute)
    {
        ShaderType::Compute
    } else {
        ShaderType::VertexFragment
    }
}

fn texture_format(format: naga::StorageFormat) -> wgpu::TextureFormat {
    match format {
        // 8-bit formats
        naga::StorageFormat::R8Unorm => wgpu::TextureFormat::R8Unorm,
        naga::StorageFormat::R8Snorm => wgpu::TextureFormat::R8Snorm,
        naga::StorageFormat::R8Uint => wgpu::TextureFormat::R8Uint,
        naga::StorageFormat::R8Sint => wgpu::TextureFormat::R8Sint,

        // 16-bit formats
        naga::StorageFormat::R16Uint => wgpu::TextureFormat::R16Uint,
        naga::StorageFormat::R16Sint => wgpu::TextureFormat::R16Sint,
        naga::StorageFormat::R16Float => wgpu::TextureFormat::R16Float,
        naga::StorageFormat::Rg8Unorm => wgpu::TextureFormat::Rg8Unorm,
        naga::StorageFormat::Rg8Snorm => wgpu::TextureFormat::Rg8Snorm,
        naga::StorageFormat::Rg8Uint => wgpu::TextureFormat::Rg8Uint,
        naga::StorageFormat::Rg8Sint => wgpu::TextureFormat::Rg8Sint,

        // 32-bit formats
        naga::StorageFormat::R32Uint => wgpu::TextureFormat::R32Uint,
        naga::StorageFormat::R32Sint => wgpu::TextureFormat::R32Sint,
        naga::StorageFormat::R32Float => wgpu::TextureFormat::R32Float,
        naga::StorageFormat::Rg16Uint => wgpu::TextureFormat::Rg16Uint,
        naga::StorageFormat::Rg16Sint => wgpu::TextureFormat::Rg16Sint,
        naga::StorageFormat::Rg16Float => wgpu::TextureFormat::Rg16Float,
        naga::StorageFormat::Rgba8Unorm => wgpu::TextureFormat::Rgba8Unorm,
        naga::StorageFormat::Rgba8Snorm => wgpu::TextureFormat::Rgba8Snorm,
        naga::StorageFormat::Rgba8Uint => wgpu::TextureFormat::Rgba8Uint,
        naga::StorageFormat::Rgba8Sint => wgpu::TextureFormat::Rgba8Sint,
        naga::StorageFormat::Bgra8Unorm => wgpu::TextureFormat::Bgra8Unorm,

        // Packed 32-bit formats
        naga::StorageFormat::Rgb10a2Uint => wgpu::TextureFormat::Rgb10a2Uint,
        naga::StorageFormat::Rgb10a2Unorm => wgpu::TextureFormat::Rgb10a2Unorm,
        naga::StorageFormat::Rg11b10Ufloat => wgpu::TextureFormat::Rg11b10Ufloat,

        // 64-bit formats
        naga::StorageFormat::R64Uint => wgpu::TextureFormat::R64Uint,
        naga::StorageFormat::Rg32Uint => wgpu::TextureFormat::Rg32Uint,
        naga::StorageFormat::Rg32Sint => wgpu::TextureFormat::Rg32Sint,
        naga::StorageFormat::Rg32Float => wgpu::TextureFormat::Rg32Float,
        naga::StorageFormat::Rgba16Uint => wgpu::TextureFormat::Rgba16Uint,
        naga::StorageFormat::Rgba16Sint => wgpu::TextureFormat::Rgba16Sint,
        naga::StorageFormat::Rgba16Float => wgpu::TextureFormat::Rgba16Float,

        // 128-bit formats
        naga::StorageFormat::Rgba32Uint => wgpu::TextureFormat::Rgba32Uint,
        naga::StorageFormat::Rgba32Sint => wgpu::TextureFormat::Rgba32Sint,
        naga::StorageFormat::Rgba32Float => wgpu::TextureFormat::Rgba32Float,

        // Normalized 16-bit per channel formats
        naga::StorageFormat::R16Unorm => wgpu::TextureFormat::R16Unorm,
        naga::StorageFormat::R16Snorm => wgpu::TextureFormat::R16Snorm,
        naga::StorageFormat::Rg16Unorm => wgpu::TextureFormat::Rg16Unorm,
        naga::StorageFormat::Rg16Snorm => wgpu::TextureFormat::Rg16Snorm,
        naga::StorageFormat::Rgba16Unorm => wgpu::TextureFormat::Rgba16Unorm,
        naga::StorageFormat::Rgba16Snorm => wgpu::TextureFormat::Rgba16Snorm,
    }
}

fn texture_view_dimension(
    dimension: naga::ImageDimension,
    arrayed: bool,
) -> wgpu::TextureViewDimension {
    match dimension {
        naga::ImageDimension::D1 => wgpu::TextureViewDimension::D1,
        naga::ImageDimension::D2 => {
            if arrayed {
                wgpu::TextureViewDimension::D2Array
            } else {
                wgpu::TextureViewDimension::D2
            }
        }
        naga::ImageDimension::D3 => wgpu::TextureViewDimension::D3,
        naga::ImageDimension::Cube => {
            if arrayed {
                wgpu::TextureViewDimension::CubeArray
            } else {
                wgpu::TextureViewDimension::Cube
            }
        }
    }
}

fn binding_type(
    module: &naga::Module,
    variable: &naga::GlobalVariable,
    ty: &naga::Type,
) -> wgpu::BindingType {
    match &ty.inner {
        naga::TypeInner::Image {
            dim,
            class,
            arrayed,
        } => match class {
            naga::ImageClass::Storage { access, format } => wgpu::BindingType::StorageTexture {
                access: if *access == naga::StorageAccess::all() {
                    wgpu::StorageTextureAccess::ReadWrite
                } else if *access == naga::StorageAccess::STORE {
                    wgpu::StorageTextureAccess::WriteOnly
                } else {
                    wgpu::StorageTextureAccess::ReadOnly
                },
                format: texture_format(*format),
                view_dimension: texture_view_dimension(*dim, *arrayed),
            },
            _ => wgpu::BindingType::Texture {
                sample_type: match class {
                    naga::ImageClass::Sampled { kind, .. } => match kind {
                        naga::ScalarKind::Uint => wgpu::TextureSampleType::Uint,
                        naga::ScalarKind::Sint => wgpu::TextureSampleType::Sint,
                        naga::ScalarKind::Float | naga::ScalarKind::AbstractFloat => {
                            wgpu::TextureSampleType::Float { filterable: true }
                        }
                        naga::ScalarKind::Bool | naga::ScalarKind::AbstractInt => {
                            wgpu::TextureSampleType::Uint
                        }
                    },
                    naga::ImageClass::Depth { .. } => wgpu::TextureSampleType::Depth,
                    _ => wgpu::TextureSampleType::Uint,
                },
                view_dimension: texture_view_dimension(*dim, *arrayed),
                multisampled: match class {
                    naga::ImageClass::Sampled { multi, .. } => *multi,
                    naga::ImageClass::Depth { multi, .. } => *multi,
                    _ => false,
                },
            },
        },
        naga::TypeInner::Sampler { comparison } => wgpu::BindingType::Sampler(if *comparison {
            wgpu::SamplerBindingType::Comparison
        } else {
            wgpu::SamplerBindingType::Filtering
        }),
        naga::TypeInner::BindingArray { base, .. } => {
            binding_type(module, variable, &module.types[*base])
        }
        _ => wgpu::BindingType::Buffer {
            ty: match variable.space {
                naga::AddressSpace::Uniform => wgpu::BufferBindingType::Uniform,
                naga::AddressSpace::Storage { access } => wgpu::BufferBindingType::Storage {
                    read_only: access == naga::StorageAccess::LOAD,
                },
                _ => wgpu::BufferBindingType::Uniform,
            },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
    }
}

fn bind_group_layout_entry(
    module: &naga::Module,
    variable: &naga::GlobalVariable,
    ty: &naga::Type,
    binding: u32,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: match shader_type(module) {
            ShaderType::Compute => wgpu::ShaderStages::COMPUTE,
            ShaderType::VertexFragment => wgpu::ShaderStages::VERTEX_FRAGMENT,
        },
        ty: binding_type(module, variable, ty),
        // Only a binding array binds several resources. A buffer that holds an array is one
        // buffer, and counts once towards the device's limits.
        count: match &ty.inner {
            naga::TypeInner::BindingArray {
                size: naga::ArraySize::Constant(size),
                ..
            } => Some(*size),
            _ => None,
        },
    }
}

fn bind_group_layout(
    module: &naga::Module,
    variable: &naga::GlobalVariable,
    groups: &mut BindGroupEntries,
) {
    let ty = &module.types[variable.ty];
    if let Some(binding) = &variable.binding {
        let entries = groups.entry(binding.group).or_default();
        entries.push(bind_group_layout_entry(
            module,
            variable,
            ty,
            binding.binding,
        ));
    }
}

pub(super) fn bind_group_entries(module: &naga::Module) -> BindGroupEntries {
    let mut groups = Default::default();
    for (_, variable) in module.global_variables.iter() {
        bind_group_layout(module, variable, &mut groups);
    }
    groups
}

/// The bind-group entries each compute entry point of `module` binds.
///
/// A shader with one compute entry point binds every resource it
/// declares, through the shader's own layouts. With several, each binds
/// only the resources it uses, as Naga's validation reports them; when
/// the module does not validate, each binds every resource.
pub(super) fn compute_entry_points(
    module: &naga::Module,
    bind_group_entries: &BindGroupEntries,
) -> HashMap<String, BindGroupEntries> {
    let compute_entry_points = module
        .entry_points
        .iter()
        .filter(|entry_point| entry_point.stage == naga::ShaderStage::Compute)
        .count();
    let info = (compute_entry_points > 1)
        .then(|| {
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            )
            .validate(module)
            .map_err(|error| {
                log::warn!("Shader validation failed, binding every resource: {error}")
            })
            .ok()
        })
        .flatten();
    module
        .entry_points
        .iter()
        .enumerate()
        .filter(|(_, entry_point)| entry_point.stage == naga::ShaderStage::Compute)
        .map(|(index, entry_point)| {
            let Some(info) = &info else {
                return (entry_point.name.clone(), bind_group_entries.clone());
            };
            let function = info.get_entry_point(index);
            let mut used = BindGroupEntries::new();
            for (handle, variable) in module.global_variables.iter() {
                let Some(binding) = &variable.binding else {
                    continue;
                };
                if function[handle].is_empty() {
                    continue;
                }
                let entry = bind_group_entries
                    .get(&binding.group)
                    .and_then(|entries| {
                        entries
                            .iter()
                            .find(|entry| entry.binding == binding.binding)
                    })
                    .cloned();
                if let Some(entry) = entry {
                    used.entry(binding.group).or_default().push(entry);
                }
            }
            (entry_point.name.clone(), used)
        })
        .collect()
}

#[cfg(test)]
mod tests;
