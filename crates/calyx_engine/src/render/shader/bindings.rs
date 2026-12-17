//! Bind groups built by variable name, the groups materials fill, and the
//! check that refuses a hot reload its renderers cannot follow.

use super::validation_scope::ValidationScope;
use super::{BindGroupEntries, Shader};
use crate::assets::material::Material;
use egui_wgpu::wgpu;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::PoisonError;

impl Shader {
    /// The first difference between `live` and `reloaded` that a running
    /// renderer cannot follow, naming the binding:
    ///
    /// - an entry point `reloaded` lacks;
    /// - in a group renderers bind by name ([`Shader::create_bind_group`]), a
    ///   binding under a name they do not bind;
    /// - in a group recorded as a material group (see
    ///   [`Shader::record_material_groups`] and
    ///   [`Shader::shares_material_group`]), a binding of a kind a
    ///   material cannot fill;
    /// - in any other group, whose renderer binds fixed binding numbers, any
    ///   added, removed or changed binding.
    ///
    /// Every other layout change is one the renderers follow by rebuilding
    /// their bind groups.
    pub(super) fn incompatible_change(live: &Self, reloaded: &Self) -> Option<String> {
        for entry_point in &live.module.entry_points {
            let kept =
                reloaded.module.entry_points.iter().any(|other| {
                    other.name == entry_point.name && other.stage == entry_point.stage
                });
            if !kept {
                return Some(format!(
                    "the reloaded shader has no {:?} entry point `{}`",
                    entry_point.stage, entry_point.name
                ));
            }
        }
        let named = live
            .named_bindings
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let material_groups = live
            .material_groups
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        for (group, names) in &named {
            // Its renderer always binds the group and skips its draw when it
            // cannot, so the group must stay.
            if live.group_layout(*group).is_some() && reloaded.group_layout(*group).is_none() {
                return Some(format!(
                    "group {group} no longer declares any binding, but its renderer binds                      it ({})",
                    names
                        .iter()
                        .map(|name| format!("`{name}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            for (binding, name) in reloaded.binding_names(*group) {
                if !names.contains(name) {
                    return Some(format!(
                        "group {group} binding {binding} `{name}` is not a resource its \
                         renderer binds ({})",
                        names
                            .iter()
                            .map(|name| format!("`{name}`"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
            }
        }
        // The passes that bind a material group always bind it and skip a
        // batch whose material has none, so the group must stay.
        for group in &material_groups {
            if live.group_layout(*group).is_some() && reloaded.group_layout(*group).is_none() {
                return Some(format!(
                    "group {group} no longer declares any binding, but materials bind it"
                ));
            }
        }
        let live_bindings = Self::bindings(&live.bind_group_entries);
        let reloaded_bindings = Self::bindings(&reloaded.bind_group_entries);
        let keys = live_bindings
            .keys()
            .chain(reloaded_bindings.keys())
            .collect::<BTreeSet<_>>();
        for key in keys {
            let (group, binding) = *key;
            if named.contains_key(&group) {
                continue;
            }
            let before = live_bindings.get(key);
            let after = reloaded_bindings.get(key);
            if material_groups.contains(&group) {
                match after {
                    Some(entry)
                        if !Self::material_can_fill(entry)
                            || !Material::reflects_binding(&reloaded.module, group, binding) =>
                    {
                        return Some(format!(
                            "group {group} binding {binding} `{}` is a {:?}, which a \
                             material cannot fill",
                            reloaded.binding_name(group, binding),
                            entry.ty
                        ));
                    }
                    _ => continue,
                }
            }
            let (change, shader) = match (before, after) {
                (Some(_), None) => ("was removed", live),
                (None, Some(_)) => ("was added", reloaded),
                (Some(before), Some(after)) if before != after => ("changed", reloaded),
                _ => continue,
            };
            return Some(format!(
                "group {group} binding {binding} `{}` {change}",
                shader.binding_name(group, binding)
            ));
        }
        None
    }

    /// Every bind-group entry of `groups`, by group and binding.
    pub(super) fn bindings(
        groups: &BindGroupEntries,
    ) -> BTreeMap<(u32, u32), wgpu::BindGroupLayoutEntry> {
        groups
            .iter()
            .flat_map(|(group, entries)| {
                entries
                    .iter()
                    .map(move |entry| ((*group, entry.binding), *entry))
            })
            .collect()
    }

    /// The size of the type of each buffer binding, by group and binding. A
    /// reload that changes one changes the layout as a bind group sees it,
    /// though not its entries: a buffer sized for the old type is too small
    /// for a larger one.
    pub(super) fn buffer_sizes(&self) -> BTreeMap<(u32, u32), u32> {
        self.module
            .global_variables
            .iter()
            .filter(|(_, variable)| {
                matches!(
                    variable.space,
                    naga::AddressSpace::Uniform | naga::AddressSpace::Storage { .. }
                )
            })
            .filter_map(|(_, variable)| {
                let binding = variable.binding.as_ref()?;
                let size = self.module.types[variable.ty]
                    .inner
                    .size(self.module.to_ctx());
                Some(((binding.group, binding.binding), size))
            })
            .collect()
    }

    /// Whether a material fills a binding of `entry`'s kind: a uniform
    /// buffer, a filterable 2D float texture or a filtering sampler, the
    /// kinds [`crate::assets::material::Material`] reflects.
    fn material_can_fill(entry: &wgpu::BindGroupLayoutEntry) -> bool {
        entry.count.is_none()
            && matches!(
                entry.ty,
                wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    ..
                } | wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                } | wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)
            )
    }

    /// The binding number and variable name of each binding of `group`.
    fn binding_names(&self, group: u32) -> impl Iterator<Item = (u32, &str)> {
        self.module
            .global_variables
            .iter()
            .filter_map(move |(_, variable)| {
                let binding = variable.binding.as_ref()?;
                (binding.group == group).then(|| {
                    (
                        binding.binding,
                        variable.name.as_deref().unwrap_or_default(),
                    )
                })
            })
    }

    /// The variable name of every binding, by group and binding. A reload
    /// that renames or swaps bindings of the same kind keeps every entry, but
    /// a renderer that binds by name binds other resources to them.
    pub(super) fn binding_name_map(&self) -> BTreeMap<(u32, u32), &str> {
        self.bind_group_entries
            .keys()
            .flat_map(|group| {
                self.binding_names(*group)
                    .map(move |(binding, name)| ((*group, binding), name))
            })
            .collect()
    }

    /// The variable name of `group` `binding`, or an empty name.
    fn binding_name(&self, group: u32, binding: u32) -> &str {
        self.binding_names(group)
            .find(|(other, _)| *other == binding)
            .map_or("", |(_, name)| name)
    }

    /// Builds a bind group for `group` from `resources`, each under the name
    /// of the shader variable it binds to. Each binding the group declares
    /// takes the resource of its variable's name, wherever the shader
    /// numbers it, and a resource the group does not declare is left out.
    ///
    /// The names are recorded on the shader, so a hot reload may then
    /// renumber, reorder, drop or bring back these bindings: the reload gets
    /// a new [`Shader::layout_generation`], and a renderer that rebuilds on
    /// it fills the new layout. A reload that declares a binding under any
    /// other name is refused, naming it.
    ///
    /// Returns `None`, logging why, when the group has no layout, declares a
    /// binding none of `resources` is named for, or wgpu rejects a resource
    /// for its binding; the caller then skips its draw.
    pub fn create_bind_group(
        &self,
        group: u32,
        label: Option<&str>,
        resources: &[(&str, wgpu::BindingResource<'_>)],
    ) -> Option<wgpu::BindGroup> {
        self.named_bindings
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(group)
            .or_default()
            .extend(resources.iter().map(|(name, _)| name.to_string()));
        let Some(layout) = self.group_layout(group) else {
            log::error!("Shader {} has no bind group {group}", self.name);
            return None;
        };
        let mut entries = Vec::new();
        for (binding, name) in self.binding_names(group) {
            let Some((_, resource)) = resources.iter().find(|(offered, _)| *offered == name) else {
                log::error!(
                    "Shader {} declares group {group} binding {binding} `{name}`, \
                     which its renderer does not bind",
                    self.name
                );
                return None;
            };
            // wgpu checks a buffer against the size the shader reads only
            // when it draws, outside any scope, so it is checked here.
            if let wgpu::BindingResource::Buffer(buffer) = resource {
                let bound = buffer
                    .size
                    .map_or(buffer.buffer.size() - buffer.offset, |size| size.get());
                let read = self
                    .buffer_sizes()
                    .get(&(group, binding))
                    .copied()
                    .unwrap_or_default();
                if bound < u64::from(read) {
                    log::error!(
                        "Shader {} reads {read} bytes of group {group} binding {binding}                          `{name}`, but its renderer binds {bound}",
                        self.name
                    );
                    return None;
                }
            }
            entries.push(wgpu::BindGroupEntry {
                binding,
                resource: resource.clone(),
            });
        }
        let device = self.render_context.device();
        let scope = ValidationScope::push(device);
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label,
            layout,
            entries: &entries,
        });
        match scope.pop() {
            None => Some(bind_group),
            Some(error) => {
                log::error!(
                    "wgpu rejected bind group {group} of shader {}: {error}",
                    self.name
                );
                None
            }
        }
    }

    /// Records `groups` as groups a material fills, so a hot reload may
    /// change their bindings to any a material fills: a material on the
    /// shader follows it ([`crate::assets::material::Material::follow_shader`]).
    /// A group no material or pass has been recorded for keeps its renderer's
    /// fixed bindings.
    pub(crate) fn record_material_groups(&self, groups: impl IntoIterator<Item = u32>) {
        self.material_groups
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend(groups);
    }

    /// Whether this shader's `group` declares exactly the bindings of
    /// `material_shader`'s `material_group`, so a bind group a material built
    /// for that one binds here too. A pass that binds materials of another
    /// shader checks this before it binds them, and skips them when the two
    /// differ, as they do after a hot reload changes one shader's material
    /// bindings until the other follows.
    ///
    /// Records `group` as a material group of this shader, so a hot reload
    /// may change its bindings as it may change those of the material's own
    /// shader.
    pub fn shares_material_group(
        &self,
        group: u32,
        material_shader: &Shader,
        material_group: u32,
    ) -> bool {
        self.record_material_groups([group]);
        let entries = |shader: &Shader, group: u32| {
            Self::bindings(&shader.bind_group_entries)
                .into_iter()
                .filter(|((other, _), _)| *other == group)
                .map(|((_, binding), entry)| (binding, entry))
                .collect::<Vec<_>>()
        };
        // The buffer entries say nothing of size: a material's buffer is
        // sized for its own shader's type, which must be this one's too.
        let sizes = |shader: &Shader, group: u32| {
            shader
                .buffer_sizes()
                .into_iter()
                .filter(|((other, _), _)| *other == group)
                .map(|((_, binding), size)| (binding, size))
                .collect::<Vec<_>>()
        };
        // Nor do they say which variable a binding is: two bindings of the
        // same kind can trade places in one shader and not the other.
        fn names(shader: &Shader, group: u32) -> BTreeMap<u32, &str> {
            shader.binding_names(group).collect()
        }
        entries(self, group) == entries(material_shader, material_group)
            && sizes(self, group) == sizes(material_shader, material_group)
            && names(self, group) == names(material_shader, material_group)
    }
}
