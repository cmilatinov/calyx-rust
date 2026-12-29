//! The editor without its window: [`EditorAppState`] opens a project and runs
//! the parts of an editor frame that need no window and no panels.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use calyx_engine::assets::{engine_assets_directory, AssetFiles};
use calyx_engine::audio::{AudioHold, AudioOutput};
use calyx_engine::context::{GameContext, UpdatedScene};
use calyx_engine::core::Shared;
use calyx_engine::error::BoxedError;
use calyx_engine::input::Input;
use calyx_engine::profile_scope;
use calyx_engine::registries::Registries;
use calyx_engine::remote::{RemoteConfig, RemoteRuntime, RemoteServer};
use calyx_engine::render::{
    DrawCollection, GizmoCategories, GizmoOptions, ParticleSimulation, RenderContext,
    SceneRenderer, SceneRendererError, SceneRendererOptions, SceneView,
};
use calyx_engine::runtime::{record_frame_counters, HostCommand};
use calyx_engine::scene::{Scene, SceneManager};
use eframe::{egui, wgpu};
use egui::Vec2;
use rapier3d::prelude::DebugRenderPipeline;
use transform_gizmo_egui::{GizmoMode, GizmoOrientation};

use crate::actions::EditorAction;
use crate::asset_open::AssetOpenerRegistry;
use crate::background::Background;
use crate::camera::EditorCamera;
use crate::file_dialog::{FileDialog, OpenFileDialog, PickFile};
use crate::project_manager::ProjectManager;
use crate::reflect_ui::inspector_registry::InspectorRegistry;
use crate::reflect_ui::pinned_components::PinnedComponents;
use crate::remote::EditorRemote;
use crate::scene_document::SceneDocument;
use crate::selection::SelectionType;
use crate::session::EditorSession;
use crate::thumbnail::ThumbnailService;
use crate::view_state::EditorViewState;
use crate::{commands, prefab_mode};

/// The session being edited, how the editor shows it, the remote control that
/// drives it, and the registries and services the panels draw with.
///
/// A host runs each frame inside an egui pass: [`Self::begin_frame`], then
/// [`Self::update_game`], then [`Self::end_frame`]. The window draws its
/// panels between the first two and its prompts between the last two.
pub(crate) struct EditorAppState {
    /// The remote control server, while `CALYX_REMOTE_PORT` asks for one.
    pub(crate) remote: Option<EditorRemote>,
    /// Set once a remote client asks the editor to end, for the host to act on.
    pub(crate) shutdown_requested: bool,
    pub(crate) view: EditorViewState,
    pub(crate) inspector_registry: InspectorRegistry,
    /// How each asset type opens, by asset type UUID.
    pub(crate) asset_openers: AssetOpenerRegistry,
    pub(crate) thumbnails: ThumbnailService,
    /// The components the inspector shows first, kept in the project
    /// manager's project.
    pub(crate) pinned_components: PinnedComponents,
    /// The actions the frame's screens asked for, which the window runs after drawing.
    pub(crate) requested_actions: Vec<EditorAction>,
    /// Opens the dialog that asks the user for a file or a folder.
    pub(crate) pick_file: PickFile,
    /// The one that is open.
    pub(crate) file_dialog: Option<OpenFileDialog>,
    /// Starts the build of the project's assembly. A test has its own, as this runs cargo.
    pub(crate) build_assemblies: fn(&ProjectManager),
    /// Shows a folder in the system's file manager. A test has its own.
    pub(crate) open_folder: fn(&Path) -> std::io::Result<()>,
    pub(crate) session: EditorSession,
}

impl EditorAppState {
    /// Opens the project at `project_path` with its assembly, building it in
    /// the background when there is none to load, and starts the server
    /// `remote` describes. A `headless` editor does not open without one, as
    /// nothing else can drive it.
    ///
    /// Boxed, since the state is too large for the main thread's stack while
    /// its renderers compile shaders in a debug build.
    pub(crate) fn open(
        render_context: Arc<RenderContext>,
        project_path: PathBuf,
        initial_render_size: (u32, u32),
        remote: Option<RemoteConfig>,
        headless: bool,
    ) -> Result<Box<Self>, BoxedError> {
        let assets = project_path.join("assets");
        let files = AssetFiles::folders(&assets, &engine_assets_directory())?;
        let registries = Registries::new(render_context, files)?;
        let mut game = GameContext::new(registries.clone());
        if !headless {
            game.audio = AudioOutput::open();
        }
        let background = Background::new();
        let mut project =
            ProjectManager::new(registries, project_path.clone(), background.clone())?;
        if !project.load_existing_assemblies(&mut game.scenes) {
            project.build_assemblies();
        }
        let remote = match remote.map(RemoteServer::start).transpose() {
            Ok(server) => server.map(|server| EditorRemote::new(RemoteRuntime::new(server))),
            Err(error) if headless => {
                return Err(format!("remote control did not start: {error}").into())
            }
            Err(error) => {
                log::error!("Failed to start remote control server: {error}");
                None
            }
        };
        Ok(Self::new(
            game,
            initial_render_size,
            project_path,
            project,
            background,
            remote,
            headless,
        )?)
    }

    /// The state of an open `project`, editing the scene in `game`.
    pub(crate) fn new(
        game: GameContext,
        initial_render_size: (u32, u32),
        project_path: PathBuf,
        project: ProjectManager,
        background: Shared<Background>,
        remote: Option<EditorRemote>,
        headless: bool,
    ) -> Result<Box<Self>, SceneRendererError> {
        let asset_context = game.registries.clone();
        let inspector_registry = InspectorRegistry::new(&asset_context.types());
        let asset_openers = AssetOpenerRegistry::new(&asset_context.types());
        let scene_renderer = SceneRenderer::new(
            &asset_context,
            SceneRendererOptions {
                grid: true,
                samples: 1,
                shadows: true,
                profile_name: "Scene view",
                ..Default::default()
            },
            initial_render_size,
        )?;
        let game_renderer = SceneRenderer::new(
            &asset_context,
            SceneRendererOptions {
                shadows: true,
                profile_name: "Game view",
                ..Default::default()
            },
            initial_render_size,
        )?;
        let draws = DrawCollection::new(&asset_context)?;
        drop(asset_context);
        let thumbnails = ThumbnailService::default();
        let scene_document = if headless {
            SceneDocument::without_recovery()
        } else {
            SceneDocument::new(&project_path).with_thumbnails(thumbnails.handle())
        };
        let pinned_components = PinnedComponents::new(project.current_project().clone());
        let mut session =
            EditorSession::new(game, scene_document, project_path, background, project);
        session.headless = headless;
        session.game.resources.waits_for_background_work = headless;
        Ok(Box::new(Self {
            remote,
            shutdown_requested: false,
            session,
            view: EditorViewState {
                gbuffer_view: None,
                scene_renderer,
                game_renderer,
                draws,
                layouts: Default::default(),
                physics_debug_pipeline: DebugRenderPipeline::new(
                    Default::default(),
                    Default::default(),
                ),
                camera: Default::default(),
                game_aspect: None,
                hovered_game_object: None,
                viewport_size: Default::default(),
                viewport_response: Default::default(),
                game_response: Default::default(),
                game_size: Default::default(),
                gizmo_modes: GizmoMode::all_translate(),
                gizmo_orientation: GizmoOrientation::Global,
                snaps: false,
                preview_particles: true,
                gizmos: GizmoCategories::ALL,
                audio_preview: None,
                inspector_rect: None,
                active_scene: Default::default(),
                window_title: String::new(),
                typing_in_ui: false,
            },
            inspector_registry,
            asset_openers,
            thumbnails,
            pinned_components,
            requested_actions: Vec::new(),
            pick_file: FileDialog::show,
            file_dialog: None,
            build_assemblies: |project| {
                project.build_assemblies();
            },
            open_folder: |folder| open::that_detached(folder),
        }))
    }
}

/// Whether a pointer press at `press` may start an edit outside the inspector
/// drawn at `inspector_rect`, so pending inspector edits must be committed
/// first.
fn press_ends_inspector_edits(
    press: Option<egui::Pos2>,
    inspector_rect: Option<egui::Rect>,
) -> bool {
    match (press, inspector_rect) {
        (Some(press), Some(rect)) => !rect.contains(press),
        _ => true,
    }
}

impl EditorAppState {
    /// Starts a frame: loads a finished assembly build, runs the remote
    /// commands that arrived and renders the views. The host without a window
    /// advances time itself, once those commands have run.
    pub(crate) fn begin_frame(&mut self, ctx: &egui::Context) {
        {
            profile_scope!("Load completed build");
            self.load_completed_build();
        }
        if !self.session.headless {
            self.session.game.resources.time.update_time();
        }
        self.view.game_response = None;
        self.view.viewport_response = None;
        self.view.typing_in_ui = false;
        {
            profile_scope!("Remote commands");
            self.remote_update_begin(ctx);
        }
        self.flush_inspector_edits_on_press(ctx);
        {
            profile_scope!("Render views");
            let has_game_view = self.render_views(ctx);
            let game = &self.session.game;
            let counts = has_game_view.then(|| self.view.game_renderer.render_counts());
            record_frame_counters(
                game.registries.render_context(),
                game.scenes.simulation_scene(),
                &game.particles,
                counts.flatten(),
            );
        }
    }

    /// Ends a frame: applies the deletes it queued, updates the scene
    /// document, reloads changed assets and answers the remote commands that
    /// were waiting for the frame. `simulated` is what [`Self::update_game`]
    /// returned.
    pub(crate) fn end_frame(&mut self, simulated: bool) {
        commands::flush_deletes(&mut self.session);
        self.session.game.scenes.current_scene_mut().flush_deletes();
        {
            profile_scope!("Scene document");
            self.session.update_scene_document();
        }
        {
            profile_scope!("Reload assets");
            self.session.game.registries.assets().reload_assets();
        }
        self.remote_update_end(simulated);
    }

    /// Commits the pending inspector edits when a press lands outside the
    /// inspector. Such a press starts any edit another panel makes (hierarchy,
    /// gizmo, menus) and ends a pending text-field session, so the session's
    /// undo step is committed before that panel writes the scene. Presses
    /// inside the inspector, such as moving the caret, are left to the
    /// inspector's own drag and focus tracking.
    fn flush_inspector_edits_on_press(&mut self, ctx: &egui::Context) {
        let press = ctx.input(|input| {
            input
                .pointer
                .any_pressed()
                .then(|| input.pointer.interact_pos())
        });
        let inspector_rect = self.view.inspector_rect.take();
        if let Some(press) = press {
            if press_ends_inspector_edits(press, inspector_rect) {
                self.session.flush_pending_inspector_value_edits();
            }
        }
    }

    /// Loads the assembly a finished background build reported, if any.
    pub(crate) fn load_completed_build(&mut self) {
        let Some(load) = self.session.project.completed_build() else {
            return;
        };
        // The load rebuilds every open scene, so commit the inspector's
        // pending edits first and take its baselines again afterwards.
        self.session.refresh_inspector_baselines();
        // A thumbnail worker's scene is not one the load can suspend, so no
        // such job may hold one while the assembly is replaced.
        let _scene_thumbnails_paused = self.thumbnails.pause_scene_jobs();
        // Resolved effects and the project's post-process passes may have
        // project-defined vtables. Drop them before the reload replaces their
        // types.
        self.view.scene_renderer.clear_post_process_settings();
        self.view.game_renderer.clear_post_process_settings();
        self.view.draws.clear_post_process_volumes();
        let EditorSession { project, game, .. } = &mut self.session;
        project.load_build(load, &mut game.scenes);
    }

    /// Runs one frame of the game and finishes the Scene view. Returns whether the simulation
    /// was running when the frame's update began.
    pub(crate) fn update_game(&mut self, ctx: &egui::Context) -> bool {
        let simulated = self.session.game.scenes.is_simulating();
        {
            profile_scope!("Game update");
            self.update_scene(ctx);
        }
        {
            profile_scope!("Scene view finalize");
            self.view.scene_renderer.finalize_scene();
        }
        simulated
    }

    fn update_scene(&mut self, ctx: &egui::Context) {
        let preview_particles = self.view.preview_particles;
        let target = UpdatedScene::Editor { preview_particles };
        self.session.game.prepare_scene(target);
        let is_active = self.is_game_focused() && self.view.game_response.is_some();
        let input = Input::from_ctx(
            ctx,
            self.view.game_response.as_ref(),
            &mut self.session.game.resources.input,
            is_active,
        );
        for command in self.session.game.update_scene(target, &input) {
            match command {
                // A game's Quit, such as its main menu's, leaves play as the
                // top bar's Stop does.
                HostCommand::Quit => {
                    if self.session.game.scenes.is_simulating() {
                        log::info!("Game requested quit; stopping scene simulation");
                        self.session.game.scenes.stop_simulation();
                    }
                }
                // The game has a panel and no window of its own.
                HostCommand::Fullscreen(_) => {}
            }
        }
        let input = &mut self.session.game.resources.input;
        input.apply_mouse_capture(ctx, is_active);
        let preview = self.view.audio_preview.take();
        self.session.game.audio.set_preview(preview);
        self.session.game.update_audio(target, AudioHold::Nothing);
    }

    /// Whether input reaches the game: while the Game tab holds the cursor,
    /// or always without a window, where nothing else takes it.
    pub(crate) fn is_game_focused(&self) -> bool {
        self.session.headless || self.session.cursor_grabbed
    }

    /// Starts or resumes simulation as the top bar's play button does: the
    /// project's runtime window sets the game aspect, and a fresh simulation
    /// runs the scene open in the editor.
    pub(crate) fn start_simulation(&mut self) -> Result<(), String> {
        self.start_simulation_of(None)
    }

    /// Starts simulation as [`Self::start_simulation`] does, running `scene`
    /// instead of the open scene on a fresh start.
    pub(crate) fn start_simulation_of(&mut self, scene: Option<PathBuf>) -> Result<(), String> {
        if self.session.prefab_mode.is_open() {
            return Err(prefab_mode::PLAY_IN_PREFAB_MODE.into());
        }
        self.session.refresh_inspector_baselines();
        let window_size = self
            .session
            .project
            .runtime_settings()
            .window
            .non_zero_size();
        self.view.game_aspect = game_aspect_for_start(
            &self.session.game.scenes,
            self.view.game_aspect,
            window_size,
        );
        let EditorSession { project, game, .. } = &mut self.session;
        if !game.scenes.has_simulation_scene() {
            // No frame may have run since the last play stopped, so end what
            // it left playing.
            let target = UpdatedScene::Editor {
                preview_particles: false,
            };
            game.update_audio(target, AudioHold::Nothing);
            game.resources.audio.volumes = project.runtime_settings().volume.into();
            game.resources.audio.device = None;
        }
        match project.start_simulation(&mut game.scenes, scene) {
            Ok(Some(path)) => log::info!("Loaded scene for simulation: {}", path.display()),
            Ok(None) => {}
            Err(error) => return Err(format!("Failed to load the scene to simulate: {error}")),
        }
        self.session.game.scenes.start_simulation();
        Ok(())
    }

    /// Renders the Scene view of the scene as it is now, up to
    /// [`SceneRenderer::finalize_scene`]. The draws it collects are the Game
    /// view's too, as both show the same scene.
    pub(crate) fn render_scene_view(&mut self, ctx: &egui::Context) {
        let Self { session, view, .. } = self;
        let EditorSession {
            game: GameContext {
                scenes, particles, ..
            },
            selection,
            prefab_mode,
            headless,
            ..
        } = session;
        let EditorViewState {
            scene_renderer,
            draws,
            physics_debug_pipeline,
            game_size,
            gbuffer_view,
            gizmos: gizmo_categories,
            camera: EditorCamera {
                camera, transform, ..
            },
            viewport_size,
            hovered_game_object,
            ..
        } = view;

        let (width, height) = Self::physical_size(ctx, *viewport_size);
        if width != 0 && height != 0 {
            scene_renderer.resize_textures(width, height);
            camera.aspect = width as f32 / height as f32;
        }
        camera.update_projection();
        camera.clear_color = prefab_mode.scene_view_backdrop();
        let game_view_size = Self::physical_size(ctx, *game_size);
        let selected = selection.first(SelectionType::GameObject);
        let gizmos = GizmoOptions {
            game_view_aspect: Self::has_renderable_size(game_view_size.0, game_view_size.1)
                .then(|| game_view_size.0 as f32 / game_view_size.1 as f32),
            selected,
            categories: *gizmo_categories,
        };
        scene_renderer.set_hovered_game_object(*hovered_game_object);
        scene_renderer.set_selected_game_object(selected);

        // A headless editor renders once per capture, so the mesh must be there.
        scenes
            .simulation_scene_mut()
            .preview_nav_mesh(gizmos.selected, *headless);
        let scene = scenes.simulation_scene();
        let particles = Some(&*particles);
        {
            profile_scope!("Draw collection");
            if scenes.has_simulation_scene() {
                draws.collect(scene);
            } else {
                draws.collect_while_editing(scene);
            }
        }
        scene_renderer.render_scene_with(
            draws,
            &SceneView {
                environment: prefab_mode.scene_view_environment(),
                gizmos: (gizmos.categories != GizmoCategories::NONE).then_some(gizmos),
                gbuffer_view: *gbuffer_view,
                ..SceneView::new(camera, transform)
            },
            scene,
            particles,
            Some(physics_debug_pipeline),
        );
    }

    /// Renders the Scene view and the Game view. Returns whether the frame has a
    /// Game view: a scene without a camera, or a Game panel not shown yet, has none.
    fn render_views(&mut self, ctx: &egui::Context) -> bool {
        self.render_scene_view(ctx);
        let Self { session, view, .. } = self;
        let GameContext {
            registries,
            scenes,
            particles,
            ..
        } = &session.game;
        let EditorViewState {
            game_renderer,
            draws,
            game_size,
            ..
        } = view;
        let render_context = registries.render_context();
        let scene = scenes.simulation_scene();
        if scene.main_camera().is_some() {
            let size = Self::physical_size(ctx, *game_size);
            if !Self::has_renderable_size(size.0, size.1) {
                let mut encoder = render_context.device().create_command_encoder(
                    &wgpu::CommandEncoderDescriptor {
                        label: Some("Scene Renderer Encoder"),
                    },
                );
                encoder.clear_texture(&game_renderer.scene_texture().texture, &Default::default());
                render_context.queue().submit(Some(encoder.finish()));
                return false;
            }
            Self::render_game_view(game_renderer, draws, scene, Some(particles), size, true)
        } else {
            let device = render_context.device();
            let queue = render_context.queue();
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
            encoder.clear_texture(&game_renderer.scene_texture().texture, &Default::default());
            queue.submit(Some(encoder.finish()));
            false
        }
    }

    /// Renders `scene` from its main camera into `game_renderer` at
    /// `width` x `height` physical pixels, drawing the draws `draws`
    /// collected from it. `continuous` is [`SceneView::continuous`]: true
    /// where every frame renders the view, false for a single capture.
    /// Returns `false`, rendering nothing, when the scene has no main camera.
    pub(crate) fn render_game_view(
        game_renderer: &mut SceneRenderer,
        draws: &DrawCollection,
        scene: &Scene,
        particles: Option<&ParticleSimulation>,
        (width, height): (u32, u32),
        continuous: bool,
    ) -> bool {
        let Some((node, c)) = scene.main_camera() else {
            return false;
        };
        game_renderer.resize_textures(width, height);
        let transform = scene.world_transform(node);
        let camera = c.camera(width as f32 / height as f32);
        game_renderer.render_scene_with(
            draws,
            &SceneView {
                continuous,
                ..SceneView::new(&camera, &transform)
            },
            scene,
            particles,
            None,
        );
        game_renderer.finalize_scene();
        true
    }

    /// The pixels of an image that is `size` points large.
    pub(crate) fn physical_size(ctx: &egui::Context, size: Vec2) -> (u32, u32) {
        let pixels = (size * ctx.pixels_per_point()).round();
        (pixels.x as u32, pixels.y as u32)
    }

    fn has_renderable_size(width: u32, height: u32) -> bool {
        width != 0 && height != 0
    }
}

/// A new play session adopts the project's window aspect. Resuming or
/// stepping its existing play copy keeps the user's Game tab selection.
fn game_aspect_for_start(
    scenes: &SceneManager,
    selected: Option<(u32, u32)>,
    project_size: Option<(u32, u32)>,
) -> Option<(u32, u32)> {
    if scenes.has_simulation_scene() {
        selected
    } else {
        project_size.or(selected)
    }
}

#[cfg(test)]
pub(crate) mod tests;
