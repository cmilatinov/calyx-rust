//! The `concept` command: images of one whole object on a plain background,
//! which later steps turn into models.

use std::io::Write;
use std::path::{Path, PathBuf};

use image::imageops::{crop_imm, resize, FilterType};
use image::RgbImage;
use serde::Serialize;

use crate::gpu::Gpu;
use crate::hash;
use crate::image::{ImageRequest, ImageTool, Reference, ToolInfo, Wrap};
use crate::model::Work;
use crate::project::{AssetFile, Project};
use crate::stage::Stages;
use crate::vibe::{self, Style, Vibe};

/// Width and height of a concept image.
const SIZE: u32 = 1024;

const IMAGE: &str = "image.png";

/// Without these words the model takes little from the reference image.
const FROM_REFERENCE: &str = ", in the same art style as the reference image";

/// Two further photos of the person in the one beside the prompt. A head has too few
/// pixels in a photo of a whole person, so that the 3D generator gives it no face.
/// It makes the head on its own from the `head` photo, and the rest from the `body`
/// one, where a plain head without a beard shows the neck.
pub const PERSON_PHOTOS: [(&str, &str); 2] = [
    (
        "body",
        "Replace the person's head in the reference image with the plain bald head of a shop \
         mannequin: smooth, skin-colored, no face, no hair, no beard, on a slim bare neck that \
         shows above the collar. Everything else stays exactly the same: both arms stretched \
         out straight to the sides, open hands, same clothes and shoes. Plain light grey \
         background",
    ),
    (
        "head",
        "Sharp close-up studio portrait photograph of the same person as in the reference image, \
         with the same face and hair. Only the head and bare neck, no clothes on the shoulders, \
         centered and filling the image, looking straight at the camera with a calm face and \
         closed mouth, eyes open. Plain light grey background, flat even diffuse lighting, no \
         shadows, no text",
    ),
];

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
    /// The further photos of a person.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    photos: Vec<ImageRecord<'a>>,
}

/// An image and what it was made from.
struct Made {
    image: PathBuf,
    request: ImageRequest,
    /// Of a person, in the order of [`PERSON_PHOTOS`].
    photos: Vec<Made>,
}

/// The file of the concept image `number`, and of one of its further photos.
pub(crate) fn concept_file(number: usize, photo: Option<&str>) -> String {
    match photo {
        Some(photo) => format!("concept-{number}-{photo}.png"),
        None => format!("concept-{number}.png"),
    }
}

/// Makes the concept images of every asset file in `assets`, in the style of the
/// project's vibe when it has one. The model sees the image `reference` beside
/// each prompt, or else pieces of the vibe's chosen style sheet. Writes
/// `concept-<n>.png` and `record.json` to each asset's output folder, and for a
/// person also the photos of [`PERSON_PHOTOS`]. For `vibe.toml` alone it makes the
/// style sheets.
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
    for (name, asset) in &assets {
        // Beside things in the style of a game a person becomes a doll.
        let reference = reference.clone().or_else(|| {
            let style = style.as_ref().filter(|_| !asset.person);
            style.map(|style| style.swatches.clone())
        });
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
            let image = image(studio, "concept", &request, out)?;
            let photos = match asset.person {
                true => person_photos(studio, &image, &request, out)?,
                false => Vec::new(),
            };
            images.push(Made {
                image,
                request,
                photos,
            });
        }
        write_output(studio, name, &images)
            .map_err(|err| format!("cannot write the images of {name}: {err}"))?;
    }
    Ok(())
}

/// The further photos of the person in the image `whole`, which `request` asked for.
fn person_photos(
    studio: &Studio,
    whole: &Path,
    request: &ImageRequest,
    out: &mut dyn Write,
) -> Result<Vec<Made>, String> {
    let reference = |path: PathBuf| {
        Ok::<_, String>(Reference {
            sha256: hash::of_file(&path)?,
            path,
        })
    };
    let work = Work::new()?;
    let close = work.0.join("head.png");
    let photo = open(whole)?;
    save(&around_head(&photo), &close)?;
    PERSON_PHOTOS
        .into_iter()
        .zip([whole.to_path_buf(), close])
        .map(|((name, prompt), seen)| {
            let request = ImageRequest {
                prompt: prompt.to_string(),
                reference: Some(reference(seen)?),
                ..request.clone()
            };
            let _ = write!(out, "  {name}: ");
            Ok(Made {
                image: image(studio, "concept", &request, out)?,
                request,
                photos: Vec::new(),
            })
        })
        .collect()
}

fn open(path: &Path) -> Result<RgbImage, String> {
    let image =
        image::open(path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    Ok(image.to_rgb8())
}

fn save(image: &RgbImage, path: &Path) -> Result<(), String> {
    image
        .save(path)
        .map_err(|err| format!("cannot write {}: {err}", path.display()))
}

/// The square around the head of the person who stands in `photo`, enlarged.
fn around_head(photo: &RgbImage) -> RgbImage {
    let (width, height) = photo.dimensions();
    let background = *photo.get_pixel(width / 2, 0);
    let differs = |x: u32, y: u32| {
        let pixel = photo.get_pixel(x, y);
        (0..3).any(|i| pixel[i].abs_diff(background[i]) > 60)
    };
    let columns = width / 4..width * 3 / 4;
    let hair = |y: u32| {
        columns
            .clone()
            .filter(|x| differs(*x, y))
            .collect::<Vec<_>>()
    };
    let top = (0..height / 2)
        .find(|y| hair(*y).len() as u32 > width / 100)
        .unwrap_or(0);
    // An eighth of the person is head, and a quarter shows all of it.
    let side = (height - top) / 4;
    let row = hair(top + side / 8);
    let middle = match row.is_empty() {
        true => width / 2,
        false => row.iter().sum::<u32>() / row.len() as u32,
    };
    let left = middle.saturating_sub(side / 2).min(width - side);
    let head = crop_imm(photo, left, top.saturating_sub(side / 9), side, side);
    resize(&head.to_image(), 768, 768, FilterType::CatmullRom)
}

/// A portrait without most of its shoulders, which would take the 3D generator's detail
/// from the face.
fn without_shoulders(portrait: &RgbImage) -> RgbImage {
    let side = portrait.width() * 25 / 32;
    crop_imm(portrait, (portrait.width() - side) / 2, 0, side, side).to_image()
}

/// The words for the image model. The prototype's crate was made with the ones
/// that are always there.
pub(crate) fn prompt(asset: &AssetFile, style: Option<&Style>, has_reference: bool) -> String {
    let description = one_line(&asset.description);
    let mut prompt = if asset.person {
        // The skeleton is found from the shape, which takes a T-pose.
        format!(
            "Full-body studio photograph of one real {description}. Natural human proportions, \
             average build, realistic skin, matte cloth with soft folds. The person stands \
             upright in a T-pose, both arms raised to shoulder height and stretched out straight \
             and level to the sides, fingers spread apart, feet a little apart, whole body \
             visible and centered, seen exactly from the front. Plain light grey background, \
             flat even diffuse lighting, no shadows, no text"
        )
    } else {
        format!(
            "A single {description}, video game prop concept, whole object fully visible and \
             centered, three-quarter view from slightly above, plain light grey background, flat \
             even diffuse lighting, no shadows, no text"
        )
    };
    if has_reference {
        prompt.push_str(FROM_REFERENCE);
    }
    // Its words are about things.
    if let Some(style) = style.filter(|_| !asset.person) {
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

fn write_output(studio: &Studio, name: &str, images: &[Made]) -> Result<(), String> {
    let folder = studio.project.output(name)?;
    // An earlier run may have made more.
    for number in 1.. {
        for (photo, _) in PERSON_PHOTOS {
            let _ = std::fs::remove_file(folder.join(concept_file(number, Some(photo))));
        }
        if std::fs::remove_file(folder.join(concept_file(number, None))).is_err() {
            break;
        }
    }
    let mut record = Record {
        asset: name,
        tool: studio.tool.info(),
        images: Vec::new(),
    };
    for (number, made) in (1..).zip(images) {
        let copy = |made: &Made, photo: Option<&str>| {
            let file = concept_file(number, photo);
            let target = folder.join(&file);
            if photo == Some("head") {
                save(&without_shoulders(&open(&made.image)?), &target)?;
            } else {
                std::fs::copy(&made.image, target).map_err(|err| err.to_string())?;
            }
            Ok::<_, String>(file)
        };
        let photos = PERSON_PHOTOS.iter().zip(&made.photos);
        record.images.push(ImageRecord {
            file: copy(made, None)?,
            request: &made.request,
            photos: photos
                .map(|((photo, _), made)| {
                    Ok(ImageRecord {
                        file: copy(made, Some(photo))?,
                        request: &made.request,
                        photos: Vec::new(),
                    })
                })
                .collect::<Result<_, String>>()?,
        });
    }
    write_record(&folder, &record)
}

/// Writes an asset's `record.json` to its output `folder`.
pub fn write_record(folder: &Path, record: &impl Serialize) -> Result<(), String> {
    let text = serde_json::to_string_pretty(record).expect("records serialize");
    std::fs::write(folder.join("record.json"), text).map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use image::Rgb;

    use super::*;

    #[test]
    fn the_head_of_a_person_fills_the_crop() {
        // The person stands left of the middle.
        let photo = RgbImage::from_fn(1024, 1024, |x, y| match (x, y) {
            (400..500, 60..190) => Rgb([20, 20, 200]),
            (350..550, 190..980) => Rgb([200, 20, 20]),
            _ => Rgb([220; 3]),
        });
        let head = around_head(&photo);
        let blue: Vec<_> = head
            .enumerate_pixels()
            .filter(|(_, _, pixel)| pixel[2] > 150 && pixel[0] < 80)
            .collect();
        // Nothing of it is cut off.
        assert!(blue.iter().all(|(x, y, _)| (1..767).contains(x) && *y > 0));
        let middle = blue.iter().map(|(x, ..)| *x as usize).sum::<usize>() / blue.len();
        assert!((374..394).contains(&middle), "{middle}");
        let share = blue.len() as f32 / (768.0 * 768.0);
        assert!((0.18..0.35).contains(&share), "{share}");
    }
}
