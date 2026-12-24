//! The render and compute pipelines a shader builds on first use and caches,
//! keeping those of the version it hot-reloaded over for options wgpu
//! rejects in the new one.

use super::validation_scope::ValidationScope;
use super::{BindGroupEntries, Shader};
use crate::render::render_utils::RenderUtils;
use crate::render::PipelineOptions;
use egui_wgpu::wgpu;
use egui_wgpu::wgpu::PipelineCompilationOptions;
use std::sync::PoisonError;

impl Shader {
    /// Rebuilds the shader pipeline layout from the current bind-group
    /// layouts.
    pub fn rebuild_pipeline_layout(&mut self) {
        let device = self.render_context.device();
        log::trace!("Rebuilding pipeline layout for shader {}", self.name);
        self.pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pipeline_layout"),
            bind_group_layouts: self
                .bind_group_layouts
                .iter()
                .collect::<Vec<_>>()
                .as_slice(),
            push_constant_ranges: &[],
        });
        self.pipelines
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        self.compute_pipelines
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        self.previous_pipelines.clear();
        self.previous_compute_pipelines.clear();
    }

    /// Returns the render pipeline for `options`, building and caching it on
    /// first use. The cache keys on every option, so a change of sample
    /// count, target format, depth state or vertex layout builds a new
    /// pipeline. A hot reload replaces the shader, which starts with an empty
    /// cache, so callers that ask every frame pick up the reloaded pipeline.
    ///
    /// When wgpu rejects the pipeline, the error is logged once and the
    /// shader keeps the pipeline the version it reloaded over built for
    /// `options`, or returns `None` when it has none, and the caller skips
    /// the draw.
    pub fn pipeline(&self, options: &PipelineOptions) -> Option<wgpu::RenderPipeline> {
        let mut pipelines = self
            .pipelines
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(pipeline) = pipelines.get(options) {
            return pipeline.clone();
        }
        let scope = ValidationScope::push(self.render_context.device());
        let pipeline = self.build_pipeline(options);
        let pipeline = match scope.pop() {
            None => Some(pipeline),
            Some(error) => {
                let previous = self.previous_pipelines.get(options).cloned();
                log::error!(
                    "wgpu rejected a render pipeline of shader {}, {}: {error}",
                    self.name,
                    if previous.is_some() {
                        "keeping the one it built before"
                    } else {
                        "skipping its draws"
                    }
                );
                previous
            }
        };
        pipelines.insert(options.clone(), pipeline.clone());
        pipeline
    }

    fn build_pipeline(&self, options: &PipelineOptions) -> wgpu::RenderPipeline {
        log::trace!(
            "Building render pipeline for shader {}: samples={}, targets={}",
            self.name,
            options.samples,
            options.fragment_targets.len()
        );
        let vertex_buffers = options
            .vertex_layouts
            .iter()
            .map(|layout| layout.as_wgpu())
            .collect::<Vec<_>>();
        let device = self.render_context.device();
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(self.name.as_str()),
            layout: Some(&self.pipeline_layout),
            vertex: wgpu::VertexState {
                module: &self.shader,
                entry_point: Some("vs_main"),
                buffers: vertex_buffers.as_slice(),
                compilation_options: PipelineCompilationOptions {
                    constants: &Default::default(),
                    zero_initialize_workgroup_memory: false,
                },
            },
            fragment: Some(wgpu::FragmentState {
                module: &self.shader,
                entry_point: Some(&options.fragment_entry_point),
                targets: options.fragment_targets.as_slice(),
                compilation_options: PipelineCompilationOptions {
                    constants: &Default::default(),
                    zero_initialize_workgroup_memory: false,
                },
            }),
            primitive: wgpu::PrimitiveState {
                topology: options.primitive_topology,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: options.cull_mode,
                polygon_mode: options.polygon_mode,
                unclipped_depth: options.unclipped_depth,
                ..Default::default()
            },
            depth_stencil: options.depth_stencil.clone(),
            multisample: RenderUtils::multisample_default(options.samples),
            multiview: None,
            cache: None,
        })
    }

    /// Returns how many render pipelines this shader has built.
    pub fn pipeline_count(&self) -> usize {
        self.pipelines
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .flatten()
            .count()
    }

    /// Returns the compute pipeline of `entry_point` with the bind-group
    /// layouts it binds, building and caching it on first use, or `None`
    /// when the shader has no such compute entry point.
    ///
    /// In a shader with several compute entry points, the pipeline's layout
    /// holds only the bindings the entry point uses, so each kernel binds
    /// just its own resources. A shader with one compute entry point keeps
    /// its own layouts from [`Self::bind_group_layouts`]. A hot reload replaces the shader, which
    /// starts with an empty cache.
    ///
    /// When wgpu rejects the pipeline, the error is logged once and the
    /// shader keeps the kernel the version it reloaded over built, or
    /// returns `None` when it has none.
    pub fn compute_pipeline(&self, entry_point: &str) -> Option<ComputeKernel> {
        let mut pipelines = self
            .compute_pipelines
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(kernel) = pipelines.get(entry_point) {
            return kernel.clone();
        }
        let used = self.compute_entry_points.get(entry_point)?;
        let scope = ValidationScope::push(self.render_context.device());
        let kernel = self.build_compute_pipeline(entry_point, used);
        let kernel = match scope.pop() {
            None => Some(kernel),
            Some(error) => {
                let previous = self.previous_compute_pipelines.get(entry_point).cloned();
                log::error!(
                    "wgpu rejected compute pipeline {entry_point} of shader {}, {}: {error}",
                    self.name,
                    if previous.is_some() {
                        "keeping the one it built before"
                    } else {
                        "skipping its dispatches"
                    }
                );
                previous
            }
        };
        pipelines.insert(entry_point.to_string(), kernel.clone());
        kernel
    }

    /// Returns how many compute pipelines this shader has built.
    pub fn compute_pipeline_count(&self) -> usize {
        self.compute_pipelines
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .flatten()
            .count()
    }

    fn build_compute_pipeline(&self, entry_point: &str, used: &BindGroupEntries) -> ComputeKernel {
        log::trace!(
            "Building compute pipeline {entry_point} for shader {}",
            self.name
        );
        let device = self.render_context.device();
        let group_count = used.keys().next_back().map_or(0, |group| group + 1);
        let bind_group_layouts: Vec<wgpu::BindGroupLayout> = (0..group_count)
            .map(|group| {
                let entries = used.get(&group).map(Vec::as_slice).unwrap_or_default();
                let shader_group = self
                    .bind_group_entries
                    .keys()
                    .position(|shader_group| *shader_group == group);
                match shader_group {
                    Some(index)
                        if index < self.bind_group_layouts.len()
                            && self.bind_group_entries[&group].as_slice() == entries =>
                    {
                        self.bind_group_layouts[index].clone()
                    }
                    _ => device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some(entry_point),
                        entries,
                    }),
                }
            })
            .collect();
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(entry_point),
            bind_group_layouts: bind_group_layouts.iter().collect::<Vec<_>>().as_slice(),
            push_constant_ranges: &[],
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(entry_point),
            layout: Some(&pipeline_layout),
            module: &self.shader,
            entry_point: Some(entry_point),
            compilation_options: Default::default(),
            cache: None,
        });
        ComputeKernel {
            pipeline,
            bind_group_layouts,
        }
    }
}

/// A compute pipeline with the layouts of the bind groups it binds, by group
/// index.
#[derive(Clone)]
pub struct ComputeKernel {
    /// The pipeline.
    pub pipeline: wgpu::ComputePipeline,
    /// Layout of each bind group the pipeline binds.
    pub bind_group_layouts: Vec<wgpu::BindGroupLayout>,
}
