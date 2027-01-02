//! The skeleton of a person, made by SkinTokens on the rented machine.

use std::path::Path;

use serde_json::json;

use crate::catalog::Catalog;
use crate::colab::Job;
use crate::colab_object::files_of;
use crate::image::ToolInfo;
use crate::queue::{script, setup_job};

const MODEL: &str = "SkinTokens";

/// What it needs besides its own files.
const PARTS: [&str; 1] = ["Qwen3 0.6B configuration"];

/// Where the job reads and writes on the machine.
const OBJECT: &str = "/content/calyx_person.glb";
const SKINNED: &str = "/content/calyx_skinned.glb";

const SKELETON: &str = include_str!("colab/skeleton.py");

/// The packages of the run that made the first approved person.
const PACKAGES: &str = include_str!("colab/skeleton_packages.txt");

/// What a record says about it, and what decides which stored result is used.
pub fn info(catalog: &Catalog) -> Result<ToolInfo, String> {
    ToolInfo::on_colab(catalog, MODEL, &PARTS, &[])
}

/// Installs it on the machine.
pub(crate) fn setup(catalog: &Catalog) -> Result<Job, String> {
    let settings = json!({
        "skeleton_files": files_of(catalog, &[MODEL, PARTS[0]])?,
        "packages": PACKAGES,
    });
    let script = script(&settings, &[SKELETON, "set_up_skeleton()"]);
    Ok(setup_job(script))
}

/// Gives the person in `object` a skeleton and writes them to `skinned`.
pub fn job(object: &Path, seed: u32, skinned: &Path) -> Job {
    let settings = json!({ "object": OBJECT, "skinned": SKINNED, "seed": seed });
    Job {
        script: script(&settings, &[SKELETON, "skeleton()"]),
        inputs: vec![(object.to_path_buf(), OBJECT.to_string())],
        outputs: vec![(SKINNED.to_string(), skinned.to_path_buf())],
    }
}
