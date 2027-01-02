//! The `measure` command: pictures of an object straight from every side with
//! rulers over them, to model a clean one from.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::concept::concept_file;
use crate::mesh::Blender;
use crate::model::{concept_index, Work};
use crate::project::{AssetFile, Project};

/// The folder of the pictures, in the asset's output folder.
const FOLDER: &str = "measure";

/// The measured object, in its size and place, which a script loads with
/// `rough()`.
const ROUGH: &str = "rough.glb";

/// What to measure.
#[derive(Clone, Debug, Serialize)]
pub struct MeasureJob {
    /// A GLB.
    pub object: PathBuf,
    /// Where the pictures and [`ROUGH`] go.
    pub folder: PathBuf,
    /// The longest side, in meters.
    pub size: f64,
    /// Degrees to lean it back, before the turn.
    pub tilt: f64,
    /// Degrees to the left as seen from above, so that its front looks at -Y.
    pub turn: f64,
}

/// The size of the measured object.
#[derive(Clone, Debug, Deserialize)]
pub struct Measured {
    /// Width, height and depth in meters.
    pub size: [f64; 3],
}

/// Takes the pictures.
pub trait Surveyor {
    /// `None` when the object is empty.
    fn measure(&self, job: &MeasureJob) -> Result<Option<Measured>, String>;
}

impl Surveyor for Blender {
    fn measure(&self, job: &MeasureJob) -> Result<Option<Measured>, String> {
        let work = Work::new()?;
        let inside = MeasureJob {
            folder: work.0.clone(),
            ..job.clone()
        };
        let measured = self.run(&Self::MEASURE, &work.0, &inside)?;
        let failed = |err| format!("cannot write {}: {err}", job.folder.display());
        std::fs::create_dir_all(&job.folder).map_err(failed)?;
        for file in std::fs::read_dir(&work.0).map_err(failed)? {
            let path = file.map_err(failed)?.path();
            if path
                .extension()
                .is_some_and(|end| end == "png" || end == "glb")
            {
                let name = path.file_name().expect("a file has a name");
                std::fs::copy(&path, job.folder.join(name)).map_err(failed)?;
            }
        }
        Ok(measured)
    }
}

/// The object that `measure` was run on for the asset with the output folder
/// `output`.
pub(crate) fn rough(output: &Path) -> Option<PathBuf> {
    Some(output.join(FOLDER).join(ROUGH)).filter(|path| path.is_file())
}

/// What to take pictures of.
pub struct Subject {
    /// A GLB.
    pub object: PathBuf,
    /// Degrees to lean it back.
    pub tilt: f64,
}

/// Photographs `subject` for the asset file at `asset`, in the size that its
/// `[model]` table gives.
pub fn measure(
    project: &Project,
    surveyor: &dyn Surveyor,
    asset: &Path,
    subject: &Subject,
    turn: f64,
    out: &mut dyn Write,
) -> Result<(), String> {
    let (name, file) = project.asset::<AssetFile>(asset)?;
    let settings = file.model_settings(asset)?;
    let output = project.output(&name)?;
    let object = &subject.object;
    let job = MeasureJob {
        object: std::path::absolute(object)
            .ok()
            .filter(|path| path.is_file())
            .ok_or_else(|| format!("{} does not exist", object.display()))?,
        folder: output.join(FOLDER),
        size: settings.size,
        tilt: subject.tilt,
        turn,
    };
    let Some(measured) = surveyor.measure(&job)? else {
        return Err(format!("{} is empty", object.display()));
    };
    let index = concept_index(asset, &file)? as usize;
    let concept = output.join(concept_file(index + 1));
    let beside = job.folder.join("concept.png");
    if concept.is_file() {
        std::fs::copy(&concept, beside)
            .map_err(|err| format!("cannot copy {}: {err}", concept.display()))?;
    } else {
        // That of an earlier run may show something else.
        let _ = std::fs::remove_file(beside);
    }
    let [width, height, depth] = measured.size;
    let _ = writeln!(
        out,
        "{name}: {width:.2} m wide, {height:.2} m high, {depth:.2} m deep. Look at {}",
        job.folder.display()
    );
    Ok(())
}
