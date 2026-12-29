//! The Calyx Tools folder, which holds what the authoring tools download. It is
//! outside the repository, so that all worktrees share it.

use std::path::PathBuf;

/// The Calyx Tools folder, when no other is named: `C:\Program Files\Calyx Tools`
/// on Windows, and `calyx-tools` in the user's data folder elsewhere.
pub fn default_folder() -> PathBuf {
    if cfg!(windows) {
        return PathBuf::from(r"C:\Program Files\Calyx Tools");
    }
    let named = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    named("XDG_DATA_HOME")
        .or_else(|| named("HOME").map(|home| home.join(".local/share")))
        .unwrap_or_default()
        .join("calyx-tools")
}
