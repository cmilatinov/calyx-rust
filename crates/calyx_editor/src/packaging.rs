//! Packaging the game from the editor: where and how, and how it goes.
//!
//! The release build and the zip run on the editor's background executor and
//! report back through a channel that [`Packaging::poll`] reads each frame.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

use calyx_engine::core::Shared;
use calyx_project::package::BuildKind;
use calyx_project::Project;
use serde::{Deserialize, Serialize};

use crate::packager::{default_output, package_project, Package, ALREADY_PACKAGING};
use crate::session::EditorSession;
use crate::task_id::TaskId;

mod zip_folder;

const NO_STARTUP_SCENE: &str = "Set a startup scene first. The packaged game opens on it.";

/// What the editor remembers about packaging a project on this PC, in its
/// `eframe` storage.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct PackageOptions {
    /// The folder the user chose, absolute or relative to the project.
    /// Without one the package goes to [`default_output`].
    pub(crate) output: Option<PathBuf>,
    pub(crate) build: BuildKind,
}

impl Default for PackageOptions {
    fn default() -> Self {
        Self {
            output: None,
            build: BuildKind::Release,
        }
    }
}

/// The options and the package made with them, which goes on while the settings
/// are closed.
pub(crate) struct Packaging {
    /// Where the options are stored.
    storage_key: String,
    /// The options saved last.
    pub(crate) options: PackageOptions,
    pub(crate) create_zip: bool,
    pub(crate) run: Run,
}

/// The last package the editor started.
pub(crate) enum Run {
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
pub(crate) enum Progress {
    Step(&'static str),
    Done(Result<Packaged, String>),
}

/// A finished package.
pub(crate) struct Packaged {
    pub(crate) package: Package,
    /// The zip, or why it could not be written, when one was asked for.
    pub(crate) zip: Option<Result<PathBuf, String>>,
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

impl Packaging {
    /// The packaging of `project`, with the options `storage` holds for it.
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
            run: Run::None,
        }
    }

    /// Writes the options saved last into `storage`.
    pub(crate) fn store_options(&self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, &self.storage_key, &self.options);
    }

    /// Whether a package that this editor started is being made.
    pub(crate) fn is_running(&self) -> bool {
        matches!(self.run, Run::Running { .. })
    }

    /// Forgets how the last package went, unless it still goes on.
    pub(crate) fn forget_result(&mut self) {
        if !self.is_running() {
            self.run = Run::None;
        }
    }

    /// Why the game of `project` cannot be packaged now, if it cannot.
    pub(crate) fn unavailable_reason(
        &self,
        project: &Project,
        session: &EditorSession,
    ) -> Option<&'static str> {
        if session.background.read().is_running(TaskId::Package) {
            return Some(ALREADY_PACKAGING);
        }
        let startup_scene = project.startup_scene_path();
        startup_scene.is_none().then_some(NO_STARTUP_SCENE)
    }

    /// Saves the settings that `draft` holds, then what is open, and starts the
    /// package on the background executor.
    pub(crate) fn package(
        &mut self,
        draft: &Project,
        session: &mut EditorSession,
        pick_save_file: impl FnOnce() -> Option<PathBuf>,
    ) {
        let request = match self.save(draft, session, pick_save_file) {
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

    /// Saves the settings that `draft` holds, then the open scene or prefab, which the
    /// packager reads from disk. Returns the package to make, or `None` when the open
    /// scene needed a file and `pick_save_file` chose none.
    fn save(
        &self,
        draft: &Project,
        session: &mut EditorSession,
        pick_save_file: impl FnOnce() -> Option<PathBuf>,
    ) -> Result<Option<Request>, String> {
        let project = session.project.current_project().clone();
        project
            .write()
            .save_settings(draft)
            .map_err(|error| error.to_string())?;
        if !session.save_open(pick_save_file)? {
            log::info!("Packaging cancelled: the open scene was not saved");
            return Ok(None);
        }
        let output = self.options.output.as_ref();
        Ok(Some(Request {
            project_directory: draft.root_directory().clone(),
            output: output.map(|output| draft.resolve_path(output)),
            build: self.options.build,
            create_zip: self.create_zip,
        }))
    }

    /// Takes in what the background task reported since the last frame.
    pub(crate) fn poll(&mut self) {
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

/// The default output folder relative to the project's folder, for the title,
/// executable name and build kind as edited.
pub(crate) fn default_output_in_project(project: &Project, build: BuildKind) -> String {
    let output = default_output(project, build);
    let relative = output.strip_prefix(project.root_directory());
    relative.unwrap_or(&output).display().to_string()
}

#[cfg(test)]
mod tests;
