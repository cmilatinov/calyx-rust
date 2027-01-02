//! The `concept` command: images of one whole object on a plain background,
//! which later steps turn into models.

use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use image::{DynamicImage, ImageDecoder, ImageReader};
use serde::Serialize;
use serde_json::json;

use crate::body;
use crate::gpu::Gpu;
use crate::hash;
use crate::image::{ImageRequest, ImageTool, Reference, ToolInfo, Wrap};
use crate::project::{AssetFile, Painter, Project};
use crate::stage::{Stage, Stages};
use crate::vibe::{self, Style, Vibe};

/// Width and height of a concept image.
const SIZE: u32 = 1024;

pub(crate) const IMAGE: &str = "image.png";

/// Without these words the model takes little from the reference image.
const FROM_REFERENCE: &str = ", in the same art style as the reference image";

/// What `concept` works with.
pub struct Studio<'a> {
    pub project: &'a Project,
    pub tool: &'a dyn ImageTool,
    /// What makes the images of the files that ask for FLUX.3, or why it cannot.
    pub flux3: Result<&'a dyn ImageTool, String>,
    pub gpu: &'a Gpu,
    pub stages: &'a Stages,
}

impl Studio<'_> {
    fn tool_for(&self, painter: Painter) -> Result<&dyn ImageTool, String> {
        match painter {
            Painter::Flux2 => Ok(self.tool),
            Painter::Flux3 => self.flux3.clone(),
        }
    }
}

/// An asset's `record.json`: where it came from.
#[derive(Serialize)]
struct Record<'a> {
    asset: &'a str,
    painter: Painter,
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

/// A concept image that the developer made.
struct Supplied {
    image: DynamicImage,
    path: PathBuf,
    sha256: String,
}

impl Supplied {
    fn read(path: PathBuf) -> Result<Self, String> {
        let file = std::fs::read(&path)
            .map_err(|err| format!("cannot read the image {}: {err}", path.display()))?;
        let image = upright(&file).map_err(|err| {
            format!(
                "{} is no PNG or JPEG image that can be read: {err}",
                path.display()
            )
        })?;
        Ok(Self {
            image,
            sha256: hash::of_bytes(&file),
            path,
        })
    }
}

/// The image in `file`, turned as a camera says it was held.
fn upright(file: &[u8]) -> image::ImageResult<DynamicImage> {
    let mut decoder = ImageReader::new(Cursor::new(file))
        .with_guessed_format()?
        .into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(image.into_rgba8().into())
}

/// Makes the concept images of every asset file in `assets`, in the style of the
/// project's vibe when it has one. The model sees the image `reference` beside
/// each prompt, or else pieces of the vibe's chosen style sheet. An image that an
/// asset file names becomes its only concept image, and nothing is generated.
/// Writes `concept-<n>.png` and `record.json` to each asset's output folder. For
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
        .map(|path| {
            let (name, asset) = studio.project.asset::<AssetFile>(path)?;
            if asset.body.is_some() {
                asset.body_settings(path)?;
            }
            let supplied = asset.supplied(path).map(Supplied::read).transpose()?;
            if supplied.is_none() {
                studio.tool_for(asset.painter)?;
            }
            Ok((name, asset, supplied))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let reference = reference
        .map(|path| {
            Ok::<_, String>(Reference {
                path: path.to_path_buf(),
                sha256: hash::of_file(path)?,
            })
        })
        .transpose()?;
    // The vibe does not change a supplied image, so its sheets do not matter then.
    let generates = assets.iter().any(|(_, _, supplied)| supplied.is_none());
    let style = match generates {
        true => Style::of(studio.project)?,
        false => None,
    };
    for (name, asset, supplied) in &assets {
        if let Some(supplied) = supplied {
            write_supplied(studio.project, name, supplied)
                .map_err(|err| format!("cannot write the image of {name}: {err}"))?;
            let _ = writeln!(out, "{name}: using {}", supplied.path.display());
            continue;
        }
        // The style sheets show props, which would stand beside a person.
        let swatches = style.as_ref().filter(|_| asset.body.is_none());
        let reference = reference
            .clone()
            .or_else(|| swatches.map(|style| style.swatches.clone()));
        let tool = studio.tool_for(asset.painter)?;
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
            images.push((image_by(tool, studio, "concept", &request, out)?, request));
        }
        write_output(studio, name, asset.painter, tool.info(), &images)
            .map_err(|err| format!("cannot write the images of {name}: {err}"))?;
    }
    Ok(())
}

/// The words for the image model. The prototype's crate was made with the ones
/// that are always there.
pub(crate) fn prompt(asset: &AssetFile, style: Option<&Style>, has_reference: bool) -> String {
    if asset.body.is_some() {
        let mut prompt = body::prompt(&asset.description, style.map(|style| style.look.as_str()));
        if has_reference {
            prompt.push_str(FROM_REFERENCE);
        }
        return prompt;
    }
    let mut prompt = format!(
        "A single {}, video game prop concept, whole object fully visible and centered, \
         three-quarter view from slightly above, plain light grey background, flat even diffuse \
         lighting, no shadows, no text",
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
    image_by(studio.tool, studio, stage, request, out)
}

/// The same, made by `tool`.
fn image_by(
    tool: &dyn ImageTool,
    studio: &Studio,
    stage: &str,
    request: &ImageRequest,
    out: &mut dyn Write,
) -> Result<PathBuf, String> {
    let info = tool.info();
    let stage = image_stage(studio.stages, info, stage, request);
    if let Some(folder) = stage.finished() {
        let _ = writeln!(out, "made before");
        return Ok(folder.join(IMAGE));
    }
    let _ = writeln!(out, "making it with {}", info.model);
    let lock = studio.gpu.reserve(tool.needs_mib(request), out)?;
    // Another process may have made it while this one waited.
    let folder = match stage.finished() {
        Some(folder) => folder,
        None => stage.run(|folder| {
            let image = folder.join(IMAGE);
            let mut request = request.clone();
            if let Some(reference) = &mut request.reference {
                reference.path = copy_unchanged(reference, folder)?;
            }
            tool.generate(&request, &image, &lock)?;
            if !image.is_file() {
                return Err(format!("{} wrote no image", info.model));
            }
            Ok(())
        })?,
    };
    Ok(folder.join(IMAGE))
}

/// The stage called `name` that keeps the image `info` makes for `request`, as
/// [`IMAGE`].
pub(crate) fn image_stage(
    stages: &Stages,
    info: &ToolInfo,
    name: &str,
    request: &ImageRequest,
) -> Stage {
    stages.stage(name, &(request, &info.arguments, info.versions()))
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

/// Writes `supplied` as the only concept image of the asset called `name`.
fn write_supplied(project: &Project, name: &str, supplied: &Supplied) -> Result<(), String> {
    let folder = project.output(name)?;
    let file = concept_file(1);
    let failed = |err: image::ImageError| err.to_string();
    supplied.image.save(folder.join(&file)).map_err(failed)?;
    remove_after(&folder, 1);
    let record = json!({
        "asset": name,
        "images": [{
            "file": file,
            "supplied_by": "the developer",
            "source": supplied.path.file_name().unwrap_or_default().to_string_lossy(),
            "sha256": supplied.sha256,
        }],
    });
    write_record(&folder, &record)
}

/// The name of an asset's concept image with `number`.
pub(crate) fn concept_file(number: usize) -> String {
    format!("concept-{number}.png")
}

/// Removes the concept images after the `last`, which an earlier run made.
fn remove_after(folder: &Path, last: usize) {
    for number in last + 1.. {
        if std::fs::remove_file(folder.join(concept_file(number))).is_err() {
            break;
        }
    }
}

fn write_output(
    studio: &Studio,
    name: &str,
    painter: Painter,
    tool: &ToolInfo,
    images: &[(PathBuf, ImageRequest)],
) -> Result<(), String> {
    let folder = studio.project.output(name)?;
    let mut record = Record {
        asset: name,
        painter,
        tool,
        images: Vec::new(),
    };
    for (index, (image, request)) in images.iter().enumerate() {
        let file = concept_file(index + 1);
        std::fs::copy(image, folder.join(&file)).map_err(|err| err.to_string())?;
        record.images.push(ImageRecord { file, request });
    }
    remove_after(&folder, images.len());
    write_record(&folder, &record)
}

/// Writes an asset's `record.json` to its output `folder`.
pub fn write_record(folder: &Path, record: &impl Serialize) -> Result<(), String> {
    let text = serde_json::to_string_pretty(record).expect("records serialize");
    std::fs::write(folder.join("record.json"), text).map_err(|err| err.to_string())
}
