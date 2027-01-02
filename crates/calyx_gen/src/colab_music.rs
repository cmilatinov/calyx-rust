//! Music made by the largest ACE-Step 1.5 on the rented machine.

use std::path::Path;

use serde_json::json;

use crate::catalog::Catalog;
use crate::colab::Job;
use crate::colab_object::{files_of, COMFY};
use crate::image::ToolInfo;
use crate::music_tool::MusicRequest;
use crate::queue::{script, setup_job};

const MODEL: &str = "ACE-Step 1.5 XL SFT";

/// The program that runs it.
const PARTS: [&str; 1] = ["ComfyUI"];

/// Where the job writes on the machine.
const MUSIC: &str = "/content/calyx_music.wav";

const SCRIPT: &str = include_str!("colab/music.py");

/// What a record says about it, and what decides which stored result is used.
pub fn info(catalog: &Catalog) -> Result<ToolInfo, String> {
    ToolInfo::on_colab(catalog, MODEL, &PARTS, &["steps 50".to_string()])
}

/// Installs the program and the model on the machine.
pub fn setup(catalog: &Catalog) -> Result<Job, String> {
    let settings = json!({ "files": files_of(catalog, &[MODEL, PARTS[0]])? });
    Ok(setup_job(script(&settings, &[COMFY, "set_up()"])))
}

/// Writes the track of `request` to `music`.
pub fn job(request: &MusicRequest, music: &Path) -> Job {
    let settings = json!({
        "prompt": request.prompt,
        "seed": request.seed,
        "seconds": request.seconds,
        "bpm": request.bpm,
        "key": request.key,
        "music": MUSIC,
    });
    Job {
        script: script(&settings, &[COMFY, SCRIPT]),
        inputs: Vec::new(),
        outputs: vec![(MUSIC.to_string(), music.to_path_buf())],
    }
}
