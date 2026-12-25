// wgpu's nested handle types exceed the default trait-solver depth when
// checking Send/Sync on assets and components that hold GPU resources.
#![recursion_limit = "256"]

use std::path::PathBuf;
use std::sync::Arc;

use calyx_engine::error::BoxedError;
use calyx_engine::input::GamepadReader;
use calyx_engine::logging::{DefaultLogger, Log};
use calyx_engine::remote::remote_config_from_env;
use calyx_engine::render::RenderContext;
use calyx_engine::runtime::{initial_render_size, FrameCounter};
use calyx_engine::{profile_scope, profiler};
use calyx_remote_protocol::RemoteHost;
use eframe::egui;
use egui_tiles::{Container, Linear, LinearDir, Tiles, Tree};

use self::app_state::EditorAppState;
use self::panel::*;
use self::project_manager::ProjectManager;
// The inspector's list-edit tests patch values the way undo does.
#[cfg(test)]
use self::scene_document::set_json_value;
use self::selection::{Selection, SelectionType};
use self::window::EditorWindow;

mod actions;
mod app_state;
mod asset_open;
mod background;
mod camera;
mod commands;
mod entry;
mod file_dialog;
mod headless;
mod icons;
mod package_dialog;
mod packager;
mod panel;
mod prefab_instances;
mod prefab_mode;
mod project_manager;
mod project_settings;
mod reflect_ui;
mod remote;
mod scene_autosave;
mod scene_document;
mod scene_edit;
mod scene_file;
mod scene_history;
mod selection;
mod session;
mod task_id;
mod thumbnail;
mod ui;
mod view_state;
mod widgets;
mod window;

pub use self::entry::{run, run_from_args};

/// What the editor's integration tests use from the library.
pub mod test_support {
    pub use crate::project_manager::cargo_build_args as project_assembly_build_args;
}

/// The editor's app: its window, its panels and the gamepads around the
/// [`EditorAppState`] it runs.
pub struct EditorApp {
    frame_counter: FrameCounter,
    tree: Tree<PanelId>,
    panels: Panels,
    gamepads: GamepadReader,
    window: EditorWindow,
    // Keep the state off the caller's stack while its renderers compile shaders.
    // In debug builds, moving it by value through the app constructor leaves
    // too little of the Windows main-thread stack for WGSL expression lowering.
    state: Box<EditorAppState>,
    _log: Log<DefaultLogger>,
}

impl EditorApp {
    pub fn new(
        cc: &eframe::CreationContext,
        project_path: impl Into<PathBuf>,
        log: Log<DefaultLogger>,
    ) -> Result<Self, BoxedError> {
        let tree = Self::create_tree();
        let project_path = project_path.into();
        log::info!("Starting editor for project {}", project_path.display());
        if let Some(render_state) = &cc.wgpu_render_state {
            profiler::gpu::install(&render_state.device, &render_state.queue);
        }
        Self::apply_style(cc);
        let remote = remote_config_from_env(RemoteHost::Editor, &project_path);
        let mut state = EditorAppState::open(
            Arc::new(RenderContext::from_eframe(cc)),
            project_path,
            initial_render_size(&cc.egui_ctx),
            remote,
            false,
        )?;
        state.session.game.audio.muted = stored_mute(cc.storage);
        let content_browser_root = {
            let registry = state.session.game.registries.assets();
            registry
                .asset_paths()
                .first()
                .cloned()
                .unwrap_or_else(|| registry.root_path().clone())
        };
        let panels = Panels::new(content_browser_root);
        let window = EditorWindow::new(cc.storage, &state.session);
        Ok(Self {
            frame_counter: FrameCounter::default(),
            tree,
            panels,
            gamepads: GamepadReader::new(),
            window,
            state,
            _log: log,
        })
    }

    fn apply_style(cc: &eframe::CreationContext) {
        re_ui::apply_style_and_install_loaders(&cc.egui_ctx);
        cc.egui_ctx.style_mut(|style| {
            style.spacing.text_edit_width = 150.0;
        });
    }

    fn create_tree() -> Tree<PanelId> {
        let mut tiles = Tiles::default();

        let scene_hierarchy = tiles.insert_pane(PanelId::SceneHierarchy);
        let viewport = tiles.insert_pane(PanelId::Viewport);
        let animator = tiles.insert_pane(PanelId::Animator);
        let game = tiles.insert_pane(PanelId::Game);
        let inspector = tiles.insert_pane(PanelId::Inspector);
        let content_browser = tiles.insert_pane(PanelId::ContentBrowser);
        let terminal = tiles.insert_pane(PanelId::Terminal);
        let profiler = tiles.insert_pane(PanelId::Profiler);

        let center = tiles.insert_tab_tile(vec![viewport, game, animator]);
        let bottom = tiles.insert_tab_tile(vec![content_browser, terminal, profiler]);

        let mut middle_linear = Linear::new(LinearDir::Vertical, vec![center, bottom]);
        middle_linear.shares.set_share(center, 0.75);
        middle_linear.shares.set_share(bottom, 0.25);
        let middle = tiles.insert_container(Container::Linear(middle_linear));

        let left = scene_hierarchy;
        let right = inspector;

        let mut root_linear = Linear::new(LinearDir::Horizontal, vec![left, middle, right]);
        root_linear.shares.set_share(left, 0.25);
        root_linear.shares.set_share(middle, 0.75);
        root_linear.shares.set_share(right, 0.25);
        let root = tiles.insert_container(Container::Linear(root_linear));
        Tree::new("Calyx Editor", root, tiles)
    }
}

impl eframe::App for EditorApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        profiler::new_frame();
        profile_scope!("Editor update");
        profiler::time_ui_pass(ctx);
        self.state.begin_frame(ctx);
        if std::mem::take(&mut self.state.shutdown_requested) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        {
            profile_scope!("Thumbnails");
            self.process_thumbnail_jobs(frame);
        }
        let panels = {
            profile_scope!("Window");
            self.window
                .show(ctx, &mut self.state, self.frame_counter.fps())
        };
        {
            profile_scope!("Panels");
            if let Some(panel) = self.state.session.take_focus_request() {
                self.tree.make_active(
                    |_, tile| matches!(tile, egui_tiles::Tile::Pane(pane) if *pane == panel),
                );
            }
            let place = egui::UiBuilder::new()
                .layer_id(egui::LayerId::background())
                .max_rect(panels);
            let mut ui = egui::Ui::new(ctx.clone(), egui::Id::new("panels"), place);
            ui.set_clip_rect(panels);
            let Self { panels, state, .. } = self;
            self.tree.ui(&mut PanelManager { panels, state }, &mut ui);
        }
        {
            profile_scope!("Actions");
            self.window.run_actions(ctx, &mut self.state);
        }

        let gamepad = self.gamepads.read();
        self.state.session.game.resources.input.set_gamepad(gamepad);
        let simulated = self.state.update_game(ctx);
        self.update_window_title(ctx);
        self.window.end_frame(ctx);

        self.frame_counter
            .tick(&self.state.session.game.resources.time);

        self.state.end_frame(simulated);
        ctx.request_repaint();
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.state.remote_raw_input_hook(raw_input);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.window.store_options(storage);
        store_mute(storage, self.state.session.game.audio.muted);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.state.session.shutdown_scene_document();
    }
}

impl EditorApp {
    fn process_thumbnail_jobs(&mut self, frame: &mut eframe::Frame) {
        let Some(render_state) = frame.wgpu_render_state() else {
            return;
        };
        let assemblies_loaded = self.state.session.assemblies_loaded();
        self.state
            .thumbnails
            .set_project_assemblies_loaded(assemblies_loaded);
        let asset_context = self.state.session.game.registries.clone();
        self.state.thumbnails.process(&asset_context, render_state);
    }

    fn update_window_title(&mut self, ctx: &egui::Context) {
        let scene_meta = self.state.session.game.scenes.current_scene_meta();
        self.state
            .view
            .active_scene
            .set_scene(scene_meta.asset_name.clone(), scene_meta.file.clone());

        let project_name = self.state.session.project.project_name();
        let title = self.state.view.active_scene.title(
            project_name.as_str(),
            self.state.session.prefab_mode.document_label().as_deref(),
            self.state.session.is_scene_dirty(),
        );
        if self.state.view.window_title != title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.state.view.window_title = title;
        }
    }
}
