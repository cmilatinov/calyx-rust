mod game;
mod headless;
mod remote;

use self::game::PlayerGame;
use self::remote::PlayerRemote;
use crate::assets::{engine_assets_directory, AssetFiles};
use crate::context::GameContext;
use crate::error::{BoxedError, DynError};
use crate::logging::{log_panics, DefaultLogger, Log};
use crate::plugin::PluginMain;
use crate::profiler;
use crate::reflect::type_registry::reflected_crates;
use crate::registries::Registries;
use crate::render::{RenderContext, SceneRenderer, SceneRendererOptions, SceneView};
use crate::runtime::{
    console, initial_render_size, player_icon, set_window_icons, wgpu_configuration, FrameCounter,
};
use crate::scene::Scene;
use crate::steam::Steam;
use calyx_project::package::{running_package, BuildKind, PackageManifest};
use calyx_project::Project;
use eframe::{Frame, NativeOptions};
use egui::{Context, Rect};
use egui_wgpu::wgpu;
use std::path::PathBuf;
use std::sync::Arc;
#[cfg(windows)]
use winit::platform::windows::EventLoopBuilderExtWindows;
// winit's default features enable X11 on Linux. Dependency features are not
// exposed as cfg(feature = "...") values in this crate.
#[cfg(target_os = "linux")]
use winit::platform::x11::EventLoopBuilderExtX11;

struct GameApp {
    game: PlayerGame,
    renderer: SceneRenderer,
    frame_counter: FrameCounter,
    /// The window's inner size in physical pixels from [`WINDOW_ENV`], set
    /// on the first frame, once the display's scale is known.
    window_pixels: Option<(u32, u32)>,
    /// The render size last logged.
    render_size: (u32, u32),
    #[allow(unused)]
    log: Log<DefaultLogger>,
}

impl GameApp {
    fn new(
        cc: &eframe::CreationContext,
        project: &Project,
        files: AssetFiles,
        plugin_main: PluginMain,
        steam: Steam,
        package: Option<BuildKind>,
        log: Log<DefaultLogger>,
    ) -> Result<Self, Box<DynError>> {
        if let Some(render_state) = &cc.wgpu_render_state {
            profiler::gpu::install(&render_state.device, &render_state.queue);
        }
        if std::env::var_os(PROFILE_ENV).is_some() {
            profiler::set_capture(true);
        }
        let game = start_game(
            project,
            files,
            plugin_main,
            RenderContext::from_eframe(cc),
            steam,
        )?;
        let renderer = SceneRenderer::new(
            &game.registries,
            renderer_options(),
            initial_render_size(&cc.egui_ctx),
        )?;
        // The server starts last, so a client that reaches it finds the game
        // running.
        let project_directory = project.root_directory();
        let remote = PlayerRemote::from_env(package, project_directory.to_path_buf(), false);
        Ok(Self {
            game: PlayerGame::new(game, remote),
            renderer,
            frame_counter: FrameCounter::default(),
            window_pixels: window_pixels(std::env::var_os(WINDOW_ENV).as_deref()),
            render_size: (0, 0),
            log,
        })
    }

    fn physical_size(ctx: &Context, rect: &Rect) -> (u32, u32) {
        let pixels_per_point = ctx.pixels_per_point();
        (
            (pixels_per_point * rect.width()) as u32,
            (pixels_per_point * rect.height()) as u32,
        )
    }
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

/// Loads the game of `project`, whose assets are in `files`, with the types
/// `plugin_main` registers, and starts the scene the player opens.
fn start_game(
    project: &Project,
    files: AssetFiles,
    plugin_main: PluginMain,
    render_context: RenderContext,
    steam: Steam,
) -> Result<GameContext, Box<DynError>> {
    let startup_scene = player_scene(project, std::env::var_os(SCENE_ENV).as_deref())
        .ok_or("the project does not configure a startup scene")?;
    let startup_scene = files.project_file(project, &startup_scene);
    let registries = Registries::new(Arc::new(render_context), files)?;
    registries.reload_types(|types| plugin_main(types));
    let mut game = GameContext::new(registries.clone());
    game.resources.steam = steam;
    let scene = registries
        .assets()
        .load_by_path::<Scene>(&startup_scene)
        .map_err(|error| {
            format!(
                "Failed to load startup scene '{}': {error}",
                startup_scene.display()
            )
        })?;
    game.scenes.load_scene(scene.readonly());
    game.scenes.current_scene_mut().start();
    Ok(game)
}

impl eframe::App for GameApp {
    fn update(&mut self, ctx: &Context, _frame: &mut Frame) {
        profiler::new_frame();
        log_profile();
        crate::profile_scope!("Player update");
        profiler::time_ui_pass(ctx);
        if let Some((width, height)) = self.window_pixels.take() {
            let pixels_per_point = ctx.pixels_per_point();
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                width as f32 / pixels_per_point,
                height as f32 / pixels_per_point,
            )));
        }
        let texture_id = self
            .renderer
            .scene_ui_texture_id()
            .expect("invalid or missing scene texture");
        self.game.run_commands(ctx);
        let rect = self.game.update(ctx, texture_id);
        if self.game.quit_requested() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        {
            let GameApp { game, renderer, .. } = self;
            let game = game.context();
            let (width, height) = Self::physical_size(ctx, &rect);
            if width != 0 && height != 0 {
                render_game(renderer, game, (width, height));
                if self.render_size != (width, height) {
                    self.render_size = (width, height);
                    log::info!("Rendering the game at {width}x{height}");
                }
            }
        }

        self.frame_counter.tick(&self.game.context().resources.time);

        // ctx.grab_cursor(ctx.input(|input| input.focused));
        ctx.request_repaint();
    }

    fn raw_input_hook(&mut self, _ctx: &Context, raw_input: &mut egui::RawInput) {
        self.game.inject_input(raw_input);
    }
}

/// Renders the game from its main camera into `renderer` at `width` x
/// `height` pixels. Returns `false`, rendering nothing, when the scene has no
/// main camera.
fn render_game(
    renderer: &mut SceneRenderer,
    game: &GameContext,
    (width, height): (u32, u32),
) -> bool {
    renderer.resize_textures(width, height);
    let scene = game.scenes.current_scene();
    let Some((game_object, camera)) = scene.main_camera() else {
        return false;
    };
    let transform = scene.world_transform(game_object);
    let camera = camera.camera(width as f32 / height as f32);
    renderer.render_scene_base(
        &SceneView::new(&camera, &transform),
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
/// as `WIDTH`x`HEIGHT` (`1920x1080`), or the size a headless player lays the
/// game out at, in place of the project's window size
/// in points, so a measurement renders the same number of pixels whatever
/// the display's scale.
const WINDOW_ENV: &str = "CALYX_WINDOW";

/// The window size `value`, the value of [`WINDOW_ENV`], names: `None`
/// unless it is two positive whole numbers joined by `x`.
fn window_pixels(value: Option<&std::ffi::OsStr>) -> Option<(u32, u32)> {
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
        // shades each pixel once and FXAA smooths the edges, so more samples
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

/// The player's log filter before the environment's: the engine and the
/// game's crates, at `debug` in a debug package and at `info` otherwise.
fn default_filter(package: Option<BuildKind>) -> String {
    let level = match package {
        Some(BuildKind::Debug) => "debug",
        Some(BuildKind::Release) | None => "info",
    };
    let directives: Vec<String> = reflected_crates()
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
    let headless = headless::requested(std::env::var_os(headless::HEADLESS_ENV).as_deref());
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
    // Steam's overlay hooks the GPU device as eframe creates it, so Steam
    // starts first.
    let steam = Steam::start(project.steam_app_id());
    eframe::run_native(
        "Calyx",
        native_options(&project, icon.clone()),
        Box::new(move |cc| {
            set_window_icons(cc, &icon);
            Ok(
                GameApp::new(cc, &project, files, plugin_main, steam, package, log)
                    .map(Box::new)?,
            )
        }),
    )
}

#[cfg(test)]
mod tests;
