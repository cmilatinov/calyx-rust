//! Sound effects made by the full MOSS-SoundEffect on the rented machine.

use std::path::Path;

use serde_json::json;

use crate::catalog::Catalog;
use crate::colab::Job;
use crate::colab_object::files_of;
use crate::image::ToolInfo;
use crate::queue::{script, setup_job};
use crate::sound_tool::SoundRequest;

const MODEL: &str = "MOSS-SoundEffect v2.0";

/// The longest sound it makes.
pub const LONGEST_SECONDS: f32 = 30.0;

/// The settings that its authors use.
const STEPS: u32 = 100;
const GUIDANCE: f32 = 4.0;

/// Where the job writes on the machine.
const SOUND: &str = "/content/calyx_sound.wav";

const SCRIPT: &str = include_str!("colab/sound.py");

/// The packages of the run whose sounds the developer compared.
const PACKAGES: &str = include_str!("colab/sound_packages.txt");

/// What a record says about it, and what decides which stored result is used.
pub fn info(catalog: &Catalog) -> Result<ToolInfo, String> {
    let arguments = [format!("steps {STEPS}"), format!("guidance {GUIDANCE}")];
    ToolInfo::on_colab(catalog, MODEL, &[], &arguments)
}

/// Installs the program and the model on the machine.
pub fn setup(catalog: &Catalog) -> Result<Job, String> {
    let settings = json!({ "files": files_of(catalog, &[MODEL])?, "packages": PACKAGES });
    Ok(setup_job(script(&settings, &[SCRIPT, "set_up_sound()"])))
}

/// Writes the sound of `request` to `sound`.
pub fn job(request: &SoundRequest, sound: &Path) -> Job {
    let settings = json!({
        "prompt": request.prompt,
        "seed": request.seed,
        "seconds": request.seconds,
        "steps": STEPS,
        "guidance": GUIDANCE,
        "sound": SOUND,
    });
    Job {
        script: script(&settings, &[SCRIPT, "sound()"]),
        inputs: Vec::new(),
        outputs: vec![(SOUND.to_string(), sound.to_path_buf())],
    }
}
