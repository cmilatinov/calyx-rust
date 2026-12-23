use crate::context::{GameContext, UpdatedScene};
use crate::error::DynError;
use crate::input::{GamepadReader, Input};
use crate::logging::{log_panics, DefaultLogger, Log};
use crate::plugin::PluginMain;
use crate::profiler;
use crate::reflect::type_registry::reflected_crates;
use crate::registries::Registries;
use crate::render::{SceneRenderer, SceneRendererOptions, SceneView};
use crate::runtime::{
    console, initial_render_size, player_icon, set_window_icons, wgpu_configuration, FrameCounter,
    HostCommand,
};
use crate::scene::{Scene, SceneHud};
use crate::steam::Steam;
use calyx_project::package::{running_package, BuildKind, PackageManifest};
use calyx_project::Project;
use eframe::{Frame, NativeOptions};
use egui::load::SizedTexture;
use egui::{Context, Direction, Image, ImageSource, InnerResponse, Layout, Rect, Sense};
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
    game: GameContext,
    renderer: SceneRenderer,
    hud: SceneHud,
    gamepads: GamepadReader,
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
        plugin_main: PluginMain,
        steam: Steam,
        log: Log<DefaultLogger>,
    ) -> Result<Self, Box<DynError>> {
        let startup_scene = player_scene(project, std::env::var_os(SCENE_ENV).as_deref())
            .ok_or("the project does not configure a startup scene")?;
        if let Some(render_state) = &cc.wgpu_render_state {
            profiler::gpu::install(&render_state.device, &render_state.queue);
        }
        if std::env::var_os(PROFILE_ENV).is_some() {
            profiler::set_capture(true);
        }
        let assets = Registries::new(cc, project.assets_directory())?;
        assets.reload_types(|types| plugin_main(types));
        let mut game = GameContext::new(assets.clone());
        game.resources.steam = steam;
        let scene = assets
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
        Ok(Self {
            game,
            renderer: SceneRenderer::new(
                &assets,
                renderer_options(),
                initial_render_size(&cc.egui_ctx),
            )?,
            hud: SceneHud::default(),
            gamepads: GamepadReader::new(),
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
        self.game.resources.steam.run_callbacks();
        self.game.update();

        let texture_id = self
            .renderer
            .scene_texture_handle()
            .map(|handle| handle.id())
            .expect("invalid or missing scene texture");
        let mut rect = Rect::ZERO;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let InnerResponse {
                    inner: response, ..
                } = ui.with_layout(
                    Layout::centered_and_justified(Direction::LeftToRight),
                    |ui| {
                        ui.add(
                            Image::new(ImageSource::Texture(SizedTexture {
                                id: texture_id,
                                size: ui.available_size(),
                            }))
                            .sense(Sense::click_and_drag()),
                        )
                    },
                );
                rect = response.rect;

                // Update gameplay before painting the HUD, so the HUD shows
                // this frame's state. Its clicks reach the next update.
                self.game.resources.input.set_gamepad(self.gamepads.read());
                let input = Input::from_ctx(
                    ui.ctx(),
                    Some(&response),
                    &mut self.game.resources.input,
                    true,
                );
                self.game.prepare_scene(UpdatedScene::Current);
                for command in self.game.update_scene(UpdatedScene::Current, &input) {
                    match command {
                        HostCommand::Quit => {
                            log::info!("Game requested quit; closing the player");
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                }
                let hud_input = self
                    .game
                    .resources
                    .input
                    .hud_input(SceneHud::input(ui.ctx()));
                let hud_events = self.hud.paint(
                    self.game.scenes.current_scene(),
                    ui.painter(),
                    rect,
                    hud_input,
                );
                self.game.resources.input.set_hud_events(hud_events);
            });

        {
            let GameApp { game, renderer, .. } = self;
            let scene = game.scenes.current_scene();
            let (width, height) = Self::physical_size(ctx, &rect);
            if width != 0 && height != 0 {
                renderer.resize_textures(width, height);
                if self.render_size != (width, height) {
                    self.render_size = (width, height);
                    log::info!("Rendering the game at {width}x{height}");
                }
            }
            if let Some((game_object, c_camera)) = scene.main_camera() {
                let transform = scene.world_transform(game_object);

                let camera = c_camera.camera(rect.aspect_ratio());
                renderer.render_scene_base(
                    &SceneView::new(&camera, &transform),
                    scene,
                    Some(&game.particles),
                    None,
                );
                renderer.finalize_scene();
            }
        }

        self.frame_counter.tick(&self.game.resources.time);

        // ctx.grab_cursor(ctx.input(|input| input.focused));
        ctx.request_repaint();
    }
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
/// as `WIDTH`x`HEIGHT` (`1920x1080`), in place of the project's window size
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
/// project, its assets and the engine's assets from its own folder, where it
/// also writes its log. The linked project's `plugin_main` registers its
/// component types before the startup scene is loaded. The player
/// owns the window and event loop until it closes.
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
    console::open(build);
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
        open_player(directory, plugin_main, log)
    });
    if let Err(error) = &result {
        log::error!("The player stopped with an error: {error}");
    }
    result
}

/// Opens the player's window on the project in `directory` and runs it until
/// the window closes.
fn open_player(
    directory: PathBuf,
    plugin_main: PluginMain,
    log: Log<DefaultLogger>,
) -> eframe::Result<()> {
    let project = Project::load(directory).map_err(eframe::Error::AppCreation)?;
    let icon = player_icon(&project);
    // Steam's overlay hooks the GPU device as eframe creates it, so Steam
    // starts first.
    let steam = Steam::start(project.steam_app_id());
    eframe::run_native(
        "Calyx",
        native_options(&project, icon.clone()),
        Box::new(move |cc| {
            set_window_icons(cc, &icon);
            Ok(GameApp::new(cc, &project, plugin_main, steam, log).map(Box::new)?)
        }),
    )
}

#[cfg(test)]
mod tests;
