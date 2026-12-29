mod log_capture;

pub use log_capture::LogCapture;

use crate::assets::{AssetHandle, AssetMetaData, AssetRegistry, AssetSource, FolderSource};
use crate::audio::{AudioOutput, StartedSound};
use crate::component::{
    Component, ComponentID, ComponentParticleSystem, ParticleEmission, ParticleForces,
    ParticleVelocity,
};
use crate::context::{update_scene, GameContext, HostCommand};
use crate::error::BoxedError;
use crate::input::{release_buttons_without_focus, GamepadState, Input};
use crate::math::{ScalarValue, Transform};
use crate::registries::Registries;
use crate::render::{ParticleSimulation, RenderContext, Shader};
use crate::resource::Resources;
use crate::scene::{GameObject, Scene, SceneHud};
use crate::ui::{UiPoint, UiRect, UiSize};
use crate::utils::TypeUuid;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};
use egui_wgpu::wgpu;
use nalgebra_glm::{distance, Mat4, Vec3};
use std::fmt::Debug;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use uuid::Uuid;

/// Fixed viewport size used by headless test input helpers.
const DEFAULT_TEST_SCREEN_SIZE: Vec2 = Vec2::new(1280.0, 720.0);
/// Long enough for a busy computer that runs many tests at once.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Default fixed simulation step used by headless test runners.
pub const FIXED_TEST_STEP_SECONDS: f64 = 1.0 / 60.0;

struct TestGpu {
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
}

/// Features the editor requests that scene and gizmo shaders and the
/// profiler's GPU timings rely on; enabled here when the test adapter
/// supports them.
fn desired_test_features() -> wgpu::Features {
    wgpu::Features::BUFFER_BINDING_ARRAY
        | wgpu::Features::TEXTURE_BINDING_ARRAY
        | wgpu::Features::STORAGE_RESOURCE_BINDING_ARRAY
        | wgpu::Features::UNIFORM_BUFFER_AND_STORAGE_TEXTURE_ARRAY_NON_UNIFORM_INDEXING
        | wgpu::Features::CLEAR_TEXTURE
        | wgpu::Features::FLOAT32_FILTERABLE
        | wgpu::Features::DEPTH_CLIP_CONTROL
        | wgpu::Features::TIMESTAMP_QUERY
        | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS
        | wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES
}

/// Limits matching the editor's device, clamped to what the adapter supports.
fn test_limits(adapter: &wgpu::Adapter) -> wgpu::Limits {
    let supported = adapter.limits();
    wgpu::Limits {
        max_storage_textures_per_shader_stage: 5
            .min(supported.max_storage_textures_per_shader_stage),
        ..Default::default()
    }
}

fn test_gpu() -> &'static TestGpu {
    static GPU: OnceLock<TestGpu> = OnceLock::new();
    GPU.get_or_init(|| {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            // wgpu shares one sampler between all that ask for the same, and names it again for
            // each without a lock (gfx-rs/wgpu#6867). Tests in several threads that load textures
            // at once would then free its last name twice.
            flags: wgpu::InstanceFlags::default() | wgpu::InstanceFlags::DISCARD_HAL_LABELS,
            ..Default::default()
        });
        let request_adapter = |force_fallback_adapter| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter,
            }))
        };
        let adapter = request_adapter(false)
            .or_else(|| request_adapter(true))
            .expect("no wgpu adapter found, including fallback adapter");
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                required_features: desired_test_features() & adapter.features(),
                required_limits: test_limits(&adapter),
                ..Default::default()
            },
            None,
        ))
        .expect("failed to create wgpu device");
        TestGpu {
            adapter,
            device,
            queue,
        }
    })
}

/// Returns a shared headless render context suitable for tests.
pub fn test_render_context() -> Arc<RenderContext> {
    static RENDER_CONTEXT: OnceLock<Arc<RenderContext>> = OnceLock::new();
    RENDER_CONTEXT
        .get_or_init(|| {
            let gpu = test_gpu();
            Arc::new(RenderContext::headless(
                Arc::new(gpu.device.clone()),
                Arc::new(gpu.queue.clone()),
            ))
        })
        .clone()
}

/// Returns the adapter behind the shared test device, for tests that query
/// what it supports.
pub fn test_adapter() -> &'static wgpu::Adapter {
    &test_gpu().adapter
}

/// Builds registries with the default engine registrations and no assets.
pub fn test_registries() -> Registries {
    AssetRegistry::new_test(
        PathBuf::from("."),
        test_render_context(),
        Registries::host_types(),
    )
    .registries()
}

/// Reads the tracked asset folders and never writes to them, so tests need no
/// copy of them. A registry writes no `.meta` file and follows no file change
/// under it, except in `project`, a folder of the test's own.
struct TrackedFolders {
    project: Option<PathBuf>,
}

impl AssetSource for TrackedFolders {
    fn paths(&self, root: &Path) -> Result<Vec<PathBuf>, BoxedError> {
        FolderSource.paths(root)
    }

    fn meta(&self, file: &Path) -> Result<Option<AssetMetaData>, BoxedError> {
        FolderSource.meta(file)
    }

    fn resolve(&self, path: &Path) -> Option<PathBuf> {
        FolderSource.resolve(path)
    }

    fn open(&self, path: &Path) -> io::Result<Box<dyn io::Read>> {
        FolderSource.open(path)
    }

    fn is_read_only(&self, path: &Path) -> bool {
        !self
            .project
            .as_ref()
            .is_some_and(|project| path.starts_with(project))
    }
}

/// The repository's asset roots, for tests that load assets.
///
/// Its registries read the tracked folders and leave them as they are. A test
/// that writes, moves or deletes a file under a root, reloads a changed one,
/// or opens the roots itself instead of through [`Self::registries`] needs its
/// own files: see [`Self::copied`]. So does one that keeps something outside the
/// roots by their path, as the editor's thumbnail cache is. A test that changes
/// only a project's files keeps them in a folder of its own: see
/// [`Self::registries_for_project`].
///
/// Those registries also share the engine's loaded shaders. A test that reloads
/// one, or counts the pipelines it has built, needs a copy too.
pub struct TestAssets {
    /// The temporary folder that holds the roots once they are copied.
    copy: Option<PathBuf>,
    engine_root: Option<PathBuf>,
    sandbox_root: Option<PathBuf>,
    fixtures_root: Option<PathBuf>,
    /// The temporary root of the files a test adds.
    added_root: Option<PathBuf>,
}

impl TestAssets {
    /// The engine asset root (`assets/`).
    pub fn engine() -> Self {
        Self::tracked(true, false, false)
    }

    /// The sandbox asset root (`sandbox/assets/`).
    pub fn sandbox() -> Self {
        Self::tracked(false, true, false)
    }

    /// The engine and sandbox asset roots, which the sandbox game loads.
    pub fn game() -> Self {
        Self::tracked(true, true, false)
    }

    /// The engine and sandbox asset roots and the model fixtures
    /// (`crates/calyx_scene/tests/fixtures/models/`).
    pub fn models() -> Self {
        Self::tracked(true, true, true)
    }

    fn tracked(engine: bool, sandbox: bool, fixtures: bool) -> Self {
        let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let root = |used: bool, source: &str| {
            used.then(|| {
                dunce::canonicalize(workspace.join(source))
                    .unwrap_or_else(|e| panic!("{source} dir not found: {e}"))
            })
        };
        Self {
            copy: None,
            engine_root: root(engine, "assets"),
            sandbox_root: root(sandbox, "sandbox/assets"),
            fixtures_root: root(fixtures, "crates/calyx_scene/tests/fixtures/models"),
            added_root: None,
        }
    }

    /// Copies the roots to a temporary folder that the test may change. The
    /// copy is deleted when the value is dropped, so keep it alive for as long
    /// as the registry or context built over it is in use.
    ///
    /// The sandbox's assets take seconds to copy, so call it only when the
    /// test needs it.
    pub fn copied(mut self) -> Self {
        let dir = std::env::temp_dir().join(format!("calyx-test-assets-{}", uuid::Uuid::new_v4()));
        let copy_root = |source: &Option<PathBuf>, name: &str| {
            source.as_ref().map(|source| {
                let target = dir.join(name);
                copy_dir_all(source, &target)
                    .unwrap_or_else(|e| panic!("failed to copy {}: {e}", source.display()));
                target
            })
        };
        Self {
            engine_root: copy_root(&self.engine_root, "assets"),
            sandbox_root: copy_root(&self.sandbox_root, "sandbox_assets"),
            fixtures_root: copy_root(&self.fixtures_root, "fixture_assets"),
            added_root: self.added_root.take(),
            copy: Some(dir),
        }
    }

    /// Adds an asset file named `name` in the root of [`Self::added_path`].
    pub fn with_file(mut self, name: &str, content: &str) -> Self {
        let path = self.added_path(name);
        fs::write(&path, content).unwrap_or_else(|e| panic!("failed to add {name}: {e}"));
        self
    }

    /// The path at which to add an asset file named `name`, before
    /// [`Self::registries`]. It is in a temporary root of its own, beside the
    /// others, which stay uncopied. The root is deleted when the value is
    /// dropped.
    pub fn added_path(&mut self, name: &str) -> PathBuf {
        let root = self.added_root.get_or_insert_with(|| {
            std::env::temp_dir().join(format!("calyx-test-files-{}", uuid::Uuid::new_v4()))
        });
        let path = root.join(name);
        fs::create_dir_all(path.parent().expect("the file is in the root"))
            .unwrap_or_else(|e| panic!("failed to add a folder for {name}: {e}"));
        path
    }

    /// The engine asset root.
    pub fn engine_root(&self) -> &Path {
        self.engine_root.as_deref().expect("no engine assets")
    }

    /// The sandbox asset root.
    pub fn sandbox_root(&self) -> &Path {
        self.sandbox_root.as_deref().expect("no sandbox assets")
    }

    /// The model fixtures root.
    pub fn fixtures_root(&self) -> &Path {
        self.fixtures_root.as_deref().expect("no model fixtures")
    }

    /// All asset roots.
    pub fn roots(&self) -> Vec<PathBuf> {
        [
            &self.engine_root,
            &self.sandbox_root,
            &self.fixtures_root,
            &self.added_root,
        ]
        .into_iter()
        .flatten()
        .cloned()
        .collect()
    }

    /// Builds registries over the roots.
    pub fn registries(&self) -> Registries {
        self.registries_over(self.roots(), None)
    }

    /// Builds registries over `project`, a folder of the test's own that it may
    /// change, and then the roots, in the order the editor opens a project's
    /// assets and the engine's.
    pub fn registries_for_project(&self, project: &Path) -> Registries {
        let mut roots = vec![project.to_path_buf()];
        roots.extend(self.roots());
        self.registries_over(roots, Some(project.to_path_buf()))
    }

    fn registries_over(&self, roots: Vec<PathBuf>, project: Option<PathBuf>) -> Registries {
        let source: Arc<dyn AssetSource> = match self.copy {
            Some(_) => Arc::new(FolderSource),
            None => Arc::new(TrackedFolders { project }),
        };
        let registry = AssetRegistry::new_test_with_source(
            roots,
            source,
            test_render_context(),
            Registries::host_types(),
        );
        if self.copy.is_none() && self.engine_root.is_some() {
            for shader in tracked_shaders() {
                registry.share_loaded(shader);
            }
        }
        registry.registries()
    }
}

/// The engine's shaders, loaded once for every test that reads the tracked
/// assets. Loading them takes most of the time a scene renderer takes to build.
/// One that fails to load is left out, so the test that uses it reports why.
fn tracked_shaders() -> &'static [AssetHandle<Shader>] {
    static SHADERS: OnceLock<Vec<AssetHandle<Shader>>> = OnceLock::new();
    SHADERS.get_or_init(|| {
        let registry = AssetRegistry::new_test_with_source(
            TestAssets::engine().roots(),
            Arc::new(TrackedFolders { project: None }),
            test_render_context(),
            Registries::host_types(),
        );
        let mut shaders = Vec::new();
        registry.search_assets("", Some(Shader::type_uuid()), &mut shaders);
        shaders
            .iter()
            .filter_map(|meta| registry.load_by_id(meta.id).ok())
            .collect()
    })
}

impl Drop for TestAssets {
    fn drop(&mut self) {
        for folder in [&self.copy, &self.added_root].into_iter().flatten() {
            let _ = fs::remove_dir_all(folder);
        }
    }
}

fn copy_dir_all(source: &Path, target: &Path) -> io::Result<()> {
    fs::create_dir_all(target)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let destination = target.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_all(&entry.path(), &destination)?;
        } else {
            fs::copy(entry.path(), destination)?;
        }
    }
    Ok(())
}

/// Builds registries backed by the provided asset roots.
pub fn test_registries_with_assets(asset_paths: Vec<PathBuf>) -> Registries {
    AssetRegistry::new_test_with_assets(
        asset_paths,
        test_render_context(),
        Registries::host_types(),
    )
    .registries()
}

/// Size and member offsets of the struct `name` in a shader's `module`, to
/// check a Rust struct against.
pub fn wgsl_layout(module: &naga::Module, name: &str) -> (u32, Vec<(String, u32)>) {
    let (_, ty) = module
        .types
        .iter()
        .find(|(_, ty)| ty.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("the module defines {name}"));
    let naga::TypeInner::Struct { members, span } = &ty.inner else {
        panic!("{name} is a struct");
    };
    let members = members
        .iter()
        .map(|member| (member.name.clone().unwrap_or_default(), member.offset))
        .collect();
    (*span, members)
}

/// Returns an empty test scene bound to default registries.
pub fn test_scene() -> Scene {
    test_registries().scene()
}

/// Returns a test game context with default resources and registries.
pub fn test_game_context() -> GameContext {
    GameContext::new(test_registries())
}

/// Builder for small scene setups used in tests.
pub struct SceneBuilder {
    scene: Scene,
}

impl SceneBuilder {
    /// Creates a builder bound to `registries`.
    pub fn new(registries: Registries) -> Self {
        Self {
            scene: registries.scene(),
        }
    }

    /// Spawns a root-level game object with `name`.
    pub fn spawn(&mut self, name: impl Into<String>) -> GameObject {
        self.spawn_with_parent(None, name)
    }

    /// Spawns a child game object with `name`.
    pub fn spawn_child(&mut self, parent: GameObject, name: impl Into<String>) -> GameObject {
        self.spawn_with_parent(Some(parent), name)
    }

    /// Adds `component` to `game_object`.
    pub fn add_component<T: Component + Send + Sync + 'static>(
        &mut self,
        game_object: GameObject,
        component: T,
    ) -> &mut Self {
        self.scene.add_component(game_object, component);
        self
    }

    /// Sets the local transform matrix for `game_object`.
    pub fn set_transform(&mut self, game_object: GameObject, matrix: impl Into<Mat4>) -> &mut Self {
        self.scene.set_transform(game_object, &matrix.into());
        self
    }

    /// Returns the current scene by shared reference.
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Returns the current scene by mutable reference.
    pub fn scene_mut(&mut self) -> &mut Scene {
        &mut self.scene
    }

    /// Finishes building and returns the scene.
    pub fn finish(self) -> Scene {
        self.scene
    }

    fn spawn_with_parent(
        &mut self,
        parent: Option<GameObject>,
        name: impl Into<String>,
    ) -> GameObject {
        let component_id = ComponentID {
            name: name.into(),
            ..Default::default()
        };
        self.scene.create(Some(component_id), parent)
    }
}

/// Headless scene driver for deterministic update and input tests.
pub struct HeadlessSceneRunner {
    registries: Registries,
    resources: Resources,
    scene: Scene,
    input_context: egui::Context,
    input_active: bool,
    pending_events: Vec<Event>,
    modifiers: Modifiers,
    gamepad: GamepadState,
    has_focus: bool,
    screen_rect: Rect,
    step_seconds: f64,
    audio: AudioOutput,
    particles: Option<ParticleSimulation>,
    /// The scene's HUD, laid out after each step so its clicks reach the
    /// next one, as in the player.
    hud: SceneHud,
}

impl Default for HeadlessSceneRunner {
    fn default() -> Self {
        Self::new()
    }
}

impl HeadlessSceneRunner {
    /// Creates a runner with a fresh test scene.
    pub fn new() -> Self {
        Self::from_scene(test_scene())
    }

    /// Creates a runner for an existing scene. Input follows the project action
    /// map (`input.cxinput`) of the scene's asset registry, as the player does;
    /// without one no actions are bound. Panics when that map fails to load.
    pub fn from_scene(mut scene: Scene) -> Self {
        scene.start();
        let registries = scene.registries().clone();
        let mut resources = Resources {
            waits_for_background_work: true,
            ..Default::default()
        };
        resources
            .input
            .load_project_action_map(registries.assets())
            .unwrap_or_else(|error| panic!("the project action map should load: {error}"));
        Self {
            registries,
            resources,
            scene,
            input_context: egui::Context::default(),
            input_active: true,
            pending_events: Vec::new(),
            modifiers: Modifiers::default(),
            gamepad: GamepadState::default(),
            has_focus: true,
            screen_rect: Rect::from_min_size(Pos2::ZERO, DEFAULT_TEST_SCREEN_SIZE),
            step_seconds: FIXED_TEST_STEP_SECONDS,
            audio: AudioOutput::silent(),
            particles: None,
            hud: SceneHud::default(),
        }
    }

    /// Simulates the scene's particles on the test GPU after each step, as
    /// the editor and player do.
    pub fn with_particles(mut self) -> Self {
        self.particles = Some(ParticleSimulation::new());
        self
    }

    /// Returns the particle simulation, when [`Self::with_particles`] added
    /// one.
    pub fn particles(&self) -> Option<&ParticleSimulation> {
        self.particles.as_ref()
    }

    /// The sounds the last step started. The runner opens no audio device.
    pub fn started_sounds(&self) -> &[StartedSound] {
        self.audio.started()
    }

    /// Replaces the currently loaded scene.
    pub fn load_scene(&mut self, mut scene: Scene) {
        scene.start();
        self.registries = scene.registries().clone();
        self.scene = scene;
        self.hud = SceneHud::default();
    }

    /// Returns the active scene.
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Returns the active scene mutably.
    pub fn scene_mut(&mut self) -> &mut Scene {
        &mut self.scene
    }

    /// Returns the runner's resources.
    pub fn resources(&self) -> &Resources {
        &self.resources
    }

    /// Returns the runner's resources mutably.
    pub fn resources_mut(&mut self) -> &mut Resources {
        &mut self.resources
    }

    /// Enables or disables input processing.
    pub fn set_input_active(&mut self, active: bool) {
        self.input_active = active;
    }

    /// Overrides the fixed step duration in seconds.
    pub fn set_step_seconds(&mut self, seconds: f64) {
        self.step_seconds = seconds;
    }

    /// Sets active keyboard modifiers for queued events.
    pub fn set_modifiers(&mut self, modifiers: Modifiers) {
        self.modifiers = modifiers;
    }

    /// Queues a raw egui input event for the next step.
    pub fn enqueue_event(&mut self, event: Event) {
        self.pending_events.push(event);
    }

    /// Queues a key press.
    pub fn press_key(&mut self, key: Key) {
        self.enqueue_event(Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers: self.modifiers,
        });
    }

    /// Queues a key release.
    pub fn release_key(&mut self, key: Key) {
        self.enqueue_event(Event::Key {
            key,
            physical_key: Some(key),
            pressed: false,
            repeat: false,
            modifiers: self.modifiers,
        });
    }

    /// Queues a pointer move.
    pub fn move_pointer(&mut self, position: Pos2) {
        self.enqueue_event(Event::PointerMoved(position));
    }

    /// Queues a pointer button press.
    pub fn press_pointer_button(&mut self, position: Pos2, button: PointerButton) {
        self.enqueue_event(Event::PointerButton {
            pos: position,
            button,
            pressed: true,
            modifiers: self.modifiers,
        });
    }

    /// Queues a pointer button release.
    pub fn release_pointer_button(&mut self, position: Pos2, button: PointerButton) {
        self.enqueue_event(Event::PointerButton {
            pos: position,
            button,
            pressed: false,
            modifiers: self.modifiers,
        });
    }

    /// Gives the focus to the window, or takes it away, which releases the mouse buttons as
    /// in the player.
    pub fn focus_window(&mut self, has_focus: bool) {
        self.has_focus = has_focus;
        self.enqueue_event(Event::WindowFocused(has_focus));
    }

    /// The fake gamepad, which keeps its state between steps. Setting it to
    /// its default disconnects it.
    pub fn gamepad_mut(&mut self) -> &mut GamepadState {
        &mut self.gamepad
    }

    /// Runs scene preparation only.
    pub fn prepare(&mut self) {
        self.scene.prepare();
    }

    /// Advances the scene by one fixed step, and returns the
    /// [`HostCommand`](crate::context::HostCommand)s game code issued in it,
    /// as a host would get them.
    pub fn step(&mut self) -> Vec<HostCommand> {
        self.prepare();
        self.resources.time.advance_by(self.step_seconds);

        let mut raw_input = RawInput {
            screen_rect: Some(self.screen_rect),
            time: Some(self.resources.time.static_time()),
            predicted_dt: self.step_seconds as f32,
            modifiers: self.modifiers,
            focused: self.has_focus,
            events: std::mem::take(&mut self.pending_events),
            ..Default::default()
        };
        release_buttons_without_focus(&self.input_context, &mut raw_input);
        self.input_context.begin_pass(raw_input);

        // Bind the whole screen as the input surface, as the editor's game
        // view does, so scripts that read the surface rect (cursor aiming)
        // behave as they do in play.
        let surface = egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(&self.input_context, |ui| {
                ui.allocate_rect(ui.max_rect(), egui::Sense::hover())
            })
            .inner;
        self.resources.input.set_gamepad(self.gamepad);
        let input = Input::from_ctx(
            &self.input_context,
            Some(&surface),
            &mut self.resources.input,
            self.input_active,
        );
        let commands = match &mut self.particles {
            Some(particles) => update_scene(
                &mut self.scene,
                &self.registries,
                &mut self.resources,
                &input,
                particles,
                &test_render_context(),
            ),
            None => {
                self.scene
                    .update(&self.registries, &mut self.resources, &input);
                self.resources.host_commands.drain()
            }
        };
        self.audio.update(
            &mut self.resources.audio,
            &self.registries,
            Some(&self.scene),
            crate::audio::AudioHold::Nothing,
            self.step_seconds as f32,
        );
        // Lay out the HUD with this pass's pointer and keys after the update,
        // as a host paints it, and hand its events to the next step.
        let viewport = UiRect::from_min_size(
            UiPoint::new(self.screen_rect.min.x, self.screen_rect.min.y),
            UiSize::new(self.screen_rect.width(), self.screen_rect.height()),
        );
        let hud_input = self
            .resources
            .input
            .hud_input(&self.input_context, self.input_active);
        let hud_events = self
            .hud
            .frame(&self.scene, viewport, hud_input)
            .map(|frame| frame.hud_events())
            .unwrap_or_default();
        self.resources.input.set_hud_events(hud_events);
        let _ = self.input_context.end_pass();
        commands
    }

    /// Advances the scene by `step_count` fixed steps.
    pub fn step_many(&mut self, step_count: usize) {
        for _ in 0..step_count {
            self.step();
        }
    }
}

/// Convenience harness that spins up one host and multiple network clients.
pub struct NetworkTestHarness {
    /// Host followed by all client contexts.
    pub contexts: Vec<GameContext>,
}

impl NetworkTestHarness {
    /// Creates a host and `client_count` connected client contexts.
    pub fn new(client_count: usize) -> Self {
        let mut host = test_game_context();
        host.resources
            .network
            .host("127.0.0.1:0".parse().unwrap())
            .expect("failed to host");

        let server_addr = host.resources.network.host_addr().unwrap();

        let mut contexts = vec![host];
        for _ in 0..client_count {
            let mut ctx = test_game_context();
            ctx.resources
                .network
                .connect(server_addr)
                .expect("failed to connect");
            contexts.push(ctx);
        }

        Self { contexts }
    }

    /// Connects one more client to the host, as a peer joining mid-session,
    /// and returns its client index. It is connected once
    /// [`NetworkTestHarness::wait_connected`] returns.
    pub fn add_client(&mut self) -> usize {
        let server_addr = self.host().resources.network.host_addr().unwrap();
        let mut ctx = test_game_context();
        ctx.resources
            .network
            .connect(server_addr)
            .expect("failed to connect");
        self.contexts.push(ctx);
        self.client_count() - 1
    }

    /// Returns the host context.
    pub fn host(&self) -> &GameContext {
        &self.contexts[0]
    }

    /// Returns the host context mutably.
    pub fn host_mut(&mut self) -> &mut GameContext {
        &mut self.contexts[0]
    }

    /// Returns the client context at `index`.
    pub fn client(&self, index: usize) -> &GameContext {
        &self.contexts[index + 1]
    }

    /// Returns the client context at `index` mutably.
    pub fn client_mut(&mut self, index: usize) -> &mut GameContext {
        &mut self.contexts[index + 1]
    }

    /// Advances networking for every context once.
    pub fn pump(&mut self) {
        for ctx in &mut self.contexts {
            ctx.update();
        }
    }

    /// Pumps networking until all clients report connected or a timeout occurs.
    pub fn wait_connected(&mut self) -> bool {
        let start = Instant::now();
        while start.elapsed() < CONNECT_TIMEOUT {
            self.pump();
            let all_connected = self.contexts[1..]
                .iter()
                .all(|ctx| ctx.resources.network.is_connected());
            if all_connected {
                return true;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        false
    }

    /// Returns the number of client contexts.
    pub fn client_count(&self) -> usize {
        self.contexts.len() - 1
    }
}

/// Asserts that `game_object` still exists in `scene`.
pub fn assert_entity_exists(scene: &Scene, game_object: GameObject) {
    assert!(
        scene.entry(game_object).is_some(),
        "expected game object `{}` to exist",
        scene.name(game_object)
    );
}

/// Asserts that `game_object` is within `tolerance` of `expected`.
pub fn assert_position_near(
    scene: &Scene,
    game_object: GameObject,
    expected: Vec3,
    tolerance: f32,
) {
    let actual = scene.world_transform(game_object).position;
    let delta = distance(&actual, &expected);
    assert!(
        delta <= tolerance,
        "expected `{}` at {:?} +/- {}, got {:?}",
        scene.name(game_object),
        expected,
        tolerance,
        actual
    );
}

/// Asserts that a component-derived value equals `expected`.
pub fn assert_component_value<T, V, F>(
    scene: &Scene,
    game_object: GameObject,
    reader: F,
    expected: V,
) where
    T: Component,
    V: Debug + PartialEq,
    F: FnOnce(&T) -> V,
{
    let actual = scene
        .read_component::<T, _, _>(game_object, reader)
        .unwrap_or_else(|| {
            panic!(
                "expected component `{}` on `{}`",
                std::any::type_name::<T>(),
                scene.name(game_object)
            )
        });
    assert_eq!(
        actual,
        expected,
        "unexpected `{}` component value on `{}`",
        std::any::type_name::<T>(),
        scene.name(game_object)
    );
}

/// Spawns an object with id `id` at `transform` holding `system`.
pub fn spawn_particle_system(
    scene: &mut Scene,
    id: Uuid,
    transform: &Transform,
    system: ComponentParticleSystem,
) -> GameObject {
    let game_object = scene.create(
        Some(ComponentID {
            id,
            name: "System".into(),
            visible: true,
        }),
        None,
    );
    scene.add_component(game_object, system);
    scene.set_transform(game_object, &transform.matrix());
    game_object
}

/// A system that bursts `burst_count` still particles living ten seconds.
pub fn still_particle_burst(burst_count: u32) -> ComponentParticleSystem {
    let mut system = ComponentParticleSystem::default();
    system.emission = ParticleEmission {
        rate: ScalarValue::Constant(0.0),
        burst_count,
        max_particles: burst_count.max(1),
        ..Default::default()
    };
    system.lifetime = ScalarValue::RandomBetween {
        min: 10.0,
        max: 10.0,
    };
    system.velocity = ParticleVelocity {
        initial: Vec3::zeros(),
        randomness: Vec3::zeros(),
    };
    system.forces = ParticleForces {
        acceleration: Vec3::zeros(),
    };
    system
}

/// A volume of `priority` whose tone-mapping component sets `exposure_ev`,
/// with whether the scene holds the volume enabled.
#[derive(Clone, Copy)]
pub struct VolumeSpec {
    /// Whether the scene holds the volume enabled.
    pub enabled: bool,
    /// The volume's priority.
    pub priority: i32,
    /// The exposure its tone-mapping component sets.
    pub exposure_ev: f32,
}

/// A [`VolumeSpec`] of these values.
pub fn volume(enabled: bool, priority: i32, exposure_ev: f32) -> VolumeSpec {
    VolumeSpec {
        enabled,
        priority,
        exposure_ev,
    }
}

/// Adds a game object to `scene` for each of `volumes`, holding the volume
/// and its tone-mapping component, and returns them in order.
pub fn spawn_volumes(scene: &mut Scene, volumes: &[VolumeSpec]) -> Vec<GameObject> {
    volumes
        .iter()
        .map(|spec| {
            let game_object = scene.create(None, None);
            scene.add_component(
                game_object,
                crate::component::ComponentGlobalPostProcessVolume::new(spec.priority),
            );
            scene.add_component(
                game_object,
                crate::component::ComponentTonemap {
                    exposure_ev: spec.exposure_ev,
                    ..Default::default()
                },
            );
            scene.set_component_enabled::<crate::component::ComponentGlobalPostProcessVolume>(
                game_object,
                spec.enabled,
            );
            game_object
        })
        .collect()
}

#[cfg(test)]
mod tests;
