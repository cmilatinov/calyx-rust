//! Temporal anti-aliasing: the projection jitter and the pass that blends the
//! jittered frames.

use super::{
    CameraPlanes, NoPipeline, PassContext, PassInputs, PassIo, PostProcessPass,
    PostProcessSettings, PostProcessStage, SceneInput,
};
use crate::assets::AssetHandle;
use crate::component::{AntiAliasingMethod, ComponentAntiAliasing};
use crate::registries::Registries;
use crate::render::{
    CachedBindGroup, PipelineOptions, RenderContext, RenderTarget, RenderUtils, SceneRendererError,
    Shader,
};
use crate::scene::SceneId;
use egui_wgpu::wgpu;
use nalgebra_glm::{vec3, Mat4, Vec3};
use std::sync::Arc;

/// A frame's shift of the projection, less than half a pixel each way, so
/// frames that TAA blends sample different points of each pixel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Jitter {
    /// In normalized device coordinates.
    offset: [f32; 2],
}

impl Jitter {
    /// How many frames the sequence takes to repeat.
    pub const LENGTH: u32 = 8;

    /// The jitter of frame `frame` of a view of `size` pixels: the points of
    /// the Halton sequence in bases 2 and 3, around the pixel's center.
    pub fn of_frame(frame: u32, (width, height): (u32, u32)) -> Self {
        let index = frame % Self::LENGTH + 1;
        Self {
            offset: [
                (halton(index, 2) - 0.5) * 2.0 / width as f32,
                (halton(index, 3) - 0.5) * 2.0 / height as f32,
            ],
        }
    }

    /// `projection` with its image shifted by the jitter.
    pub fn apply_to(&self, projection: &Mat4) -> Mat4 {
        nalgebra_glm::translation(&vec3(self.offset[0], self.offset[1], 0.0)) * projection
    }

    /// Takes the jitter off a view-space position a pass rebuilt from a
    /// pixel's center and depth with `camera`, which knows nothing of the
    /// jitter: the pixel shows a point that much to the side.
    pub fn remove_from_view(&self, camera: &CameraPlanes) -> Mat4 {
        let mut shear = Mat4::identity();
        shear[(0, 2)] = -self.offset[0] * camera.tan_half_fov[0];
        shear[(1, 2)] = -self.offset[1] * camera.tan_half_fov[1];
        shear
    }
}

/// Element `index`, from 1, of the Halton sequence in `base`, in 0..1.
fn halton(mut index: u32, base: u32) -> f32 {
    let mut fraction = 1.0;
    let mut result = 0.0;
    while index > 0 {
        fraction /= base as f32;
        result += fraction * (index % base) as f32;
        index /= base;
    }
    result
}

/// `TaaUniform` of `engine/shaders/postprocess/taa_resolve.wgsl` and
/// `taa_sharpen.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct TaaUniform {
    /// The current frame's share of the image; 1 without a history.
    pub(crate) current_weight: f32,
    pub(crate) sharpness: f32,
}

/// The images the last frames blended into, and what the last one showed.
struct History {
    /// One is the last frame's image while the other is written.
    images: [RenderTarget; 2],
    /// The index in `images` of the last frame's.
    last: usize,
    /// The frames blended since the last reset.
    frames: u32,
    scene: Option<SceneId>,
    view_to_world: Mat4,
}

/// Temporal anti-aliasing on display-linear color, in the `AntiAliasing`
/// stage after every other pass. It blends each frame, which the renderer
/// draws with a [`Jitter`], into the image of the frames before it, found
/// through the motion vectors, then shows that image sharpened. It runs while
/// the settings hold a [`ComponentAntiAliasing`] whose method is TAA.
///
/// The history starts again on the pass's first frame, after a frame it did
/// not run in, after a resize, in another scene, and when the camera cuts.
pub struct TaaPass {
    resolve_shader: AssetHandle<Shader>,
    sharpen_shader: AssetHandle<Shader>,
    sampler: wgpu::Sampler,
    uniform_buffer: wgpu::Buffer,
    history: Option<History>,
    /// By the history image the frame writes.
    resolve_bind_groups: [CachedBindGroup<(u64, [wgpu::TextureView; 4])>; 2],
    sharpen_bind_groups: [CachedBindGroup<(u64, wgpu::TextureView)>; 2],
}

impl TaaPass {
    /// How far the camera moves in one frame, in world units, before the
    /// frame counts as a cut.
    pub const CUT_DISTANCE: f32 = 10.0;
    /// How far the camera turns in one frame, in radians, before the frame
    /// counts as a cut.
    pub const CUT_ANGLE: f32 = std::f32::consts::FRAC_PI_6;

    const HISTORY_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

    /// Creates the pass, or reports why its shaders did not load.
    pub fn new(context: &Registries) -> Result<Self, SceneRendererError> {
        let device = context.render_context().device();
        Ok(Self {
            resolve_shader: SceneRendererError::load(
                context,
                "engine/shaders/postprocess/taa_resolve",
            )?,
            sharpen_shader: SceneRendererError::load(
                context,
                "engine/shaders/postprocess/taa_sharpen",
            )?,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("taa_sampler"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            uniform_buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("taa_uniform_buffer"),
                size: size_of::<TaaUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            history: None,
            resolve_bind_groups: Default::default(),
            sharpen_bind_groups: Default::default(),
        })
    }

    /// The frames blended into the image since the history last started, the
    /// last frame included; 0 while the pass keeps none.
    pub fn blended_frames(&self) -> u32 {
        self.history.as_ref().map_or(0, |history| history.frames)
    }
}

/// Whether the camera went from `last` to `now`, both view-to-world, by more
/// than movement explains.
fn is_cut(last: &Mat4, now: &Mat4) -> bool {
    let axis = |matrix: &Mat4, column: usize| -> Vec3 { matrix.column(column).xyz() };
    let turned = |column| axis(last, column).angle(&axis(now, column)) > TaaPass::CUT_ANGLE;
    (axis(now, 3) - axis(last, 3)).norm() > TaaPass::CUT_DISTANCE || turned(1) || turned(2)
}

fn history_image(
    render_context: &Arc<RenderContext>,
    (width, height): (u32, u32),
    label: &'static str,
) -> RenderTarget {
    RenderTarget::new(
        render_context.clone(),
        &wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: TaaPass::HISTORY_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
    )
}

impl PostProcessPass for TaaPass {
    fn name(&self) -> &str {
        "taa"
    }

    fn stage(&self) -> PostProcessStage {
        PostProcessStage::AntiAliasing
    }

    fn inputs(&self) -> PassInputs {
        SceneInput::Depth | SceneInput::Velocity
    }

    fn enabled(&self, settings: &PostProcessSettings) -> bool {
        settings
            .get::<ComponentAntiAliasing>()
            .is_some_and(|settings| settings.method == AntiAliasingMethod::Taa)
    }

    fn prepare(&mut self, context: &PassContext, settings: &PostProcessSettings) {
        let Some(anti_aliasing) = settings.get::<ComponentAntiAliasing>() else {
            return;
        };
        let history = self.history.get_or_insert_with(|| History {
            images: ["taa_history_a", "taa_history_b"]
                .map(|label| history_image(context.render_context, context.size, label)),
            last: 0,
            frames: 0,
            scene: context.scene,
            view_to_world: context.view_to_world,
        });
        if history.scene != context.scene || is_cut(&history.view_to_world, &context.view_to_world)
        {
            history.frames = 0;
        }
        history.scene = context.scene;
        history.view_to_world = context.view_to_world;
        // The first frames average evenly, so the image settles as fast as it
        // can, until the feedback holds the history's share down.
        let average = 1.0 / (history.frames + 1) as f32;
        let uniform = TaaUniform {
            current_weight: average.max(1.0 - anti_aliasing.feedback).min(1.0),
            sharpness: anti_aliasing.sharpness,
        };
        context.render_context.queue().write_buffer(
            &self.uniform_buffer,
            0,
            bytemuck::bytes_of(&uniform),
        );
    }

    fn record(
        &mut self,
        _context: &PassContext,
        encoder: &mut wgpu::CommandEncoder,
        io: PassIo,
    ) -> Result<(), NoPipeline> {
        let resolve = self.resolve_shader.read();
        let sharpen = self.sharpen_shader.read();
        let pipeline = |shader: &Shader, format| {
            shader
                .pipeline(
                    &PipelineOptions::fullscreen_builder()
                        .target(RenderUtils::color_default(format))
                        .build(),
                )
                .ok_or_else(|| NoPipeline::of(shader))
        };
        let pipelines = pipeline(&resolve, Self::HISTORY_FORMAT).and_then(|resolve| {
            pipeline(&sharpen, io.output.descriptor.format).map(|sharpen| (resolve, sharpen))
        });
        let (resolve_pipeline, sharpen_pipeline) = match pipelines {
            Ok(pipelines) => pipelines,
            Err(error) => {
                // This frame is missing from the history, so it ends here.
                self.history = None;
                return Err(error);
            }
        };
        let history = self.history.as_mut().expect("`prepare` made the history");
        let depth = io.depth.expect("the pass asks for the depth");
        let velocity = io.velocity.expect("the pass asks for the motion vectors");
        let last = &history.images[history.last];
        let next = 1 - history.last;
        let image = &history.images[next];

        let views = [io.input, last, depth, velocity].map(|target| target.view.clone());
        let resolve_group = self.resolve_bind_groups[next]
            .get_or_try_create((resolve.layout_generation(), views.clone()), || {
                let [current, last, depth, velocity] = &views;
                let texture = wgpu::BindingResource::TextureView;
                resolve.create_bind_group(
                    0,
                    Some("taa_resolve_bind_group"),
                    &[
                        ("taa", self.uniform_buffer.as_entire_binding()),
                        ("current_image", texture(current)),
                        ("last_image", texture(last)),
                        ("depth_texture", texture(depth)),
                        ("velocity_texture", texture(velocity)),
                        (
                            "linear_sampler",
                            wgpu::BindingResource::Sampler(&self.sampler),
                        ),
                    ],
                )
            })
            .ok_or_else(|| NoPipeline::of(&resolve))?;
        {
            let mut pass = RenderUtils::fullscreen_pass(encoder, &image.view, "TAA Resolve");
            pass.set_pipeline(&resolve_pipeline);
            pass.set_bind_group(0, resolve_group, &[]);
            RenderUtils::draw_fullscreen_counted(&mut pass, io.counts);
        }

        let sharpen_group = self.sharpen_bind_groups[next]
            .get_or_try_create((sharpen.layout_generation(), image.view.clone()), || {
                sharpen.create_bind_group(
                    0,
                    Some("taa_sharpen_bind_group"),
                    &[
                        ("taa", self.uniform_buffer.as_entire_binding()),
                        ("image", wgpu::BindingResource::TextureView(&image.view)),
                    ],
                )
            })
            .ok_or_else(|| NoPipeline::of(&sharpen))?;
        let mut pass = RenderUtils::fullscreen_pass(encoder, &io.output.view, "TAA Sharpen");
        pass.set_pipeline(&sharpen_pipeline);
        pass.set_bind_group(0, sharpen_group, &[]);
        RenderUtils::draw_fullscreen_counted(&mut pass, io.counts);
        drop(pass);

        history.last = next;
        history.frames = history.frames.saturating_add(1);
        Ok(())
    }

    fn release_targets(&mut self) {
        self.history = None;
        self.resolve_bind_groups = Default::default();
        self.sharpen_bind_groups = Default::default();
    }
}

#[cfg(test)]
mod tests;
