//! The interface every post-processing pass implements.

use crate::component::PostProcessSettings;
use crate::profiler::RenderCounts;
use crate::reflect::type_registry::TypeRegistry;
use crate::registries::Registries;
use crate::render::{RenderContext, RenderTarget, SceneRendererError, Shader};
use crate::scene::SceneId;
use egui_wgpu::wgpu;
use enumflags2::{bitflags, BitFlags};
use nalgebra_glm::Mat4;
use std::sync::Arc;

/// Where a pass runs in the chain. Passes run in stage order, then in the
/// order they were added within a stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PostProcessStage {
    /// Linear HDR color in, linear HDR color out: bloom, depth of field.
    Hdr,
    /// The display transform, from linear HDR to display-linear color.
    Tonemap,
    /// Display-linear color in and out: color grading, vignette, film grain.
    Ldr,
    /// Display-linear color in and out, after every other pass: FXAA or TAA,
    /// which smooths the edges of the finished image, a game's passes
    /// included.
    AntiAliasing,
}

/// A scene input besides the color a pass reads.
#[bitflags]
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SceneInput {
    /// Scene depth, single-sample: opaque geometry and the particles that
    /// write depth.
    Depth = 0b0001,
    /// The G-buffer's normals target, single-sample at every sample count:
    /// `Rgba16Float` holding the view-space shading normal in RG and the
    /// view-space geometric normal in BA, each octahedral. Decode them with
    /// `gbuffer_decode_normal` from `engine/shaders/deferred/gbuffer_encoding.wgsl`.
    /// Only pixels whose [`Self::Albedo`] alpha is 1 hold a surface.
    Normals = 0b0010,
    /// Motion vectors, single-sample at every sample count: `Rg16Float`
    /// holding how far each pixel's surface moved since the view's last
    /// frame, in UV space (0 to 1, y down), so the surface was at
    /// `uv - velocity`. Zero without a last frame to compare with.
    /// `docs/design/rendering/gbuffer.md` lists the motion they leave out.
    Velocity = 0b0100,
    /// Scene depth with every particle drawn in, including those that stay
    /// out of the scene depth, nearest wins, single-sample. Where no
    /// particle covers a pixel it equals [`Self::Depth`].
    ParticleDepth = 0b1000,
    /// The G-buffer's albedo target, single-sample at every sample count:
    /// `Rgba8UnormSrgb` holding the linear base color in RGB, and in A 1
    /// where an opaque PBR surface was drawn, 0 elsewhere.
    Albedo = 0b10000,
    /// The G-buffer's depth, single-sample at every sample count: only the
    /// opaque PBR surfaces the normals and albedo describe, before any
    /// forward draw, skybox or particle writes the scene depth. Cleared to 1
    /// where no surface was drawn.
    GBufferDepth = 0b100000,
    /// The G-buffer's material target, single-sample at every sample count:
    /// `Rgba8Unorm` holding metallic, roughness and ambient occlusion in RGB
    /// and the material's outline style in A, as `style / 255`.
    Material = 0b1000000,
}

/// The scene inputs a pass reads besides color. The chain builds each one
/// only when an enabled pass asks for it.
pub type PassInputs = BitFlags<SceneInput>;

/// Why a pass recorded nothing: a shader it draws with has no pipeline,
/// because wgpu rejected it and no earlier version of the shader built one.
/// The chain then copies the pass's input to its output, so later passes and
/// the presented image still show the current frame.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("shader {shader} has no pipeline")]
pub struct NoPipeline {
    /// The name of the shader without a pipeline.
    pub shader: String,
}

impl NoPipeline {
    /// The error for `shader`.
    pub fn of(shader: &Shader) -> Self {
        Self {
            shader: shader.name.clone(),
        }
    }
}

/// What a pass may use while preparing and recording.
pub struct PassContext<'a> {
    /// The render context the chain renders on.
    pub render_context: &'a Arc<RenderContext>,
    /// Size in pixels of every texture the chain reads and writes.
    pub size: (u32, u32),
    /// The near and far planes of the camera the scene was drawn with, so a
    /// pass can turn depth into view distance.
    pub camera: CameraPlanes,
    /// The world transform of that camera: from its view space (left-handed,
    /// looking down +z, as [`CameraPlanes`] rebuilds positions in) to world
    /// space, so a pass can turn depth into world positions. While TAA
    /// jitters the projection it takes the jitter off again, so the positions
    /// do not move with it.
    pub view_to_world: Mat4,
    /// The scene the frame shows, so a pass that keeps an image from one
    /// frame to the next drops it in another scene.
    pub scene: Option<SceneId>,
}

/// The clip planes of the camera a frame was drawn with.
///
/// Laid out as `CameraPlanes` in `engine/shaders/postprocess/camera_planes.wgsl`
/// (16 bytes), so a pass's uniform embeds it as written.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CameraPlanes {
    /// Distance to the near plane.
    pub near: f32,
    /// Distance to the far plane.
    pub far: f32,
    /// Tangents of half the horizontal and vertical fields of view, so a pass
    /// can rebuild view-space positions: a pixel at normalized device
    /// coordinates `ndc` and view distance `z` lies at `ndc * tan_half_fov * z`.
    pub tan_half_fov: [f32; 2],
}

impl Default for CameraPlanes {
    /// The default render camera's planes.
    fn default() -> Self {
        Self {
            near: 0.1,
            far: 1000.0,
            // The default camera: 70 degrees horizontally at 16:9.
            tan_half_fov: [0.7002075, 0.39386674],
        }
    }
}

impl CameraPlanes {
    /// View distance of a depth-buffer value. The projection is
    /// `perspective_lh` with OpenGL's `[-1, 1]` depth range, of which the
    /// depth buffer keeps `[0, 1]`.
    pub fn linear_depth(&self, depth: f32) -> f32 {
        let (near, far) = (self.near, self.far);
        2.0 * near * far / (far + near - depth * (far - near))
    }

    /// The depth-buffer value of view distance `distance`, the inverse of
    /// [`Self::linear_depth`].
    pub fn depth_of(&self, distance: f32) -> f32 {
        let (near, far) = (self.near, self.far);
        (far + near - 2.0 * near * far / distance) / (far - near)
    }

    /// The tangents of half the fields of view of `projection`, a
    /// `perspective_lh` matrix.
    pub fn tan_half_fov_of(projection: &nalgebra_glm::Mat4) -> [f32; 2] {
        [1.0 / projection[(0, 0)], 1.0 / projection[(1, 1)]]
    }
}

/// The textures one pass reads and writes. `input` and `output` are never the
/// same texture.
pub struct PassIo<'a> {
    /// The color the pass reads.
    pub input: &'a RenderTarget,
    /// The color target the pass writes. It is not cleared first: the pass
    /// writes every pixel.
    pub output: &'a RenderTarget,
    /// Single-sample scene depth, when the pass asked for it.
    pub depth: Option<&'a RenderTarget>,
    /// Single-sample scene depth with every particle in it, when the pass
    /// asked for [`SceneInput::ParticleDepth`].
    pub particle_depth: Option<&'a RenderTarget>,
    /// The G-buffer's normals target, when the pass asked for
    /// [`SceneInput::Normals`].
    pub normals: Option<&'a RenderTarget>,
    /// The G-buffer's albedo target, when the pass asked for
    /// [`SceneInput::Albedo`].
    pub albedo: Option<&'a RenderTarget>,
    /// The G-buffer's single-sample depth, when the pass asked for
    /// [`SceneInput::GBufferDepth`].
    pub gbuffer_depth: Option<&'a RenderTarget>,
    /// The G-buffer's material target, when the pass asked for
    /// [`SceneInput::Material`].
    pub material: Option<&'a RenderTarget>,
    /// The motion vectors, when the pass asked for [`SceneInput::Velocity`].
    pub velocity: Option<&'a RenderTarget>,
    /// What the frame has drawn so far, or `None` while the profiler does not
    /// record. A pass adds to it by drawing with
    /// [`draw_fullscreen_counted`](crate::render::RenderUtils::draw_fullscreen_counted).
    pub counts: &'a mut Option<RenderCounts>,
}

/// Builds a project's post-process pass for one renderer; project code
/// registers it with
/// [`PostProcessPassRegistration::register_post_process_pass`]. The pass's
/// shader loads from any asset root, the project's included.
pub type PostProcessPassFactory =
    fn(&Registries) -> Result<Box<dyn PostProcessPass>, SceneRendererError>;

/// The post-process passes project code registers in a [`TypeRegistry`], where
/// a reload of the project's assembly drops them with its types.
pub trait PostProcessPassRegistration {
    /// Registers a post-process pass that every scene renderer builds with
    /// `factory` and runs in stage order, after the engine's passes of its
    /// stage and the ones registered before it. A project's `plugin_main`
    /// calls it for each pass it adds to the chain.
    fn register_post_process_pass(&mut self, factory: PostProcessPassFactory);

    /// The factories registered so far, in order.
    fn post_process_passes(&self) -> Vec<PostProcessPassFactory>;
}

impl PostProcessPassRegistration for TypeRegistry {
    fn register_post_process_pass(&mut self, factory: PostProcessPassFactory) {
        self.project_registrations.push(Box::new(factory));
    }

    fn post_process_passes(&self) -> Vec<PostProcessPassFactory> {
        self.project_registrations
            .iter()
            .filter_map(|registration| registration.downcast_ref().copied())
            .collect()
    }
}

/// One full-screen pass of the post-processing chain.
pub trait PostProcessPass: Send + Sync {
    /// Name used in logs and errors.
    fn name(&self) -> &str;

    /// The stage the pass runs in.
    fn stage(&self) -> PostProcessStage;

    /// The scene inputs the pass reads besides color.
    fn inputs(&self) -> PassInputs {
        PassInputs::empty()
    }

    /// Whether the pass runs this frame.
    fn enabled(&self, settings: &PostProcessSettings) -> bool;

    /// Uploads the pass's uniforms from `settings`. Runs before any pass
    /// records.
    fn prepare(&mut self, context: &PassContext, settings: &PostProcessSettings);

    /// Records the pass: reads `io.input`, writes `io.output`. Returns
    /// [`NoPipeline`] when it could not write the output, and the chain
    /// copies the input there instead.
    fn record(
        &mut self,
        context: &PassContext,
        encoder: &mut wgpu::CommandEncoder,
        io: PassIo,
    ) -> Result<(), NoPipeline>;

    /// Frees textures the pass owns besides the chain's pool targets. The
    /// chain calls it on resize and on every frame the pass does not run.
    fn release_targets(&mut self) {}
}
