//! The `Shader` asset: a WGSL file preprocessed, parsed by naga and built
//! into a wgpu module with its bind-group layouts. `reflection` derives the
//! layouts from the naga module, `pipelines` caches the render and compute
//! pipelines, and `bindings` builds bind groups by name and decides which
//! hot reloads the running renderers can follow.

use crate as calyx_engine;
use crate::assets::error::AssetError;
use crate::assets::{Asset, LoadedAsset};
use crate::registries::Registries;
use crate::render::shader_loader::AssetShaderLoader;
use crate::render::{PipelineOptions, RenderContext};
use crate::utils::TypeUuid;
use calyx_shader::Preprocessed;
pub use calyx_shader::ShaderEnum;
use eframe::wgpu::ShaderSource;
use egui_wgpu::wgpu;
use naga::front::wgsl::ParseError;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use validation_scope::ValidationScope;

pub use pipelines::ComputeKernel;

/// Bind-group layout entries grouped by bind-group index.
pub type BindGroupEntries = BTreeMap<u32, Vec<wgpu::BindGroupLayoutEntry>>;
/// Ordered bind-group layouts created from shader reflection.
pub type BindGroupLayouts = Vec<wgpu::BindGroupLayout>;

/// The first bind group a material fills: [`crate::assets::material::Material`] reflects the
/// bindings of this group and later ones into its variables and binds them itself.
pub const FIRST_MATERIAL_GROUP: u32 = 3;

/// Source of [`Shader::layout_generation`].
static LAYOUT_GENERATIONS: AtomicU64 = AtomicU64::new(1);

/// High-level shader pipeline kind.
#[derive(PartialEq, Eq)]
pub enum ShaderType {
    /// Shader contains vertex and fragment entry points.
    VertexFragment,
    /// Shader contains a compute entry point.
    Compute,
}

/// Reflected WGSL shader asset with cached pipelines.
#[derive(TypeUuid)]
#[uuid = "00415831-a64c-4dc2-b573-5e112f99b674"]
pub struct Shader {
    pub(crate) render_context: Arc<RenderContext>,
    /// Shader stage category.
    pub ty: ShaderType,
    /// Human-readable shader name.
    pub name: String,
    /// Fully preprocessed WGSL source.
    pub source: String,
    /// Backing wgpu shader module.
    pub shader: wgpu::ShaderModule,
    /// Bind-group layouts derived from reflection. Empty for a shader with
    /// several compute entry points, whose kernels each use the layouts of
    /// [`Shader::compute_pipeline`].
    pub bind_group_layouts: BindGroupLayouts,
    /// Raw bind-group entries derived from reflection.
    pub bind_group_entries: BindGroupEntries,
    /// Pipeline layout built from `bind_group_layouts`.
    pub pipeline_layout: wgpu::PipelineLayout,
    /// Bind-group entries each compute entry point uses, by entry point
    /// name.
    compute_entry_points: HashMap<String, BindGroupEntries>,
    /// Compute pipelines built so far, by entry point name, or `None` for
    /// a kernel wgpu rejected.
    compute_pipelines: Mutex<HashMap<String, Option<ComputeKernel>>>,
    /// Render pipelines built so far, keyed by pipeline options, or `None`
    /// for options wgpu rejected. Behind a mutex so [`Shader::pipeline`] can
    /// build through a read lock.
    pipelines: Mutex<HashMap<PipelineOptions, Option<wgpu::RenderPipeline>>>,
    /// Render pipelines of the version this one hot-reloaded over, kept for
    /// options whose pipeline wgpu rejects in this version.
    previous_pipelines: HashMap<PipelineOptions, wgpu::RenderPipeline>,
    /// Compute pipelines of the version this one hot-reloaded over, kept for
    /// kernels wgpu rejects in this version.
    previous_compute_pipelines: HashMap<String, ComputeKernel>,
    /// Parsed Naga module used for reflection.
    pub module: naga::Module,
    /// The enums its files declare.
    enums: Vec<ShaderEnum>,
    /// See [`Shader::layout_generation`].
    layout_generation: u64,
    /// The groups renderers build bind groups for through
    /// [`Shader::create_bind_group`], with the names they bind in each.
    /// Carried across hot reloads.
    named_bindings: Mutex<BTreeMap<u32, BTreeSet<String>>>,
    /// Groups that bind a material's bind group: those a material on this
    /// shader fills, recorded by [`Shader::record_material_groups`], and
    /// those a pass binds another shader's materials to, recorded by
    /// [`Shader::shares_material_group`]. Carried across hot reloads.
    material_groups: Mutex<BTreeSet<u32>>,
}

impl Asset for Shader {
    fn asset_name() -> &'static str
    where
        Self: Sized,
    {
        "Shader"
    }

    fn file_extensions() -> &'static [&'static str] {
        &["wgsl"]
    }

    fn from_file(game: &Registries, path: &Path) -> Result<LoadedAsset<Self>, AssetError> {
        let render_context = game.render_context().clone();
        let device = render_context.device();
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("shader")
            .to_string();
        // A writer that truncates the file before writing its new contents
        // leaves it empty for a moment. Empty WGSL parses, into a shader with
        // no entry points, so it is refused as a write in progress.
        let raw = game.assets().source().read(path).map_err(|err| {
            AssetError::LoadError
                .with_path(path)
                .with_type(Self::asset_name())
                .with_source(err)
        })?;
        if raw.trim_ascii().is_empty() {
            return Err(AssetError::Incomplete
                .with_path(path)
                .with_type(Self::asset_name())
                .with_source("the shader source is empty"));
        }
        let preprocessed = AssetShaderLoader::new(game.assets())
            .preprocess(path)
            .map_err(|err| {
                AssetError::LoadError
                    .with_path(path)
                    .with_type(Self::asset_name())
                    .with_source(err)
            })?;
        // Parsed first, so a shader naga rejects reports where in its files
        // and never reaches wgpu.
        let module = naga::front::wgsl::parse_str(&preprocessed.source).map_err(|err| {
            AssetError::LoadError
                .with_path(path)
                .with_type(Self::asset_name())
                .with_source(Self::describe_parse_error(&err, &preprocessed))
        })?;
        enums::check(&preprocessed.enums, &module).map_err(|error| {
            AssetError::LoadError
                .with_path(path)
                .with_type(Self::asset_name())
                .with_source(error)
        })?;
        let Preprocessed { source, enums, .. } = preprocessed;
        // wgpu validates the module and layouts further than naga's parser,
        // and its default handler panics on an error outside a scope.
        let scope = ValidationScope::push(device);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(name.as_str()),
            source: ShaderSource::Wgsl(Cow::Borrowed(source.as_str())),
        });

        let ty = reflection::shader_type(&module);
        let bind_group_entries = reflection::bind_group_entries(&module);
        // The kernels of a shader with several each bind only what they use,
        // through layouts of their own. All of the shader's bindings in one
        // layout could exceed a per-stage limit, such as eight storage
        // buffers, that no single kernel reaches, so such a shader keeps none.
        let kernels = module
            .entry_points
            .iter()
            .filter(|entry_point| entry_point.stage == naga::ShaderStage::Compute)
            .count();
        let bind_group_layouts = if kernels > 1 {
            BindGroupLayouts::new()
        } else {
            Self::bind_group_layouts(device, &bind_group_entries)
        };
        log::info!(
            "Loaded shader {} from {} with {} bind groups",
            name,
            path.display(),
            bind_group_entries.len()
        );

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pipeline_layout"),
            bind_group_layouts: bind_group_layouts.iter().collect::<Vec<_>>().as_slice(),
            push_constant_ranges: &[],
        });
        if let Some(error) = scope.pop() {
            return Err(AssetError::LoadError
                .with_path(path)
                .with_type(Self::asset_name())
                .with_source(error));
        }

        let compute_entry_points = reflection::compute_entry_points(&module, &bind_group_entries);

        Ok(LoadedAsset::new(Self {
            render_context,
            ty,
            name,
            source,
            shader,
            bind_group_layouts,
            bind_group_entries,
            pipeline_layout,
            compute_entry_points,
            compute_pipelines: Mutex::new(HashMap::new()),
            pipelines: Mutex::new(HashMap::new()),
            previous_pipelines: HashMap::new(),
            previous_compute_pipelines: HashMap::new(),
            module,
            enums,
            layout_generation: LAYOUT_GENERATIONS.fetch_add(1, Ordering::Relaxed),
            named_bindings: Default::default(),
            material_groups: Default::default(),
        }))
    }

    /// Refuses a version that lacks an entry point the live shader has, or
    /// whose bind groups its renderers cannot fill (see
    /// [`Shader::incompatible_change`]).
    ///
    /// A version with the live bind-group entries and enums keeps the live
    /// [`Shader::layout_generation`], so bind groups built for the live
    /// layouts stay valid, and keeps the live pipelines, for options whose
    /// pipeline wgpu rejects in it. A version whose layout changed gets a new
    /// generation, which tells renderers to rebuild their bind groups, and
    /// keeps no pipeline of the live one: those take the old layouts.
    fn accept_reload(&mut self, previous: &Self) -> Result<(), AssetError> {
        if let Some(change) = Self::incompatible_change(previous, self) {
            return Err(AssetError::LoadError
                .with_type(Self::asset_name())
                .with_source(format!(
                    "{change}, so the reload is refused and shader {} keeps running; \
                     a change its renderers cannot follow takes effect when the editor \
                     restarts",
                    previous.name
                )));
        }
        *self
            .named_bindings
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner) = previous
            .named_bindings
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        *self
            .material_groups
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner) = previous
            .material_groups
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if Self::bindings(&previous.bind_group_entries) != Self::bindings(&self.bind_group_entries)
            || previous.buffer_sizes() != self.buffer_sizes()
            || previous.binding_name_map() != self.binding_name_map()
            || !enums::same(&previous.enums, &self.enums)
        {
            log::info!(
                "Shader {} reloaded with a new bind-group layout or enums; its bind groups are \
                 rebuilt",
                self.name
            );
            return Ok(());
        }
        self.layout_generation = previous.layout_generation;
        let pipelines = previous
            .pipelines
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        self.previous_pipelines = previous.previous_pipelines.clone();
        self.previous_pipelines.extend(
            pipelines
                .into_iter()
                .filter_map(|(options, pipeline)| Some((options, pipeline?))),
        );
        let kernels = previous
            .compute_pipelines
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        self.previous_compute_pipelines = previous.previous_compute_pipelines.clone();
        self.previous_compute_pipelines.extend(
            kernels
                .into_iter()
                .filter_map(|(entry_point, kernel)| Some((entry_point, kernel?))),
        );
        Ok(())
    }
}

impl Shader {
    /// The enums the shader's files declare with `//#enum`. A material variable of one has its
    /// name as [`ShaderVariable::type_name`](crate::assets::material::ShaderVariable::type_name).
    pub fn enums(&self) -> &[ShaderEnum] {
        &self.enums
    }

    /// Identifies this shader's bind-group layouts. A hot reload that keeps
    /// every bind-group entry and enum keeps it, and one that changes either
    /// gives a new one, so a renderer that keys a cached bind group on it
    /// rebuilds the group for the reloaded layout before its next draw.
    pub fn layout_generation(&self) -> u64 {
        self.layout_generation
    }

    /// The layout of bind group `group`, or `None` when the shader declares
    /// no binding in it.
    pub fn group_layout(&self, group: u32) -> Option<&wgpu::BindGroupLayout> {
        let index = self
            .bind_group_entries
            .keys()
            .position(|other| *other == group)?;
        self.bind_group_layouts.get(index)
    }

    /// Describes naga's `error` in `shader`'s source at the files and lines
    /// it came from, rather than the lines of the expanded source. A column
    /// is the expanded line's, which a parameter's replacement can shift.
    fn describe_parse_error(error: &ParseError, shader: &Preprocessed) -> String {
        let source = shader.source.as_str();
        let mut lines = Vec::new();
        for (span, label) in error.labels() {
            if !span.is_defined() {
                continue;
            }
            let location = span.location(source);
            let line = location.line_number as usize;
            let place = match shader.source_map.location(line) {
                Some(original) => format!("{}:{}", original.file.display(), original.line),
                None => format!("line {line} of the preprocessed source"),
            };
            let place = format!("{place}:{}", location.line_position);
            if lines.is_empty() {
                lines.push(format!("{place}: {}", error.message()));
            } else {
                lines.push(place);
            }
            let code = source.lines().nth(line - 1).unwrap_or_default();
            let column = location.line_position as usize - 1;
            let indent = code
                .get(..column)
                .map_or(column, |prefix| prefix.chars().count());
            let width = (location.length as usize).max(1);
            lines.push(format!("    {code}"));
            lines.push(format!(
                "    {}{} {label}",
                " ".repeat(indent),
                "^".repeat(width)
            ));
        }
        if lines.is_empty() {
            lines.push(error.message().to_owned());
        }
        // naga keeps an error's notes private; they end its own rendering.
        for note in error
            .emit_to_string(source)
            .lines()
            .filter_map(|line| line.trim_start().strip_prefix("= "))
        {
            lines.push(format!("  = {note}"));
        }
        lines.join("\n")
    }

    fn bind_group_layouts(device: &wgpu::Device, groups: &BindGroupEntries) -> BindGroupLayouts {
        groups
            .values()
            .map(|entries| {
                device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: None,
                    entries: entries.as_slice(),
                })
            })
            .collect()
    }
}

mod bindings;
mod enums;
mod pipelines;
mod reflection;
#[cfg(any(test, feature = "test-support"))]
pub mod test_probe;
mod validation_scope;

#[cfg(test)]
mod tests;
