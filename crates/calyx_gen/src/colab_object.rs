//! Props and people made by the full TRELLIS.2 on the rented machine.

use std::path::Path;

use serde_json::{json, Value};

use crate::catalog::Catalog;
use crate::colab::Job;
use crate::image::ToolInfo;
use crate::queue::{script, setup_job};

/// The program that runs the model, and the other models it needs.
const PARTS: [&str; 3] = ["ComfyUI", "BiRefNet for ComfyUI", "DINOv3 for ComfyUI"];

const TEXTURE: u32 = 2048;

/// How objects of one kind are made.
pub struct Recipe {
    model: &'static str,
    /// Its files for the shape and colors, for their shape and for their colors.
    models: [&'static str; 3],
    resolution: u32,
    triangles: u32,
    /// The voxels along the closed surface, and how often it is smoothed. Fingers and faces
    /// need finer ones than props.
    remesh: u32,
    smooth: u32,
    /// The horizontal angle that the picture shows, in degrees, when the model asks for it.
    /// Measuring it needs a model that commercial games must not use, and people from a fixed
    /// angle looked as good.
    view: Option<f64>,
}

pub const PROP: Recipe = Recipe {
    model: "TRELLIS.2",
    models: [
        "trellis_2_bf16.safetensors",
        "trellis_2_shape_vae_bf16.safetensors",
        "trellis_2_texture_vae_bf16.safetensors",
    ],
    resolution: 1024,
    triangles: 50_000,
    remesh: 768,
    smooth: 20,
    view: None,
};

pub const PERSON: Recipe = Recipe {
    model: "SDForcer",
    models: [
        "sdforcer_bf16.safetensors",
        "sdforcer_shape_vae_fp16.safetensors",
        "trellis_2_texture_vae_encdec_bf16.safetensors",
    ],
    resolution: 1536,
    triangles: 60_000,
    remesh: 1024,
    smooth: 4,
    view: Some(35.0),
};

/// Where the job reads and writes on the machine.
const IMAGE: &str = "/content/calyx_image.png";
const OBJECT: &str = "/content/calyx_object.glb";

const OUTLINE_ON_MACHINE: &str = "/content/calyx_outline.png";

/// Where the object is in the concept image, white on black, beside the object.
pub(crate) const OUTLINE: &str = "outline.png";

pub(crate) const MACHINE: &str = include_str!("colab/machine.py");
pub(crate) const COMFY: &str = include_str!("colab/comfy.py");
const OBJECT_SCRIPT: &str = include_str!("colab/object.py");

/// What a record says about it, and what decides which stored object is used.
pub fn info(catalog: &Catalog, recipe: &Recipe) -> Result<ToolInfo, String> {
    let mut arguments = vec![
        format!("resolution {}", recipe.resolution),
        format!("triangles {}", recipe.triangles),
        format!("texture {TEXTURE}"),
        // Objects that were made before it are not enough.
        "with an outline".to_string(),
    ];
    if let Some(view) = recipe.view {
        arguments.push(format!("seen at {view} degrees"));
        arguments.push("no normal map".to_string());
    }
    ToolInfo::on_colab(catalog, recipe.model, &PARTS, &arguments)
}

/// Installs the program and the models on the machine.
pub fn setup(catalog: &Catalog, recipe: &Recipe) -> Result<Job, String> {
    let settings = json!({ "files": files(catalog, recipe)? });
    Ok(setup_job(script(&settings, &[COMFY, "set_up()"])))
}

/// Makes the object in `image` and writes it to `object`, with [`OUTLINE`] beside it.
pub fn job(
    catalog: &Catalog,
    recipe: &Recipe,
    image: &Path,
    seed: u32,
    object: &Path,
) -> Result<Job, String> {
    let settings = json!({
        "files": files(catalog, recipe)?,
        "image": IMAGE,
        "object": OBJECT,
        "outline": OUTLINE_ON_MACHINE,
        "seed": seed,
        "models": recipe.models,
        "resolution": recipe.resolution,
        "triangles": recipe.triangles,
        "remesh": recipe.remesh,
        "smooth": recipe.smooth,
        "view": recipe.view,
        "texture": TEXTURE,
    });
    Ok(Job {
        script: script(&settings, &[COMFY, OBJECT_SCRIPT]),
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
fn files(catalog: &Catalog, recipe: &Recipe) -> Result<Vec<Value>, String> {
    let names = [&[recipe.model], &PARTS[..]].concat();
    files_of(catalog, &names)
}

/// The files of `names` in the catalog, as a script gets them.
pub(crate) fn files_of(catalog: &Catalog, names: &[&str]) -> Result<Vec<Value>, String> {
    let mut files = Vec::new();
    for name in names {
        for file in &catalog.on_colab(name)?.files {
            files.push(json!({ "path": file.path, "url": file.url, "sha256": file.sha256 }));
        }
    }
    Ok(files)
}
