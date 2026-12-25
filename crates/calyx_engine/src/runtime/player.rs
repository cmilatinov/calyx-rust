mod game;
mod headless;
mod overlay;
mod remote;
mod scene_assets;
mod startup;
mod switches;

use self::game::PlayerGame;
use self::overlay::{ProfilerOverlay, RenderFacts};
use self::remote::PlayerRemote;
use self::startup::{GameSource, Startup};
use self::switches::{RenderSwitches, ViewEffect};
use crate::assets::{engine_assets_directory, AssetFiles};
use crate::audio::AudioOutput;
use crate::context::GameContext;
use crate::error::{BoxedError, DynError};
use crate::logging::{log_panics, DefaultLogger, Log};
use crate::plugin::PluginMain;
use crate::profiler::{self, CaptureRequest};
use crate::reflect::type_registry::reflected_crates;
use crate::render::{RenderContext, SceneRenderer, SceneRendererOptions, SceneView};
use crate::runtime::{
    console, headless_requested, initial_render_size, physical_size, player_icon,
    record_frame_counters, set_window_icons, wgpu_configuration, FrameCounter,
};
use crate::steam::Steam;
use crate::ui::install_fonts;
use calyx_project::package::{running_package, BuildKind, PackageManifest};
use calyx_project::Project;
use eframe::{Frame, NativeOptions};
use egui::Context;
use egui_wgpu::wgpu;
use std::path::PathBuf;
use std::sync::{mpsc, Arc};
#[cfg(windows)]
use winit::platform::windows::EventLoopBuilderExtWindows;
// winit's default features enable X11 on Linux. Dependency features are not
// exposed as cfg(feature = "...") values in this crate.
#[cfg(target_os = "linux")]
use winit::platform::x11::EventLoopBuilderExtX11;

struct GameApp {
    /// The game while it loads.
    startup: Option<Startup>,
    /// The game once it has loaded.
    running: Option<RunningGame>,
    /// Steam's connection until the game takes it.
    steam: Steam,
    project_directory: PathBuf,
    package: Option<BuildKind>,
    /// Takes the error that kept the game from loading.
    failed: mpsc::Sender<Box<DynError>>,
    /// The window's inner size in physical pixels from [`WINDOW_ENV`], set
    /// on the first frame, once the display's scale is known.
    window_pixels: Option<(u32, u32)>,
    /// Keeps the profiler's capture on when [`PROFILE_ENV`] is set.
    profile: Option<CaptureRequest>,
    /// `None` in a release package.
    overlay: Option<ProfilerOverlay>,
    vertical_sync: bool,
    #[allow(unused)]
    log: Log<DefaultLogger>,
}

impl GameApp {
    fn new(
        cc: &eframe::CreationContext,
        project: &Project,
        source: GameSource,
        steam: Steam,
        package: Option<BuildKind>,
        failed: mpsc::Sender<Box<DynError>>,
        log: Log<DefaultLogger>,
    ) -> Result<Self, Box<DynError>> {
        if let Some(render_state) = &cc.wgpu_render_state {
            profiler::gpu::install(&render_state.device, &render_state.queue);
        }
        let startup = Startup::begin(
            source,
            RenderContext::from_eframe(cc),
            initial_render_size(&cc.egui_ctx),
        )?;
        Ok(Self {
            startup: Some(startup),
            running: None,
            steam,
            project_directory: project.root_directory().to_path_buf(),
            package,
            failed,
            window_pixels: window_pixels(std::env::var_os(WINDOW_ENV).as_deref()),
            profile: std::env::var_os(PROFILE_ENV).map(|_| profiler::request_capture()),
            overlay: ProfilerOverlay::for_package(package),
            vertical_sync: present_mode(std::env::var_os(VSYNC_ENV).as_deref())
                == wgpu::PresentMode::AutoVsync,
            log,
        })
    }

    /// Runs the game once it has loaded, or closes the window when it cannot
    /// load.
    fn finish_startup(&mut self, ctx: &Context) {
        if self.startup.is_some() {
            profiler::mark_scene_load();
        }
        let Some(startup) = self.startup.take_if(|startup| startup.is_finished()) else {
            return;
        };
        match startup.finish() {
            Ok((game, renderer)) => {
                let mut game = game.start(std::mem::take(&mut self.steam));
                game.audio = AudioOutput::open();
                // The server starts last, so a client that reaches it finds
                // the game running.
                let remote =
                    PlayerRemote::from_env(self.package, self.project_directory.clone(), false);
                self.running = Some(RunningGame {
                    game: PlayerGame::new(game, remote),
                    renderer,
                    frame_counter: FrameCounter::default(),
                    render_size: (0, 0),
                });
            }
            Err(error) => {
                // The receiver outlives the window.
                let _ = self.failed.send(error);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}

/// Whether a player from `package` is one for developers, who can control it from another
/// program and see its profile. A released game is not.
fn is_for_developers(package: Option<BuildKind>) -> bool {
    package != Some(BuildKind::Release)
}

/// Where the game of `project` reads its assets: from its `.cxassets` file when
/// it runs from a `package`, else from the folders of the project and the
/// engine.
fn asset_files(project: &Project, package: Option<BuildKind>) -> Result<AssetFiles, BoxedError> {
    match package {
        Some(_) => AssetFiles::of_package(project.root_directory()),
        None => AssetFiles::folders(&project.assets_directory(), &engine_assets_directory()),
    }
}

/// The game in the player's window.
struct RunningGame {
    game: PlayerGame,
    renderer: SceneRenderer,
    frame_counter: FrameCounter,
    /// The render size last logged.
    render_size: (u32, u32),
}

impl RunningGame {
    /// Runs one frame, rendered as `switches` say. The window stays plain until the scene's assets have
    /// loaded. `is_covered` tells whether the pointer is over something in front of the
    /// game.
    fn frame(&mut self, ctx: &Context, is_covered: bool, switches: &RenderSwitches) {
        let window = physical_size(ctx.screen_rect().size(), ctx.pixels_per_point());
        let size = switches.render_size(window);
        let visible = size.0 != 0 && size.1 != 0;
        if visible {
            // Resizing replaces the texture, so it comes before the frame
            // shows it.
            self.renderer.resize_textures(size.0, size.1);
        }
        let texture_id = self
            .renderer
            .scene_ui_texture_id()
            .expect("invalid or missing scene texture");
        self.game.run_commands(ctx);
        let shown = self.game.update(ctx, texture_id, is_covered);
        if self.game.quit_requested() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let rendered = shown
            && visible
            && render_game(
                &mut self.renderer,
                self.game.context(),
                size,
                true,
                switches,
            );
        if shown && visible && self.render_size != size {
            self.render_size = size;
            log::info!("Rendering the game at {}x{}", size.0, size.1);
        }
        let game = self.game.context();
        record_frame_counters(
            game.registries.render_context(),
            game.scenes.current_scene(),
            &game.particles,
            rendered.then(|| self.renderer.render_counts()).flatten(),
        );
        self.frame_counter.tick(&self.game.context().resources.time);
    }

    /// The effects that the scene has active in the last rendered view, by name.
    fn view_effects(&self) -> Vec<ViewEffect> {
        let types = self.game.context().registries.types();
        let effects = self.renderer.post_process_settings().view_effects();
        let mut effects: Vec<_> = effects
            .filter_map(|id| {
                Some(ViewEffect {
                    id,
                    name: types.display_name(id)?,
                })
            })
            .collect();
        effects.sort_by(|a, b| a.name.cmp(&b.name));
        effects
    }
}

impl eframe::App for GameApp {
    fn update(&mut self, ctx: &Context, _frame: &mut Frame) {
        profiler::new_frame();
        if self.profile.is_some() {
            log_profile();
        }
        crate::profile_scope!("Player update");
        profiler::time_ui_pass(ctx);
        if let Some((width, height)) = self.window_pixels.take() {
            let pixels_per_point = ctx.pixels_per_point();
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                width as f32 / pixels_per_point,
                height as f32 / pixels_per_point,
            )));
        }
        // A font is ready one frame after it is installed, so the HUD's go in
        // before the first frame that paints it.
        install_fonts(ctx);
        self.finish_startup(ctx);
        let overlay = self.overlay.as_ref();
        let is_covered = overlay.is_some_and(|overlay| overlay.has_pointer(ctx));
        if let Some(running) = &mut self.running {
            match overlay {
                Some(overlay) => running.frame(ctx, is_covered, overlay.switches()),
                None => running.frame(ctx, is_covered, &RenderSwitches::default()),
            }
        }
        if let Some(overlay) = &mut self.overlay {
            let running = self.running.as_ref();
            let facts = RenderFacts {
                size: running.map(|it| it.render_size).unwrap_or_default(),
                vertical_sync: self.vertical_sync,
                effects: running
                    .filter(|_| overlay.is_open())
                    .map(RunningGame::view_effects)
                    .unwrap_or_default(),
            };
            overlay.show(ctx, &facts);
        }

        // ctx.grab_cursor(ctx.input(|input| input.focused));
        ctx.request_repaint();
    }

    fn raw_input_hook(&mut self, _ctx: &Context, raw_input: &mut egui::RawInput) {
        if let Some(running) = &mut self.running {
            running.game.inject_input(raw_input);
        }
        // After the scripted input, which can use the view too.
        if let Some(overlay) = &mut self.overlay {
            overlay.take_pointer(raw_input);
        }
    }
}

/// Renders the game from its main camera into `renderer` at `width` x
/// `height` pixels. `continuous` is [`SceneView::continuous`]: true for the
/// view the player shows, false for a single capture. Of `switches` it applies those for
/// shadows and effects, since the size already has the scale in it. Returns `false`,
/// rendering nothing, when the scene has no main camera.
fn render_game(
    renderer: &mut SceneRenderer,
    game: &GameContext,
    (width, height): (u32, u32),
    continuous: bool,
    switches: &RenderSwitches,
) -> bool {
    renderer.resize_textures(width, height);
    let scene = game.scenes.current_scene();
    let Some((game_object, camera)) = scene.main_camera() else {
        return false;
    };
    let transform = scene.world_transform(game_object);
    let camera = camera.camera(width as f32 / height as f32);
    renderer.render_scene_base(
        &SceneView {
            continuous,
            shadows: switches.shadows,
            effects_off: &switches.effects_off,
            ..SceneView::new(&camera, &transform)
        },
        scene,
        Some(&game.particles),
        None,
    );
    renderer.finalize_scene();
    true
}

/// Environment variable that turns profiling on in the player, which then
/// logs a profile of the last [`PROFILE_LOG_FRAMES`] frames every as many
/// frames. A value other than `1` names a file each profile is also
/// appended to, one JSON report per line.
const PROFILE_ENV: &str = "CALYX_PROFILE";
const PROFILE_LOG_FRAMES: u64 = 600;

fn log_profile() {
    let frame = profiler::current_frame();
    if !profiler::is_capturing() || frame == 0 || !frame.is_multiple_of(PROFILE_LOG_FRAMES) {
        return;
    }
    let report = profiler::report(PROFILE_LOG_FRAMES as usize);
    let json = match serde_json::to_string(&report) {
        Ok(json) => json,
        Err(error) => {
            log::warn!("Failed to serialize the profile: {error}");
            return;
        }
    };
    log::info!("Profile of the last {} frames: {json}", report.frames);
    if let Some(path) = profile_file(std::env::var_os(PROFILE_ENV).as_deref()) {
        use std::io::Write;
        let written = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .and_then(|mut file| writeln!(file, "{json}"));
        if let Err(error) = written {
            log::warn!("Failed to write the profile to {}: {error}", path.display());
        }
    }
}

/// The file profiles are appended to: the value of [`PROFILE_ENV`], unless
/// it is `1` or empty, which only turn profiling on.
fn profile_file(value: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    value
        .filter(|value| !value.is_empty() && *value != "1")
        .map(PathBuf::from)
}

/// Environment variable naming a scene the player opens in place of the
/// project's startup scene, relative to the project directory or absolute,
/// so a scene other than the startup one can be measured in the player.
const SCENE_ENV: &str = "CALYX_SCENE";

/// Environment variable giving the window's inner size in physical pixels,
/// as `WIDTH`x`HEIGHT` (`1920x1080`), or the size of a headless
/// host's view, in place of the project's window size in points, so a
/// measurement renders the same number of pixels whatever the display's scale.
pub(super) const WINDOW_ENV: &str = "CALYX_WINDOW";

/// The window size `value`, the value of [`WINDOW_ENV`], names: `None`
/// unless it is two positive whole numbers joined by `x`.
pub(super) fn window_pixels(value: Option<&std::ffi::OsStr>) -> Option<(u32, u32)> {
    let (width, height) = value?.to_str()?.split_once(['x', 'X'])?;
    let size = (width.trim().parse().ok()?, height.trim().parse().ok()?);
    (size.0 > 0 && size.1 > 0).then_some(size)
}

/// Environment variable that, set to `0`, presents frames without waiting
/// for vertical sync, so a measured frame time is the player's own rather
/// than the display's refresh interval.
const VSYNC_ENV: &str = "CALYX_VSYNC";

/// The scene the player opens: `scene`, the value of [`SCENE_ENV`], when it
/// is set and not empty, else the project's startup scene.
fn player_scene(project: &Project, scene: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    match scene.filter(|scene| !scene.is_empty()) {
        Some(scene) => Some(project.resolve_path(scene)),
        None => project.startup_scene_path(),
    }
}

/// How the player presents frames: without vertical sync when `vsync`, the
/// value of [`VSYNC_ENV`], is `0`, else waiting for it as the editor does.
fn present_mode(vsync: Option<&std::ffi::OsStr>) -> wgpu::PresentMode {
    if vsync.is_some_and(|vsync| vsync == "0") {
        wgpu::PresentMode::AutoNoVsync
    } else {
        wgpu::PresentMode::AutoVsync
    }
}

/// How the player renders the scene: like the editor's Game panel, without
/// the editor grid.
fn renderer_options() -> SceneRendererOptions {
    SceneRendererOptions {
        // One sample, as the Game panel renders. The deferred lighting pass
        // shades each pixel once and FXAA or TAA smooths the edges, so more samples
        // only multiplied the lighting pass's writes and added a resolve.
        samples: 1,
        // Lights that cast shadows keep them in the player, as in the
        // editor's game view.
        shadows: true,
        profile_name: "Game",
        // Nothing picks objects in the player.
        object_ids: false,
        ..Default::default()
    }
}

/// Storage id the player's window and egui state persist under.
const PLAYER_APP_ID: &str = "calyx-player";

/// The player's window options: the project's title and window size, and
/// `icon`, the [`player_icon`] of the project.
fn native_options(project: &Project, icon: Arc<egui::IconData>) -> NativeOptions {
    let (width, height) = project.window().size_or_default();
    NativeOptions {
        viewport: egui::ViewportBuilder {
            // eframe restores a window saved under the app id before applying
            // `inner_size`. The editor saves its window under the default id,
            // the app name, so the player uses its own id and saves nothing.
            app_id: Some(PLAYER_APP_ID.to_string()),
            title: Some(project.title().to_owned()),
            inner_size: Some(egui::vec2(width as f32, height as f32)),
            decorations: Some(true),
            icon: Some(icon),
            ..Default::default()
        },
        // The project's window size decides the opening size, so the player
        // never saves a size that a later run would restore over it.
        persist_window: false,
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: egui_wgpu::WgpuConfiguration {
            present_mode: present_mode(std::env::var_os(VSYNC_ENV).as_deref()),
            ..wgpu_configuration()
        },
        event_loop_builder: Some(Box::new(|builder| {
            builder.with_any_thread(true);
        })),
        ..Default::default()
    }
}

/// The engine crates that declare no reflected type, which
/// [`reflected_crates`] therefore leaves out.
const UNREFLECTED_CRATES: [&str; 2] = ["calyx_render", "calyx_engine"];

/// The player's log filter before the environment's: the engine's and the
/// game's crates, at `debug` in a debug package and at `info` otherwise.
fn default_filter(package: Option<BuildKind>) -> String {
    let level = match package {
        Some(BuildKind::Debug) => "debug",
        Some(BuildKind::Release) | None => "info",
    };
    let mut crates = reflected_crates();
    crates.extend(UNREFLECTED_CRATES);
    let directives: Vec<String> = crates
        .iter()
        .map(|name| format!("{name}={level}"))
        .collect();
    directives.join(",")
}

/// Runs a project's startup scene in the standalone game player.
///
/// `project_directory` is the directory containing `project.toml`. An
/// executable with a package manifest beside it ignores it and reads the
/// project and its `.cxassets` file from its own folder, where it also writes
/// its log. The linked project's `plugin_main` registers its
/// component types before the startup scene is loaded. The player
/// owns the window and event loop until it closes. With `CALYX_HEADLESS` set
/// it opens no window, and remote commands advance the game.
pub fn run_player(
    project_directory: impl Into<PathBuf>,
    plugin_main: PluginMain,
) -> eframe::Result<()> {
    let package = running_package();
    let manifest = package.as_deref().map(PackageManifest::load).transpose();
    let build = match &manifest {
        Ok(manifest) => manifest.as_ref().map(|manifest| manifest.build),
        // The log says what is wrong with the manifest.
        Err(_) => Some(BuildKind::Release),
    };
    let headless = headless_requested();
    // A headless player must not put a window on the desktop.
    if !headless {
        console::open(build);
    }
    // Logging starts before anything that can fail, so the failure is logged.
    let log = Log::new(
        DefaultLogger::builder()
            .app_vendor("Calyx")
            .app_name("Player")
            .directory(package.clone())
            .default_filter(default_filter(build))
            .build(),
    );
    log_panics();
    let result = manifest.map_err(eframe::Error::AppCreation).and_then(|_| {
        let directory = package.unwrap_or_else(|| project_directory.into());
        if headless {
            headless::run(directory, plugin_main, build).map_err(eframe::Error::AppCreation)
        } else {
            open_player(directory, plugin_main, build, log)
        }
    });
    if let Err(error) = &result {
        log::error!("The player stopped with an error: {error}");
        // A packaged game has no console, or one that closes with it.
        if build.is_some() && !headless {
            console::show_error(&error.to_string());
        }
    }
    result
}

/// Opens the player's window on the project in `directory` and runs it until
/// the window closes. `package` is the kind of package it runs from.
fn open_player(
    directory: PathBuf,
    plugin_main: PluginMain,
    package: Option<BuildKind>,
    log: Log<DefaultLogger>,
) -> eframe::Result<()> {
    let project = Project::load(directory).map_err(eframe::Error::AppCreation)?;
    let files = asset_files(&project, package).map_err(eframe::Error::AppCreation)?;
    let icon = player_icon(&project, &files);
    let source =
        GameSource::new(&project, files, plugin_main).map_err(eframe::Error::AppCreation)?;
    // Steam's overlay hooks the GPU device as eframe creates it, so Steam
    // starts first.
    let steam = Steam::start(project.steam_app_id());
    let (failed, failure) = mpsc::channel();
    eframe::run_native(
        "Calyx",
        native_options(&project, icon.clone()),
        Box::new(move |cc| {
            set_window_icons(cc, &icon);
            let app = GameApp::new(cc, &project, source, steam, package, failed, log)?;
            Ok(Box::new(app))
        }),
    )?;
    // The window was already open when the game could not load.
    match failure.try_recv() {
        Ok(error) => Err(eframe::Error::AppCreation(error)),
        Err(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests;
