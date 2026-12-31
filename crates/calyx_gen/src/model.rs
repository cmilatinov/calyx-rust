//! The `model` command: turns a concept image into a prop of real size, with
//! few triangles and baked textures.

use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use image::ImageFormat;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::colab_object::OUTLINE;
use crate::concept::{concept_file, copy_unchanged, prompt};
use crate::correct::{correct, Correction};
use crate::glb::Glb;
use crate::gpu::Gpu;
use crate::hash;
use crate::image::{Reference, ToolInfo};
use crate::image_to_3d::ImageTo3d;
use crate::measure::Subject;
use crate::mesh::{MeshTool, Picture, PropJob, Report, PROP, REVIEW, TEXTURES};
use crate::project::{AssetFile, Generator, ModelSettings, Project};
use crate::queue::Kind;
use crate::stage::{Stage, Stages};
use crate::vibe::{Style, Vibe};

/// How many seeds to try before giving up on a prop.
const SEEDS: u32 = 3;

pub(crate) const GENERATED: &str = "generated.glb";

/// What `model` works with.
pub struct Workshop<'a> {
    pub project: &'a Project,
    pub tool: &'a dyn ImageTo3d,
    /// What makes the objects of the files that ask for Pixal3D, or why it cannot.
    pub pixal3d: Result<&'a dyn ImageTo3d, String>,
    pub mesh: &'a dyn MeshTool,
    pub gpu: &'a Gpu,
    pub stages: &'a Stages,
    /// The generator of the queue, whose objects are used before `tool` makes one.
    pub colab: &'a ToolInfo,
}

impl Workshop<'_> {
    fn tool_for(&self, generator: Generator) -> Result<&dyn ImageTo3d, String> {
        match generator {
            Generator::Trellis2 => Ok(self.tool),
            Generator::Pixal3d => self.pixal3d.clone(),
        }
    }
}

/// A prop's `model-record.json`: where it came from and what it is.
#[derive(Serialize)]
struct Record<'a> {
    asset: &'a str,
    #[serde(flatten)]
    tool: &'a ToolInfo,
    mesh_tool: &'a str,
    seed: u32,
    /// The seeds before it, whose props were broken.
    rejected: &'a [Rejected],
    report: &'a Report,
    /// How its textures were moved toward the vibe.
    correction: Option<Correction>,
    concept: &'a Concept,
}

#[derive(Serialize)]
struct Rejected {
    seed: u32,
    faults: Vec<String>,
}

/// The image a prop is made from.
#[derive(Serialize)]
struct Concept {
    file: String,
    #[serde(flatten)]
    image: Reference,
    /// The `record.json` of the asset's images.
    record: Value,
}

/// A record of `model` or `build` as `import` reads it.
#[derive(Deserialize)]
pub(crate) struct Made {
    pub report: Size,
}

#[derive(Deserialize)]
pub(crate) struct Size {
    /// Width, height and depth in meters.
    pub size: [f64; 3],
}

/// The files of the prop called `name` in its output folder.
pub(crate) struct Files {
    /// The last part of the asset's name.
    pub leaf: String,
    pub glb: PathBuf,
    pub record: PathBuf,
    pub review: PathBuf,
}

impl Files {
    pub fn new(folder: &Path, name: &str) -> Self {
        let leaf = name.rsplit('/').next().unwrap_or(name).to_string();
        Self {
            // An asset's name leaves out the extension, and the prefab is
            // called like the leaf.
            glb: folder.join(format!("{leaf}_mesh.glb")),
            record: folder.join("model-record.json"),
            review: folder.join(format!("{leaf}_review.png")),
            leaf,
        }
    }
}

/// A concept image that the developer approved, for the queue.
pub(crate) struct Approved {
    pub name: String,
    pub image: Reference,
    pub seed: u32,
    /// How tall a person is, in meters.
    pub height: Option<f64>,
    /// The image as a record describes it.
    pub concept: Value,
}

/// The chosen concept images of `assets`.
pub(crate) fn approved(
    project: &Project,
    kind: Kind,
    assets: &[PathBuf],
) -> Result<Vec<Approved>, String> {
    let approved = |path: &PathBuf| {
        let (name, asset) = project.asset::<AssetFile>(path)?;
        let (seed, height) = match kind {
            Kind::Prop => {
                let settings = asset.model_settings(path)?;
                if settings.generator != Generator::Trellis2 {
                    return Err(format!(
                        "{name}: the queue makes props with TRELLIS.2, but [model] asks for \
                         another generator"
                    ));
                }
                (settings.seed, None)
            }
            Kind::Person => {
                let body = asset.body_settings(path)?;
                (body.seed, Some(body.height))
            }
        };
        let concept = concept_of(project, path, &asset)?;
        Ok(Approved {
            name,
            seed,
            height,
            concept: serde_json::to_value(&concept).expect("records serialize"),
            image: concept.image,
        })
    };
    assets.iter().map(approved).collect()
}

/// The stage that keeps the object `info` describes, made of `image`.
pub(crate) fn object_stage(
    stages: &Stages,
    info: &ToolInfo,
    image: &Reference,
    seed: u32,
) -> Stage {
    stages.stage("model", &(image, seed, &info.arguments, info.versions()))
}

/// Makes the prop of every asset file in `assets` from its concept image. A
/// broken prop is made again with the next seed, and one that stays broken
/// does not stop the others.
pub fn model(shop: &Workshop, assets: &[PathBuf], out: &mut dyn Write) -> Result<(), String> {
    let vibe = Vibe::of(shop.project)?;
    // A mistake in any file shows before the first prop takes its time.
    let assets = assets
        .iter()
        .map(|path| {
            let (name, asset) = shop.project.asset::<AssetFile>(path)?;
            let settings = asset.model_settings(path)?.clone();
            let concept = concept_of(shop.project, path, &asset)?;
            shop.tool_for(settings.generator)?;
            Ok((name, settings, concept))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut broken = Vec::new();
    for (name, settings, concept) in &assets {
        if !prop(shop, name, settings, vibe.as_ref(), concept, out)? {
            broken.push(name.as_str());
        }
    }
    if broken.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "every seed gave a broken prop for {}; try another concept image",
            broken.join(", ")
        ))
    }
}

/// Which concept image the prop or person of the asset file at `path` is made from. One
/// that the developer supplied is the only one.
pub(crate) fn concept_index(path: &Path, asset: &AssetFile) -> Result<u32, String> {
    match asset.supplied(path) {
        Some(_) => Ok(0),
        None if asset.body.is_some() => Ok(asset.body_settings(path)?.concept.get() - 1),
        None => Ok(asset.model_settings(path)?.concept.get() - 1),
    }
}

/// The concept image to make the prop or person of the asset file at `path` from, unless
/// it is outdated. A generated one is when the description, the seed or the look
/// of the vibe changed, and one that the developer supplied when its file did.
fn concept_of(project: &Project, path: &Path, asset: &AssetFile) -> Result<Concept, String> {
    let name = project.name_of(path)?;
    let supplied = asset
        .supplied(path)
        .map(|image| hash::of_file(&image))
        .transpose()?;
    let index = concept_index(path, asset)?;
    let folder = project.output(&name)?;
    let file = concept_file(index as usize + 1);
    let image = folder.join(&file);
    let again = |what: &str| format!("{name}: {file} {what}; run `calyx_gen concept`");
    let record: Value = std::fs::read(folder.join("record.json"))
        .ok()
        .filter(|_| image.is_file())
        .and_then(|text| serde_json::from_slice(&text).ok())
        .ok_or_else(|| again("does not exist"))?;
    let made = &record["images"][index as usize];
    if let Some(sha256) = supplied {
        if made["sha256"] != sha256 {
            return Err(again("is not the image that the asset file names"));
        }
    } else {
        let style = Style::of(project)?;
        let seed = u64::from(asset.seed) + u64::from(index);
        let prompt = prompt(asset, style.as_ref(), !made["reference"].is_null());
        if made["prompt"] != prompt || made["seed"] != seed {
            return Err(again("is not what the asset file and the vibe describe"));
        }
    }
    Ok(Concept {
        file,
        image: Reference {
            sha256: hash::of_file(&image)?,
            path: image,
        },
        record,
    })
}

/// Makes one prop. False when every seed gave a broken one.
fn prop(
    shop: &Workshop,
    name: &str,
    settings: &ModelSettings,
    vibe: Option<&Vibe>,
    concept: &Concept,
    out: &mut dyn Write,
) -> Result<bool, String> {
    let output = shop.project.output(name)?;
    let files = Files::new(&output, name);
    let mut rejected = Vec::new();
    let generator = shop.tool_for(settings.generator)?;
    let from_colab = object_from_colab(shop, &concept.image, settings);
    // The developer chose the better generator, so a local object never replaces it.
    let (tool, seeds) = match from_colab {
        Some(_) => (shop.colab, 1),
        None => (generator.info(), SEEDS),
    };
    for seed in (settings.seed..).take(seeds as usize) {
        let _ = write!(out, "{name}, seed {seed}: ");
        let generated = match &from_colab {
            Some(object) => {
                let _ = writeln!(out, "made on Colab");
                object.clone()
            }
            None => generated(shop, generator, &concept.image, seed, out)?,
        };
        let work = Work::new()?;
        let job = PropJob {
            generated,
            folder: work.0.clone(),
            name: files.leaf.clone(),
            size: settings.size,
            tilt: settings.tilt,
            triangles: settings.triangles,
            texture: settings.texture,
            texture_density: vibe.map(|vibe| vibe.texture_density),
            lods: settings.lods.get(),
            picture: from_colab.as_ref().and_then(|object| {
                let outline = object.with_file_name(OUTLINE);
                outline.is_file().then(|| Picture {
                    image: concept.image.path.clone(),
                    outline,
                })
            }),
        };
        let _ = writeln!(
            out,
            "  simplifying and baking it with {}",
            shop.mesh.version()
        );
        let report = shop.mesh.make(&job)?;
        let faults = match &report {
            Some(report) => report.faults(&job),
            None => vec!["the generated object is empty".to_string()],
        };
        let Some(report) = report.filter(|_| faults.is_empty()) else {
            let _ = writeln!(out, "  rejected: {}", faults.join(", "));
            rejected.push(Rejected { seed, faults });
            continue;
        };
        if job.picture.is_some() && report.picture_match.is_none() {
            let _ = writeln!(
                out,
                "  it does not have the colors of the picture, since no side of it looks like that"
            );
        }
        let correction = vibe
            .map(|vibe| {
                // The approved picture has the vibe's colors already.
                let keep_colors = report.picture_match.is_some();
                corrected(vibe, &work.0.join(PROP), &files.leaf, keep_colors)
            })
            .transpose()?;
        let record = Record {
            asset: name,
            tool,
            mesh_tool: shop.mesh.version(),
            seed,
            rejected: &rejected,
            report: &report,
            correction,
            concept,
        };
        let record = serde_json::to_string_pretty(&record).expect("records serialize");
        std::fs::copy(work.0.join(PROP), &files.glb)
            .and_then(|_| std::fs::copy(work.0.join(REVIEW), &files.review))
            .and_then(|_| std::fs::write(&files.record, record))
            .map_err(|err| format!("cannot write the prop {name}: {err}"))?;
        let [width, height, depth] = report.size;
        let _ = writeln!(
            out,
            "  {width:.2} x {height:.2} x {depth:.2} m, {:?} triangles. Look at {}",
            report.triangles,
            files.review.display()
        );
        return Ok(true);
    }
    if from_colab.is_some() {
        let _ = writeln!(
            out,
            "  Set another `seed` in [model] and add it to the queue again"
        );
    }
    Ok(false)
}

/// Moves the textures of the prop in the file `prop` toward `vibe`, but with
/// `keep_colors` only the roughness.
fn corrected(
    vibe: &Vibe,
    prop: &Path,
    name: &str,
    keep_colors: bool,
) -> Result<Correction, String> {
    let failed = |err: String| format!("cannot correct the textures of {name}: {err}");
    let file = std::fs::read(prop).map_err(|err| failed(err.to_string()))?;
    let mut glb = Glb::read(&file).map_err(failed)?;
    let [color_name, orm_name, _] = TEXTURES.map(|texture| format!("{name}_{texture}"));
    let image = |name: &str| {
        let image = image::load_from_memory(glb.image(name)?).map_err(|err| err.to_string())?;
        Ok(image.to_rgb8())
    };
    let mut color = image(&color_name).map_err(failed)?;
    let mut orm = image(&orm_name).map_err(failed)?;
    // The bake leaves red empty where the prop has no surface.
    let shown = orm.clone();
    let correction = correct(vibe, &mut color, &mut orm, keep_colors, |x, y| {
        shown.get_pixel(x, y)[0] > 127
    });
    for (name, image) in [(color_name, color), (orm_name, orm)] {
        let mut png = Cursor::new(Vec::new());
        image
            .write_to(&mut png, ImageFormat::Png)
            .map_err(|err| failed(err.to_string()))?;
        glb.set_image(&name, png.get_ref()).map_err(failed)?;
    }
    std::fs::write(prop, glb.write()).map_err(|err| failed(err.to_string()))?;
    Ok(correction)
}

/// The 3D object of the asset file at `path` as the tool made it, before any
/// work on its mesh.
pub fn rough(shop: &Workshop, path: &Path, out: &mut dyn Write) -> Result<Subject, String> {
    let (name, asset) = shop.project.asset::<AssetFile>(path)?;
    let settings = asset.model_settings(path)?;
    let concept = concept_of(shop.project, path, &asset)?;
    let generator = shop.tool_for(settings.generator)?;
    let _ = write!(out, "{name}, seed {}: ", settings.seed);
    let object = match object_from_colab(shop, &concept.image, settings) {
        Some(object) => {
            let _ = writeln!(out, "made on Colab");
            object
        }
        None => generated(shop, generator, &concept.image, settings.seed, out)?,
    };
    Ok(Subject {
        object,
        tilt: settings.tilt,
    })
}

/// The object that the queue made of `image` on Colab, if it did and `settings` do not
/// ask for another generator.
fn object_from_colab(
    shop: &Workshop,
    image: &Reference,
    settings: &ModelSettings,
) -> Option<PathBuf> {
    if settings.generator != Generator::Trellis2 {
        return None;
    }
    let stage = object_stage(shop.stages, shop.colab, image, settings.seed);
    stage.finished().map(|folder| folder.join(GENERATED))
}

/// The 3D object that `tool` makes of `image`, made now unless an earlier run
/// made it.
fn generated(
    shop: &Workshop,
    tool: &dyn ImageTo3d,
    image: &Reference,
    seed: u32,
    out: &mut dyn Write,
) -> Result<PathBuf, String> {
    let info = tool.info();
    let stage = object_stage(shop.stages, info, image, seed);
    if let Some(folder) = stage.finished() {
        let _ = writeln!(out, "generated before");
        return Ok(folder.join(GENERATED));
    }
    let _ = writeln!(out, "generating it with {}", info.model);
    let lock = shop.gpu.reserve(tool.needs_mib(), out)?;
    // Another process may have made it while this one waited.
    let folder = match stage.finished() {
        Some(folder) => folder,
        None => stage.run(|folder| {
            let object = folder.join(GENERATED);
            let image = copy_unchanged(image, folder)?;
            tool.generate(&image, seed, &object, &lock)?;
            if !object.is_file() {
                return Err(format!("{} wrote no object", info.model));
            }
            Ok(())
        })?,
    };
    Ok(folder.join(GENERATED))
}

/// A folder for the files of one Blender run, deleted at the end.
pub(crate) struct Work(pub PathBuf);

impl Work {
    pub fn new() -> Result<Self, String> {
        static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let number = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let folder =
            std::env::temp_dir().join(format!("calyx_gen-{}-{number}", std::process::id()));
        std::fs::create_dir_all(&folder)
            .map_err(|err| format!("cannot create {}: {err}", folder.display()))?;
        Ok(Self(folder))
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
