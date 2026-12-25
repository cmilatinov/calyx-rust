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
use egui::{include_image, Button, CornerRadius, ImageSource, Response, Sense, Ui, Vec2};
use egui::{Align, Layout};
use egui::{Frame, Margin, Shadow};
use egui_tiles::{Container, Linear, LinearDir, Tiles, Tree};
use num_traits::FromPrimitive;

use self::app_state::EditorAppState;
use self::asset_open::SceneOpenTarget;
use self::package_dialog::PackageDialog;
use self::panel::*;
use self::project_manager::ProjectManager;
use self::project_settings::ProjectSettingsWindow;
// The inspector's list-edit tests patch values the way undo does.
#[cfg(test)]
use self::scene_document::set_json_value;
use self::selection::{Selection, SelectionType};
use self::task_id::TaskId;

mod app_state;
mod asset_open;
mod background;
mod camera;
mod commands;
mod entry;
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

pub use self::entry::{run, run_from_args};

/// What the editor's integration tests use from the library.
pub mod test_support {
    pub use crate::project_manager::cargo_build_args as project_assembly_build_args;
}

pub(crate) const BASE_FONT_SIZE: f32 = 16.0;

/// The editor's window: the panels, menus, dialogs and prompts around the
/// [`EditorAppState`] it runs.
pub struct EditorApp {
    frame_counter: FrameCounter,
    tree: Tree<PanelId>,
    panels: Panels,
    gamepads: GamepadReader,
    /// The Project Settings window, while it is open.
    project_settings: Option<ProjectSettingsWindow>,
    /// The Package Game dialog and the package it makes, kept while closed.
    package_dialog: PackageDialog,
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
        let package_dialog =
            PackageDialog::new(cc.storage, state.session.project.current_project());
        Ok(Self {
            frame_counter: FrameCounter::default(),
            tree,
            panels,
            gamepads: GamepadReader::new(),
            project_settings: None,
            package_dialog,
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
        {
            profile_scope!("Menu bar");
            self.menu_bar(ctx);
            prefab_mode::show_banner(ctx, &mut self.state.session);
        }

        egui::CentralPanel::default()
            .frame(Frame {
                inner_margin: Margin::ZERO,
                outer_margin: Margin::ZERO,
                corner_radius: CornerRadius::ZERO,
                shadow: Shadow::NONE,
                fill: Default::default(),
                stroke: Default::default(),
            })
            .show(ctx, |ui| {
                profile_scope!("Panels");
                if let Some(panel) = self.state.session.take_focus_request() {
                    self.tree.make_active(
                        |_, tile| matches!(tile, egui_tiles::Tile::Pane(pane) if *pane == panel),
                    );
                }
                let Self { panels, state, .. } = self;
                let mut panel_manager = PanelManager { panels, state };
                self.tree.ui(&mut panel_manager, ui);
            });
        self.edit_shortcuts(ctx);
        self.show_project_settings(ctx);
        self.package_dialog.show(ctx, &mut self.state.session);

        self.status_bar(ctx);

        let gamepad = self.gamepads.read();
        self.state.session.game.resources.input.set_gamepad(gamepad);
        let simulated = self.state.update_game(ctx);
        self.update_window_title(ctx);
        self.state.session.show_scene_recovery_prompt(ctx);
        prefab_mode::show_unsaved_changes_prompt(ctx, &mut self.state.session);
        asset_open::show_unsaved_scene_prompt(ctx, &mut self.state);

        self.frame_counter
            .tick(&self.state.session.game.resources.time);

        self.state.end_frame(simulated);
        ctx.request_repaint();
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.state.remote_raw_input_hook(raw_input);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.package_dialog.store_options(storage);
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

impl EditorApp {
    fn file_menu(&mut self, ui: &mut Ui) {
        ui.menu_button("File", |ui| {
            let prefab_open = self.state.session.prefab_mode.is_open();
            let new_response = ui
                .add_enabled(!prefab_open, Button::new("New"))
                .on_disabled_hover_text(prefab_mode::CLOSE_PREFAB_FIRST);
            if new_response.clicked() {
                self.new_interaction();
                ui.close_menu();
            }
            let in_play_mode = self.state.session.game.scenes.has_simulation_scene();
            let open_response = ui
                .add_enabled(
                    !prefab_open && !in_play_mode && self.state.session.assemblies_loaded(),
                    Button::new("Open"),
                )
                .on_disabled_hover_text(if prefab_open {
                    prefab_mode::CLOSE_PREFAB_FIRST
                } else if in_play_mode {
                    asset_open::OPEN_DURING_PLAY
                } else {
                    "Build project assemblies before opening scenes"
                });
            if open_response.clicked() {
                self.open_interaction();
                ui.close_menu();
            }
            if ui.button("Save").clicked() {
                // A failed save is logged where it fails.
                let _ = self.state.session.save_open(Self::pick_scene_save_file);
                ui.close_menu();
            }
            let save_as_response = ui
                .add_enabled(!prefab_open, Button::new("Save As"))
                .on_disabled_hover_text("A prefab saves to its own asset file");
            if save_as_response.clicked() {
                if let Some(file) = Self::pick_scene_save_file() {
                    let _ = self.state.session.save_current_scene(file);
                }
                ui.close_menu();
            }
            if prefab_open {
                ui.separator();
                if ui.button("Close Prefab").clicked() {
                    self.state.session.request_prefab_close();
                    ui.close_menu();
                }
            }
            ui.separator();
            if ui.button("Package Game").clicked() {
                let project = self.state.session.project.current_project();
                if let Err(error) = self.package_dialog.open(project) {
                    log::error!("Failed to open the package dialog: {error}");
                }
                ui.close_menu();
            }
        });
    }

    fn edit_menu(&mut self, ui: &mut Ui) {
        ui.menu_button("Edit", |ui| {
            if ui
                .add_enabled(
                    self.state.session.can_undo_scene_edit(),
                    Button::new("Undo"),
                )
                .clicked()
            {
                self.state.session.undo_scene_edit();
                ui.close_menu();
            }
            if ui
                .add_enabled(
                    self.state.session.can_redo_scene_edit(),
                    Button::new("Redo"),
                )
                .clicked()
            {
                self.state.session.redo_scene_edit();
                ui.close_menu();
            }
            ui.separator();
            let unavailable = prefab_instances::update_unavailable_reason(&self.state.session);
            let update_response = ui
                .add_enabled(
                    unavailable.is_none(),
                    Button::new("Update Prefab Instances"),
                )
                .on_hover_text("Update every prefab instance in the scene from its saved prefab")
                .on_disabled_hover_text(unavailable.unwrap_or_default());
            if update_response.clicked() {
                if let Err(error) = self.state.session.update_prefab_instances(None) {
                    log::error!("{error}");
                }
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Project Settings").clicked() {
                self.open_project_settings();
                ui.close_menu();
            }
        });
    }

    /// Opens the Project Settings window, unless it is open already.
    fn open_project_settings(&mut self) {
        if self.project_settings.is_some() {
            return;
        }
        match ProjectSettingsWindow::open(self.state.session.project.current_project()) {
            Ok(window) => self.project_settings = Some(window),
            Err(error) => log::error!("Failed to open the project settings: {error}"),
        }
    }

    fn show_project_settings(&mut self, ctx: &egui::Context) {
        let project = self.state.session.project.current_project();
        if let Some(window) = &mut self.project_settings {
            if !window.show(ctx, project) {
                self.project_settings = None;
            }
        }
    }

    fn tools_menu(&mut self, ui: &mut Ui) {
        ui.menu_button("Tools", |ui| {
            if ui.button("Invalidate Thumbnail Cache").clicked() {
                self.state.thumbnails.invalidate_cache();
                log::info!("Queued thumbnail cache invalidation");
                ui.close_menu();
            }
        });
    }

    fn new_interaction(&mut self) {
        self.state.session.new_scene_from_default();
    }

    fn open_interaction(&mut self) {
        let Some(file) = Self::pick_scene_open_file() else {
            return;
        };
        self.state
            .session
            .request_scene_open(SceneOpenTarget::File(file));
    }

    fn pick_scene_open_file() -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_file_name(".cxscene")
            .add_filter("Calyx Scene", &["cxscene"])
            .pick_file()
    }

    fn pick_scene_save_file() -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_file_name(".cxscene")
            .add_filter("Calyx Scene", &["cxscene"])
            .save_file()
    }

    fn icon_button(ui: &mut Ui, source: ImageSource) -> Response {
        let image =
            egui::Image::new(source).fit_to_exact_size(Vec2::new(BASE_FONT_SIZE, BASE_FONT_SIZE));
        ui.add(
            Button::image(image)
                .corner_radius(CornerRadius::ZERO)
                .sense(Sense::click()),
        )
    }

    fn menu_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("menu_bar").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                self.file_menu(ui);
                self.edit_menu(ui);
                self.tools_menu(ui);

                if Self::icon_button(
                    ui,
                    include_image!("../../../resources/icons/compile_dark.png"),
                )
                .clicked()
                {
                    log::info!("Queued project assembly build");
                    self.state.session.project.build_assemblies();
                }

                let is_simulating = self.is_simulating();
                let prefab_open = self.state.session.prefab_mode.is_open();
                let play_response = ui
                    .add_enabled_ui(!prefab_open, |ui| {
                        Self::icon_button(
                            ui,
                            if is_simulating {
                                include_image!("../../../resources/icons/pause_dark.png")
                            } else {
                                include_image!("../../../resources/icons/execute_dark.png")
                            },
                        )
                    })
                    .inner
                    .on_disabled_hover_text(prefab_mode::PLAY_IN_PREFAB_MODE);
                if play_response.clicked() {
                    if is_simulating {
                        log::info!(
                            "User paused scene simulation; objects={}",
                            self.state
                                .session
                                .game
                                .scenes
                                .simulation_scene()
                                .objects()
                                .count()
                        );
                        self.state.session.game.scenes.pause_simulation();
                    } else if let Err(error) = self.state.start_simulation() {
                        log::error!("{error}");
                    } else {
                        log::info!(
                            "User started scene simulation; objects={}",
                            self.state
                                .session
                                .game
                                .scenes
                                .current_scene()
                                .objects()
                                .count()
                        );
                    }
                }

                if Self::icon_button(
                    ui,
                    include_image!("../../../resources/icons/suspend_dark.png"),
                )
                .clicked()
                {
                    log::info!(
                        "User stopped scene simulation; had_simulation_scene={}",
                        self.state.session.game.scenes.has_simulation_scene()
                    );
                    self.state.session.game.scenes.stop_simulation();
                }
            });
        });
    }

    fn status_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("bottom_panel")
            .exact_height(24.0)
            .show(ctx, |ui| {
                egui::menu::bar(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let fps = self.frame_counter.fps();
                        if fps > 0 {
                            ui.label(format!("{fps}"));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let background = self.state.session.background.read();
                            if !background.task_list().is_empty() {
                                ui.add(egui::Spinner::new().size(15.0));
                            }
                            match background.task_count() {
                                0 => {}
                                1 => {
                                    let id = background.task_list().keys().next().unwrap();
                                    if let Some(task_id) = TaskId::from_isize(*id) {
                                        ui.label(task_id.message());
                                    }
                                }
                                len => {
                                    ui.label(format!("{len} tasks"));
                                }
                            }
                        });
                    });
                });
            });
    }

    fn edit_shortcuts(&mut self, ctx: &egui::Context) {
        let ctrl_shift = egui::Modifiers {
            ctrl: true,
            shift: true,
            ..Default::default()
        };
        if ctx.input_mut(|input| {
            input.consume_key(egui::Modifiers::CTRL, egui::Key::Y)
                || input.consume_key(ctrl_shift, egui::Key::Z)
        }) {
            self.state.session.redo_scene_edit();
            return;
        }
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::CTRL, egui::Key::Z)) {
            self.state.session.undo_scene_edit();
        }
    }

    fn is_simulating(&self) -> bool {
        self.state.session.game.scenes.is_simulating()
    }
}
