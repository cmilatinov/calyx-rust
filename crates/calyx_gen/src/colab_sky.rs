//! Skies whose light a larger model restores on the rented machine.

use std::path::Path;

use serde_json::json;

use crate::catalog::Catalog;
use crate::colab::Job;
use crate::colab_object::{files_of, COMFY};
use crate::image::ToolInfo;
use crate::queue::{script, setup_job};

const MODEL: &str = "UniHDR";

/// The model that it is built on.
const PARTS: [&str; 1] = ["Qwen-Image-Edit 2511"];

const PICTURE: &str = "/content/calyx_panorama.png";
const SKY: &str = "/content/calyx_sky.exr";

const SCRIPT: &str = include_str!("colab/sky.py");

/// The packages of the run that was compared with the first skies.
const PACKAGES: &str = include_str!("colab/sky_packages.txt");

/// What a record says about it, and what decides which stored result is used.
pub fn info(catalog: &Catalog) -> Result<ToolInfo, String> {
    ToolInfo::on_colab(catalog, MODEL, &PARTS, &[])
}

/// Installs the program and the models on the machine.
pub fn setup(catalog: &Catalog) -> Result<Job, String> {
    let files = files_of(catalog, &[MODEL, PARTS[0]])?;
    let settings = json!({ "files": files, "packages": PACKAGES });
    Ok(setup_job(script(&settings, &[SCRIPT, "set_up_sky()"])))
}

/// Writes the light in the panorama `picture`, which shows `description`, to `light`.
pub fn job(picture: &Path, description: &str, seed: u32, light: &Path) -> Job {
    let settings = json!({
        "picture": PICTURE,
        "description": description,
        "seed": seed,
        "sky": SKY,
    });
    Job {
        script: script(&settings, &[COMFY, SCRIPT, "sky()"]),
        inputs: vec![(picture.to_path_buf(), PICTURE.to_string())],
        outputs: vec![(SKY.to_string(), light.to_path_buf())],
    }
}
