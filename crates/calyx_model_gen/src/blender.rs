//! Running Blender headless to build the models.
//!
//! The modelling itself is `blender_models.py`, embedded here and run
//! through [`calyx_authoring::blender`].

use std::path::Path;

use calyx_authoring::blender::{absolute, run, Script};
use serde_json::json;

use crate::MeshJob;

/// The Blender-side modelling script, which prints `generated ` per model.
pub const SCRIPT: Script = Script {
    file_name: "blender_models.py",
    source: include_str!("blender_models.py"),
    done: "generated ",
};

/// The job file the script reads.
pub fn job(jobs: &[MeshJob]) -> serde_json::Value {
    let models: Vec<_> = jobs
        .iter()
        .map(|job| {
            let mut shape = serde_json::to_value(&job.shape).expect("shapes serialize");
            if let Some(source) = shape.get_mut("source") {
                let path = source.as_str().unwrap_or_default().to_string();
                *source = json!(absolute(Path::new(&path)));
            }
            json!({
                "name": job.name,
                "obj": absolute(&job.obj),
                "outline_obj": job.outline_obj.as_deref().map(absolute),
                "outline": job.outline,
                "shading": job.shading,
                "shape": shape,
            })
        })
        .collect();
    json!({ "models": models })
}

/// Runs `blender` on the jobs, using `work` for the script and job file.
pub fn build(blender: &Path, work: &Path, jobs: &[MeshJob]) -> Result<(), String> {
    run(blender, work, &SCRIPT, &job(jobs).to_string(), jobs.len())
}
