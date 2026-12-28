//! Props made by the full TRELLIS.2 on the rented machine.

use std::path::Path;

use serde_json::{json, Value};

use crate::catalog::Catalog;
use crate::colab::Job;
use crate::image::ToolInfo;
use crate::queue::{script, setup_job};

const MODEL: &str = "TRELLIS.2";

/// The program that runs the model, and the other models it needs.
const PARTS: [&str; 3] = ["ComfyUI", "BiRefNet for ComfyUI", "DINOv3 for ComfyUI"];

const RESOLUTION: u32 = 1024;
const TRIANGLES: u32 = 50_000;
const TEXTURE: u32 = 2048;

/// Where the job reads and writes on the machine.
const IMAGE: &str = "/content/calyx_image.png";
const OBJECT: &str = "/content/calyx_object.glb";

const OUTLINE_ON_MACHINE: &str = "/content/calyx_outline.png";

/// Where the object is in the concept image, white on black, beside the object.
pub(crate) const OUTLINE: &str = "outline.png";

const COMFY: &str = include_str!("colab/comfy.py");
const PROP: &str = include_str!("colab/prop.py");

/// What a record says about it, and what decides which stored object is used.
pub fn info(catalog: &Catalog) -> Result<ToolInfo, String> {
    let arguments = [
        format!("resolution {RESOLUTION}"),
        format!("triangles {TRIANGLES}"),
        format!("texture {TEXTURE}"),
        // Objects that were made before it are not enough.
        "with an outline".to_string(),
    ];
    ToolInfo::on_colab(catalog, MODEL, &PARTS, &arguments)
}

/// Installs the program and the models on the machine.
pub fn setup(catalog: &Catalog) -> Result<Job, String> {
    let settings = json!({ "files": files(catalog)? });
    Ok(setup_job(script(&settings, &[COMFY, "set_up()"])))
}

/// Makes the object in `image` and writes it to `object`, with [`OUTLINE`] beside it.
pub fn job(catalog: &Catalog, image: &Path, seed: u32, object: &Path) -> Result<Job, String> {
    let settings = json!({
        "files": files(catalog)?,
        "image": IMAGE,
        "object": OBJECT,
        "outline": OUTLINE_ON_MACHINE,
        "seed": seed,
        "resolution": RESOLUTION,
        "triangles": TRIANGLES,
        "texture": TEXTURE,
    });
    Ok(Job {
        script: script(&settings, &[COMFY, PROP]),
        inputs: vec![(image.to_path_buf(), IMAGE.to_string())],
        outputs: vec![
            (OBJECT.to_string(), object.to_path_buf()),
            (
                OUTLINE_ON_MACHINE.to_string(),
                object.with_file_name(OUTLINE),
            ),
        ],
    })
}

/// The files of the program and the models, as the catalog pins them.
fn files(catalog: &Catalog) -> Result<Vec<Value>, String> {
    let mut files = Vec::new();
    for name in [MODEL].iter().chain(&PARTS) {
        for file in &catalog.on_colab(name)?.files {
            files.push(json!({ "path": file.path, "url": file.url, "sha256": file.sha256 }));
        }
    }
    Ok(files)
}
