//! Textures enlarged and given their maps by larger models on the rented machine.

use std::path::Path;

use serde_json::{json, Map};

use crate::catalog::Catalog;
use crate::colab::Job;
use crate::colab_object::{files_of, COMFY};
use crate::image::ToolInfo;
use crate::queue::{script, setup_job};

const MODEL: &str = "Comfy Tatami";

/// What enlarges the picture first, and the program that runs both.
const PARTS: [&str; 2] = ["SeedVR2 7B", "ComfyUI"];

/// The files a job writes, each called after what it shows. The enlarged picture is `color`,
/// and the normals point up the image in green.
pub(crate) const FILES: [&str; 5] = ["color", "height", "normal", "roughness", "occlusion"];

const PICTURE: &str = "/content/calyx_picture.png";

const TEXTURE: &str = include_str!("colab/texture.py");

/// What a record says about it, and what decides which stored result is used.
pub fn info(catalog: &Catalog) -> Result<ToolInfo, String> {
    ToolInfo::on_colab(catalog, MODEL, &PARTS, &["enlarged 2 times".to_string()])
}

/// Installs the program and the models on the machine.
pub fn setup(catalog: &Catalog) -> Result<Job, String> {
    let files = files_of(catalog, &[MODEL, PARTS[0], PARTS[1]])?;
    let settings = json!({ "files": files });
    Ok(setup_job(script(&settings, &[COMFY, "set_up()"])))
}

/// Makes the maps of `picture`, which has to tile, and writes them to `folder`.
pub fn job(picture: &Path, folder: &Path) -> Job {
    let remote = |name: &str| format!("/content/calyx_texture_{name}.png");
    let outputs: Map<_, _> = FILES
        .iter()
        .map(|name| (name.to_string(), remote(name).into()))
        .collect();
    let settings = json!({ "picture": PICTURE, "outputs": outputs });
    Job {
        script: script(&settings, &[COMFY, TEXTURE]),
        inputs: vec![(picture.to_path_buf(), PICTURE.to_string())],
        outputs: FILES
            .iter()
            .map(|name| (remote(name), folder.join(format!("{name}.png"))))
            .collect(),
    }
}
