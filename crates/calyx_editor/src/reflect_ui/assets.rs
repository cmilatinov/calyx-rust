use std::path::{Path, PathBuf};

pub mod action_map_inspector;
pub mod animation_graph_inspector;
pub mod audio_clip_inspector;
pub mod material_inspector;
pub mod post_process_profile_inspector;
pub mod prefab_inspector;
pub mod scene_inspector;
pub mod shader_inspector;
pub mod texture_inspector;

/// The first of `stem.extension`, `stem_1.extension` and so on that `folder` does not have.
pub(crate) fn free_path(folder: &Path, stem: &str, extension: &str) -> PathBuf {
    let name = |n: usize| match n {
        0 => format!("{stem}.{extension}"),
        n => format!("{stem}_{n}.{extension}"),
    };
    (0..)
        .map(|n| folder.join(name(n)))
        .find(|path| !path.exists())
        .expect("some numbered name is free")
}
