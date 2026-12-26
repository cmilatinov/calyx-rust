//! The native file dialogs. They run beside the editor, which goes on while one is open
//! and uses the chosen file once the user answered.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::task::{Context, Poll, Waker};

use rfd::AsyncFileDialog;
use uuid::Uuid;

use crate::reflect_ui::assets::post_process_profile_inspector::NEW_PROFILE_STEM;
use crate::session::EditorSession;
use crate::EditorAppState;

/// What the editor asks a file or a folder for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FileDialog {
    /// The scene to open.
    OpenScene,
    /// Where the open scene goes.
    SaveScene,
    /// The same, before the editor opens the scene that waits on the unsaved-scene prompt.
    SaveSceneAndOpen,
    /// The same, before the editor packages the game.
    SaveSceneAndPackage,
    /// Where the object with this id goes as a prefab.
    SavePrefab(Uuid),
    /// A new material with this shader.
    SaveMaterial(Uuid),
    /// A new post-processing profile with the effects of the volume with this id.
    SaveProfile(Uuid),
    /// The icon of the game.
    Icon,
    /// The folder that packages go to.
    PackageFolder,
}

/// The file that the user chooses, or `None` when they choose none.
pub(crate) type FileAnswer = Pin<Box<dyn Future<Output = Option<PathBuf>>>>;

/// Opens a file dialog. The editor's is [`FileDialog::show`], and a test has its own.
pub(crate) type PickFile = fn(&FileDialog, &EditorSession) -> FileAnswer;

/// The file dialog that is open.
pub(crate) struct OpenFileDialog {
    dialog: FileDialog,
    /// What [`SceneDocument::opened`](crate::scene_document::SceneDocument::opened) was
    /// when it opened.
    opened: u64,
    answer: FileAnswer,
}

impl FileDialog {
    pub(crate) fn show(&self, session: &EditorSession) -> FileAnswer {
        let new = AsyncFileDialog::new;
        let scene = || {
            new()
                .set_file_name(".cxscene")
                .add_filter("Calyx Scene", &["cxscene"])
        };
        let named = |name: &str, extension| {
            new()
                .set_file_name(name)
                .add_filter(extension, &[extension])
        };
        let project = session.project.current_project().read();
        let project = project.root_directory();
        match self {
            Self::OpenScene => path_of(scene().pick_file()),
            Self::SaveScene | Self::SaveSceneAndOpen | Self::SaveSceneAndPackage => {
                path_of(scene().save_file())
            }
            Self::SavePrefab(_) => path_of(named("file_name.cxprefab", "cxprefab").save_file()),
            Self::SaveMaterial(_) => path_of(named("material.cxmat", "cxmat").save_file()),
            Self::SaveProfile(_) => {
                let dialog = named(&format!("{NEW_PROFILE_STEM}.cxpostfx"), "cxpostfx");
                let scene = session.game.scenes.current_scene_meta().file.as_deref();
                let dialog = match scene.and_then(Path::parent) {
                    Some(folder) => dialog.set_directory(folder),
                    None => dialog,
                };
                path_of(dialog.save_file())
            }
            Self::Icon => path_of(
                new()
                    .set_directory(project)
                    .add_filter("Image", &["png", "jpg", "jpeg", "webp"])
                    .pick_file(),
            ),
            Self::PackageFolder => path_of(new().set_directory(project).pick_folder()),
        }
    }

    fn saves_scene(&self) -> bool {
        matches!(
            self,
            Self::SaveScene | Self::SaveSceneAndOpen | Self::SaveSceneAndPackage
        )
    }
}

fn path_of(answer: impl Future<Output = Option<rfd::FileHandle>> + 'static) -> FileAnswer {
    Box::pin(async { Some(answer.await?.path().to_path_buf()) })
}

impl EditorAppState {
    /// Opens `dialog`. The window uses the file once the user chose it. One dialog is open
    /// at a time.
    pub(crate) fn ask_for_file(&mut self, dialog: FileDialog) {
        if self.file_dialog.is_some() {
            log::warn!("{FILE_DIALOG_OPEN}");
            return;
        }
        self.file_dialog = Some(OpenFileDialog {
            answer: (self.pick_file)(&dialog, &self.session),
            opened: self.session.document.opened(),
            dialog,
        });
    }

    /// The file that the user chose since the last frame, if any, and what it is for.
    pub(crate) fn picked_file(&mut self) -> Option<(FileDialog, PathBuf)> {
        let answer = &mut self.file_dialog.as_mut()?.answer;
        // The editor draws all the time, so nothing has to wake it.
        let answer = answer
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()));
        let Poll::Ready(file) = answer else {
            return None;
        };
        let open = self.file_dialog.take()?;
        let file = file?;
        if open.dialog.saves_scene() && open.opened != self.session.document.opened() {
            log::warn!(
                "Did not save to {}: another scene was opened meanwhile",
                file.display()
            );
            return None;
        }
        Some((open.dialog, file))
    }
}

/// Why no other file dialog opens while one is open.
pub(crate) const FILE_DIALOG_OPEN: &str = "Answer the open file dialog first";
