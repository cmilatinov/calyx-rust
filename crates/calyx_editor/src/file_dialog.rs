//! The native file dialogs. They block the editor until the user answers.

use std::path::PathBuf;

/// A file or folder the editor asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FileDialog {
    OpenScene,
    SaveScene,
    /// An image, with the dialog starting in this folder.
    Image(PathBuf),
    /// A folder, with the dialog starting in this one.
    Folder(PathBuf),
}

/// Asks for a file and returns the chosen one. The editor's is [`FileDialog::show`], and
/// a test has its own.
pub(crate) type PickFile = fn(FileDialog) -> Option<PathBuf>;

impl FileDialog {
    pub(crate) fn show(self) -> Option<PathBuf> {
        let scene = || {
            rfd::FileDialog::new()
                .set_file_name(".cxscene")
                .add_filter("Calyx Scene", &["cxscene"])
        };
        let dialog = |folder| rfd::FileDialog::new().set_directory(folder);
        match self {
            Self::OpenScene => scene().pick_file(),
            Self::SaveScene => scene().save_file(),
            Self::Image(folder) => dialog(folder)
                .add_filter("Image", &["png", "jpg", "jpeg", "webp"])
                .pick_file(),
            Self::Folder(folder) => dialog(folder).pick_folder(),
        }
    }
}
