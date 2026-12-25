//! The Package Game dialog: the project's settings, where and how to package
//! the game, and how the packaging goes.
//!
//! The release build and the zip run on the editor's background executor and
//! report back through a channel the dialog reads each frame.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

use calyx_engine::core::Shared;
use calyx_project::package::BuildKind;
use calyx_project::Project;
use egui::{Align, Button, ComboBox, Grid, Layout, ScrollArea, Spinner, TextEdit, TextStyle, Ui};
use serde::{Deserialize, Serialize};

use crate::file_dialog::FileDialog;
use crate::packager::{default_output, package_project, Package, ALREADY_PACKAGING};
use crate::project_settings::{optional_path, settings_fields, LABEL_WIDTH};
use crate::session::EditorSession;
use crate::task_id::TaskId;

mod zip_folder;

const NO_STARTUP_SCENE: &str = "Set a startup scene first. The packaged game opens on it.";

/// Height an error scrolls in.
const ERROR_HEIGHT: f32 = 240.0;

/// Height the names of the assets left out scroll in.
const LEFT_OUT_HEIGHT: f32 = 160.0;

/// What the dialog remembers about a project on this PC, in the editor's
/// `eframe` storage.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct PackageOptions {
    /// The folder the user chose, absolute or relative to the project.
    /// Without one the package goes to [`default_output`].
    output: Option<PathBuf>,
    build: BuildKind,
}

impl Default for PackageOptions {
    fn default() -> Self {
        Self {
            output: None,
            build: BuildKind::Release,
        }
    }
}

/// The dialog and the package it makes. The package goes on, and its result is
/// kept, while the dialog is closed.
pub(crate) struct PackageDialog {
    /// Where the options are stored.
    storage_key: String,
    /// The options of the last package.
    options: PackageOptions,
    create_zip: bool,
    /// The fields, while the dialog is open.
    form: Option<Form>,
    run: Run,
}

/// The dialog's fields, holding the edits until Package saves them.
struct Form {
    project: Project,
    options: PackageOptions,
}

/// The last package this dialog started.
enum Run {
    None,
    Running {
        step: &'static str,
        progress: Receiver<Progress>,
    },
    /// The package could not be made, and why.
    Failed(String),
    Finished(Packaged),
}

/// What the background task reports.
enum Progress {
    Step(&'static str),
    Done(Result<Packaged, String>),
}

/// A finished package.
struct Packaged {
    package: Package,
    /// The zip, or why it could not be written, when one was asked for.
    zip: Option<Result<PathBuf, String>>,
}

/// A package to make from the project's saved files.
#[derive(Debug)]
struct Request {
    project_directory: PathBuf,
    /// The chosen folder, or `None` for the default one.
    output: Option<PathBuf>,
    build: BuildKind,
    create_zip: bool,
}

impl Request {
    /// Makes the package with `package`, blocking until it is done.
    fn run(
        self,
        package: impl FnOnce(&Path, Option<&Path>, BuildKind) -> Result<Package, String>,
        progress: &Sender<Progress>,
    ) -> Result<Packaged, String> {
        let package = package(&self.project_directory, self.output.as_deref(), self.build)?;
        let zip = self.create_zip.then(|| {
            // The receiver is gone when the editor is closing.
            let _ = progress.send(Progress::Step("Writing the zip"));
            zip_folder::zip_package(&package.folder)
        });
        Ok(Packaged { package, zip })
    }
}

/// What the user clicked.
#[derive(Default)]
struct Clicked {
    package: bool,
    close: bool,
}

impl PackageDialog {
    /// The closed dialog of `project`, with the options `storage` holds for
    /// it.
    pub(crate) fn new(storage: Option<&dyn eframe::Storage>, project: &Shared<Project>) -> Self {
        let root = project.read().root_directory().clone();
        let storage_key = format!("package {}", root.display());
        let options = storage
            .and_then(|storage| eframe::get_value(storage, &storage_key))
            .unwrap_or_default();
        Self {
            storage_key,
            options,
            create_zip: false,
            form: None,
            run: Run::None,
        }
    }

    /// Writes the options of the last package into `storage`.
    pub(crate) fn store_options(&self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, &self.storage_key, &self.options);
    }

    /// Opens the dialog, unless it is open already, showing what the
    /// project's file holds now.
    pub(crate) fn open(&mut self, project: &Shared<Project>) -> Result<(), String> {
        if self.form.is_none() {
            let root = project.read().root_directory().clone();
            self.form = Some(Form {
                project: Project::load(root).map_err(|error| error.to_string())?,
                options: self.options.clone(),
            });
        }
        Ok(())
    }

    fn close(&mut self) {
        self.form = None;
        if !matches!(self.run, Run::Running { .. }) {
            self.run = Run::None;
        }
    }

    /// Takes in the background task's reports, draws the dialog while it is
    /// open, and does what the user clicks.
    pub(crate) fn show(&mut self, ctx: &egui::Context, session: &mut EditorSession) {
        self.poll();
        let blocked = self.package_unavailable_reason(session);
        let running = matches!(self.run, Run::Running { .. });
        let Self {
            form: Some(form),
            create_zip,
            run,
            ..
        } = self
        else {
            return;
        };
        let mut open = true;
        let mut clicked = Clicked::default();
        egui::Window::new("Package Game")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.add_enabled_ui(!running, |ui| fields(ui, form, create_zip));
                // Long paths and errors wrap at the width of the fields.
                ui.set_max_width(ui.min_rect().width());
                show_run(ui, run);
                if let Some(reason) = blocked.filter(|_| !running) {
                    ui.colored_label(ui.visuals().warn_fg_color, reason);
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let close = match run {
                            Run::None => "Cancel",
                            _ => "Close",
                        };
                        clicked.close = ui.button(close).clicked();
                        clicked.package = ui
                            .add_enabled(blocked.is_none(), Button::new("Package"))
                            .clicked();
                    });
                });
            });
        if clicked.package {
            self.package(session, || FileDialog::SaveScene.show());
        }
        if clicked.close || !open {
            self.close();
        }
    }

    /// Why Package is disabled, if it is.
    fn package_unavailable_reason(&self, session: &EditorSession) -> Option<&'static str> {
        if session.background.read().is_running(TaskId::Package) {
            return Some(ALREADY_PACKAGING);
        }
        let project = &self.form.as_ref()?.project;
        project
            .startup_scene_path()
            .is_none()
            .then_some(NO_STARTUP_SCENE)
    }

    /// Saves what is open and starts the package on the background executor.
    fn package(
        &mut self,
        session: &mut EditorSession,
        pick_save_file: impl FnOnce() -> Option<PathBuf>,
    ) {
        let request = match self.save(session, pick_save_file) {
            Ok(Some(request)) => request,
            Ok(None) => return,
            Err(error) => {
                self.run = Run::Failed(error);
                return;
            }
        };
        let (sender, progress) = mpsc::channel();
        self.run = Run::Running {
            step: "Building the game, which takes minutes the first time",
            progress,
        };
        let render_context = session.game.registries.render_context().clone();
        let mut background = session.background.write();
        background.execute(TaskId::Package, move || {
            let package = |project: &Path, output: Option<&Path>, build| {
                package_project(&render_context, project, output, build)
            };
            let packaged = request.run(package, &sender);
            match &packaged {
                Ok(Packaged { package, .. }) => {
                    log::info!("Packaged the game into {}", package.folder.display())
                }
                Err(error) => log::error!("Packaging failed: {error}"),
            }
            if let Ok(Packaged {
                zip: Some(Err(error)),
                ..
            }) = &packaged
            {
                log::error!("{error}");
            }
            // The receiver is gone when the editor is closing.
            let _ = sender.send(Progress::Done(packaged));
        });
    }

    /// Saves the settings, then the open scene or prefab, which the packager
    /// reads from disk, and remembers the options. Returns the package to
    /// make, or `None` when the open scene needed a file and
    /// `pick_save_file` chose none.
    fn save(
        &mut self,
        session: &mut EditorSession,
        pick_save_file: impl FnOnce() -> Option<PathBuf>,
    ) -> Result<Option<Request>, String> {
        let form = self.form.as_ref().ok_or("The dialog is closed.")?;
        self.options = form.options.clone();
        let project = session.project.current_project().clone();
        project
            .write()
            .save_settings(&form.project)
            .map_err(|error| error.to_string())?;
        if !session.save_open(pick_save_file)? {
            log::info!("Packaging cancelled: the open scene was not saved");
            return Ok(None);
        }
        let output = form.options.output.as_ref();
        Ok(Some(Request {
            project_directory: form.project.root_directory().clone(),
            output: output.map(|output| form.project.resolve_path(output)),
            build: form.options.build,
            create_zip: self.create_zip,
        }))
    }

    /// Takes in what the background task reported since the last frame.
    fn poll(&mut self) {
        while let Run::Running { step, progress } = &mut self.run {
            self.run = match progress.try_recv() {
                Ok(Progress::Step(next)) => {
                    *step = next;
                    continue;
                }
                Ok(Progress::Done(Ok(packaged))) => Run::Finished(packaged),
                Ok(Progress::Done(Err(error))) => Run::Failed(error),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    Run::Failed("Packaging stopped early. See the editor log.".into())
                }
            };
        }
    }
}

/// The fields of the project's settings and of the package.
fn fields(ui: &mut Ui, form: &mut Form, create_zip: &mut bool) {
    let Form { project, options } = form;
    settings_fields(ui, project);
    ui.separator();
    let grid = Grid::new("package_options")
        .num_columns(2)
        .min_col_width(LABEL_WIDTH);
    grid.show(ui, |ui| {
        ui.label("Output folder");
        let hint = default_output_in_project(project, options.build);
        let root = project.root_directory();
        optional_path(ui, "Output folder", &mut options.output, &hint, || {
            rfd::FileDialog::new().set_directory(root).pick_folder()
        });
        ui.end_row();

        ui.label("Build");
        ui.horizontal(|ui| {
            ui.radio_value(&mut options.build, BuildKind::Release, "Release")
                .on_hover_text("No console, and logs at INFO");
            ui.radio_value(&mut options.build, BuildKind::Debug, "Debug")
                .on_hover_text("A console, and logs at DEBUG");
        });
        ui.end_row();

        ui.label("Target platform");
        ui.add_enabled_ui(false, |ui| {
            ComboBox::from_id_salt("target_platform")
                .selected_text("Windows")
                .show_ui(ui, |_| {});
        });
        ui.end_row();

        ui.label("");
        ui.checkbox(create_zip, "Create zip")
            .on_hover_text("Also writes the package to a zip beside its folder");
        ui.end_row();
    });
}

/// The default output folder relative to the project's folder, for the title,
/// executable name and build kind as edited.
fn default_output_in_project(project: &Project, build: BuildKind) -> String {
    let output = default_output(project, build);
    let relative = output.strip_prefix(project.root_directory());
    relative.unwrap_or(&output).display().to_string()
}

/// How the last package is going or went.
fn show_run(ui: &mut Ui, run: &Run) {
    if matches!(run, Run::None) {
        return;
    }
    ui.separator();
    match run {
        Run::None => {}
        Run::Running { step, .. } => {
            ui.horizontal(|ui| {
                ui.add(Spinner::new());
                ui.label(*step);
            });
        }
        Run::Failed(error) => {
            ui.colored_label(ui.visuals().error_fg_color, "Packaging failed");
            // Cargo prints warnings before the errors, so start at the end.
            // egui keeps the position per id, so each error has its own.
            read_only_lines(ui, error, ERROR_HEIGHT, true, error);
        }
        Run::Finished(Packaged { package, zip }) => {
            let Package { folder, left_out } = package;
            ui.label(format!("Packaged into {}", folder.display()));
            match zip {
                None => {}
                Some(Ok(zip)) => {
                    ui.label(format!("Zipped to {}", zip.display()));
                }
                Some(Err(error)) => {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
            }
            if !left_out.is_empty() {
                ui.label(match left_out.len() {
                    1 => "Left out 1 asset that nothing uses:".to_owned(),
                    count => format!("Left out {count} assets that nothing uses:"),
                })
                .on_hover_text("Add an asset that the game's code loads to Extra assets");
                read_only_lines(ui, "left out", LEFT_OUT_HEIGHT, false, &left_out.join("\n"));
            }
            if ui.button("Open folder").clicked() {
                if let Err(error) = open::that_detached(folder) {
                    log::error!("Failed to open {}: {error}", folder.display());
                }
            }
        }
    }
}

/// `text` in a field that only selects and copies, scrolling in `height` and
/// starting at the end with `from_end`.
fn read_only_lines(ui: &mut Ui, id: &str, height: f32, from_end: bool, text: &str) {
    ScrollArea::vertical()
        .id_salt(id)
        .max_height(height)
        .stick_to_bottom(from_end)
        .show(ui, |ui| {
            // Editing a `&str` only selects and copies.
            ui.add(
                TextEdit::multiline(&mut { text })
                    .font(TextStyle::Monospace)
                    .desired_rows(1)
                    .desired_width(f32::INFINITY),
            );
        });
}

#[cfg(test)]
mod tests;
