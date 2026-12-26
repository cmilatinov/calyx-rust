//! The `concept` command: images of one whole object on a plain background,
//! which later steps turn into models.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::gpu::Gpu;
use crate::hash;
use crate::image::{ImageRequest, ImageTool, Reference, ToolInfo, Wrap};
use crate::project::{AssetFile, Project};
use crate::stage::Stages;
use crate::vibe::{self, Style, Vibe};

/// Width and height of a concept image.
const SIZE: u32 = 1024;

const IMAGE: &str = "image.png";

/// Without these words the model takes little from the reference image.
const FROM_REFERENCE: &str = ", in the same art style as the reference image";

/// What `concept` works with.
pub struct Studio<'a> {
    pub project: &'a Project,
    pub tool: &'a dyn ImageTool,
    pub gpu: &'a Gpu,
    pub stages: &'a Stages,
}

/// An asset's `record.json`: where it came from.
#[derive(Serialize)]
struct Record<'a> {
    asset: &'a str,
    #[serde(flatten)]
    tool: &'a ToolInfo,
    images: Vec<ImageRecord<'a>>,
}

#[derive(Serialize)]
struct ImageRecord<'a> {
    file: String,
    #[serde(flatten)]
    request: &'a ImageRequest,
}

/// Makes the concept images of every asset file in `assets`, in the style of the
/// project's vibe when it has one. The model sees the image `reference` beside
/// each prompt, or else pieces of the vibe's chosen style sheet. Writes
/// `concept-<n>.png` and `record.json` to each asset's output folder. For
/// `vibe.toml` alone it makes the style sheets.
pub fn concept(
    studio: &Studio,
    assets: &[PathBuf],
    reference: Option<&Path>,
    out: &mut dyn Write,
) -> Result<(), String> {
    if let ([path], None) = (assets, reference) {
        if Vibe::is_at(studio.project, path) {
            return vibe::sheets(studio, out);
        }
    }
    // A mistake in any file shows before the first image takes its time.
    let assets = assets
        .iter()
        .map(|path| studio.project.asset::<AssetFile>(path))
        .collect::<Result<Vec<_>, _>>()?;
    let reference = reference
        .map(|path| {
            Ok::<_, String>(Reference {
                path: path.to_path_buf(),
                sha256: hash::of_file(path)?,
            })
        })
        .transpose()?;
    let style = Style::of(studio.project)?;
    let reference = reference.or_else(|| style.as_ref().map(|style| style.swatches.clone()));
    for (name, asset) in &assets {
        let mut images = Vec::new();
        for index in 0..asset.images.get() {
            let request = ImageRequest {
                prompt: prompt(asset, style.as_ref(), reference.is_some()),
                seed: u64::from(asset.seed) + u64::from(index),
                width: SIZE,
                height: SIZE,
                wrap: Wrap::None,
                reference: reference.clone(),
            };
            let _ = write!(out, "{name}, image {} of {}: ", index + 1, asset.images);
            images.push((image(studio, "concept", &request, out)?, request));
        }
        write_output(studio, name, &images)
            .map_err(|err| format!("cannot write the images of {name}: {err}"))?;
    }
    Ok(())
}

/// The words for the image model. The prototype's crate was made with the ones
/// that are always there.
pub(crate) fn prompt(asset: &AssetFile, style: Option<&Style>, has_reference: bool) -> String {
    // The skeleton is found from the shape, which takes a T-pose.
    let view = if asset.person {
        "standing upright in a T-pose, both arms stretched straight out to the sides at shoulder \
         height, open hands, legs apart, video game character concept, whole body fully visible \
         and centered, seen exactly from the front"
    } else {
        "video game prop concept, whole object fully visible and centered, three-quarter view \
         from slightly above"
    };
    let mut prompt = format!(
        "A single {}, {view}, plain light grey background, flat even diffuse lighting, no \
         shadows, no text",
        one_line(&asset.description)
    );
    if has_reference {
        prompt.push_str(FROM_REFERENCE);
    }
    if let Some(style) = style {
        prompt.push_str(", ");
        prompt.push_str(&style.prop_words());
    }
    prompt
}

/// A description as part of a sentence.
pub fn one_line(description: &str) -> String {
    let words: Vec<&str> = description.split_whitespace().collect();
    words.join(" ").trim_end_matches('.').to_string()
}

/// The file of the image `request` asks for in the stage called `stage`, made
/// now unless an earlier run made it.
pub fn image(
    studio: &Studio,
    stage: &str,
    request: &ImageRequest,
    out: &mut dyn Write,
) -> Result<PathBuf, String> {
    let info = studio.tool.info();
    let stage = studio
        .stages
        .stage(stage, &(request, &info.arguments, info.versions()));
    if let Some(folder) = stage.finished() {
        let _ = writeln!(out, "made before");
        return Ok(folder.join(IMAGE));
    }
    let _ = writeln!(out, "making it with {}", info.model);
    let lock = studio.gpu.reserve(studio.tool.needs_mib(request), out)?;
    // Another process may have made it while this one waited.
    let folder = match stage.finished() {
        Some(folder) => folder,
        None => stage.run(|folder| {
            let image = folder.join(IMAGE);
            let mut request = request.clone();
            if let Some(reference) = &mut request.reference {
                reference.path = copy_unchanged(reference, folder)?;
            }
            studio.tool.generate(&request, &image, &lock)?;
            if !image.is_file() {
                return Err(format!("{} wrote no image", info.model));
            }
            Ok(())
        })?,
    };
    Ok(folder.join(IMAGE))
}

/// Copies `reference` into `folder`, unless its file changed since the run
/// started: the image would then be stored under the hash of the old one.
pub(crate) fn copy_unchanged(reference: &Reference, folder: &Path) -> Result<PathBuf, String> {
    let mut copy = folder.join("reference");
    if let Some(extension) = reference.path.extension() {
        copy.set_extension(extension);
    }
    std::fs::copy(&reference.path, &copy)
        .map_err(|err| format!("cannot copy {}: {err}", reference.path.display()))?;
    if hash::of_file(&copy)? != reference.sha256 {
        return Err(format!(
            "{} changed during the run; run the command again",
            reference.path.display()
        ));
    }
    Ok(copy)
}

fn write_output(
    studio: &Studio,
    name: &str,
    images: &[(PathBuf, ImageRequest)],
) -> Result<(), String> {
    let folder = studio.project.output(name)?;
    let concept = |number: usize| folder.join(format!("concept-{number}.png"));
    let mut record = Record {
        asset: name,
        tool: studio.tool.info(),
        images: Vec::new(),
    };
    for (index, (image, request)) in images.iter().enumerate() {
        std::fs::copy(image, concept(index + 1)).map_err(|err| err.to_string())?;
        record.images.push(ImageRecord {
            file: format!("concept-{}.png", index + 1),
            request,
        });
    }
    // An earlier run may have made more.
    for number in images.len() + 1.. {
        if std::fs::remove_file(concept(number)).is_err() {
            break;
        }
    }
    write_record(&folder, &record)
}

/// Writes an asset's `record.json` to its output `folder`.
pub fn write_record(folder: &Path, record: &impl Serialize) -> Result<(), String> {
    let text = serde_json::to_string_pretty(record).expect("records serialize");
    std::fs::write(folder.join("record.json"), text).map_err(|err| err.to_string())
}
