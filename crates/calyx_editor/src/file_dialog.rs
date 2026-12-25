//! The native file dialogs. They block the editor until the user answers.

use std::path::PathBuf;

/// A file or folder the editor asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FileDialog {
    OpenScene,
    SaveScene,
    SavePrefab,
    SaveMaterial,
    /// A new post-processing profile, with a name to start from.
    SaveProfile {
        folder: Option<PathBuf>,
        name: String,
    },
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
        let save = |name, extension| {
            rfd::FileDialog::new()
                .set_file_name(name)
                .add_filter(extension, &[extension])
                .save_file()
        };
        let dialog = |folder| rfd::FileDialog::new().set_directory(folder);
        match self {
            Self::OpenScene => scene().pick_file(),
            Self::SaveScene => scene().save_file(),
            Self::SavePrefab => save("file_name.cxprefab", "cxprefab"),
            Self::SaveMaterial => save("material.cxmat", "cxmat"),
            Self::SaveProfile { folder, name } => {
                let dialog = rfd::FileDialog::new()
                    .set_file_name(name)
                    .add_filter("cxpostfx", &["cxpostfx"]);
                match folder {
                    Some(folder) => dialog.set_directory(folder),
                    None => dialog,
                }
                .save_file()
            }
            Self::Image(folder) => dialog(folder)
                .add_filter("Image", &["png", "jpg", "jpeg", "webp"])
                .pick_file(),
            Self::Folder(folder) => dialog(folder).pick_folder(),
        }
    }
}
