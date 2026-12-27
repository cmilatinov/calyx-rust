//! The `model` command: turns a concept image into a prop of real size, with
//! few triangles and baked textures.

use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use image::ImageFormat;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::concept::{concept_file, copy_unchanged, prompt, PERSON_PHOTOS};
use crate::correct::{correct, Correction};
use crate::glb::Glb;
use crate::gpu::Gpu;
use crate::hash;
use crate::image::{Reference, ToolInfo};
use crate::image_to_3d::ImageTo3d;
use crate::mesh::{MeshTool, PersonJob, PropJob, Report, PROP, REVIEW, TEXTURES};
use crate::project::{AssetFile, ModelSettings, Project};
use crate::stage::Stages;
use crate::vibe::{Style, Vibe};

/// How many seeds to try before giving up on a prop.
const SEEDS: u32 = 3;

const GENERATED: &str = "generated.glb";

/// What `model` works with.
pub struct Workshop<'a> {
    pub project: &'a Project,
    pub tool: &'a dyn ImageTo3d,
    pub mesh: &'a dyn MeshTool,
    pub gpu: &'a Gpu,
    pub stages: &'a Stages,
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
    /// Of a person, the body and the head.
    #[serde(skip_serializing_if = "Option::is_none")]
    photos: Option<[Reference; 2]>,
    /// The `record.json` of the asset's images.
    record: Value,
}

/// A record as `import` reads it.
#[derive(Deserialize)]
pub(crate) struct Made {
    pub report: Report,
}

/// The files of the prop called `name` in its output folder.
pub(crate) struct Files {
    /// The last part of the asset's name.
    pub leaf: String,
    pub glb: PathBuf,
    pub record: PathBuf,
    review: PathBuf,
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

/// Makes the prop of every asset file in `assets` from its concept image. A
/// broken prop is made again with the next seed, and one that stays broken
/// does not stop the others.
pub fn model(shop: &Workshop, assets: &[PathBuf], out: &mut dyn Write) -> Result<(), String> {
    let style = Style::of(shop.project)?;
    // A mistake in any file shows before the first prop takes its time.
    let assets = assets
        .iter()
        .map(|path| {
            let (name, asset) = shop.project.asset::<AssetFile>(path)?;
            let settings = asset.model_settings(path)?.clone();
            let concept = concept_of(shop.project, &name, &asset, &settings, style.as_ref())?;
            Ok((name, settings, concept))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut broken = Vec::new();
    for (name, settings, concept) in &assets {
        let vibe = style.as_ref().map(|style| &style.vibe);
        if !prop(shop, name, settings, vibe, concept, out)? {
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

/// The chosen concept image of an asset, unless it was made from another
/// description, seed or look than the asset file and the vibe have now.
fn concept_of(
    project: &Project,
    name: &str,
    asset: &AssetFile,
    settings: &ModelSettings,
    style: Option<&Style>,
) -> Result<Concept, String> {
    let folder = project.output(name)?;
    let number = settings.concept.get() as usize;
    let file = concept_file(number, None);
    let image = folder.join(&file);
    let again = |what: &str| format!("{name}: {file} {what}; run `calyx_gen concept`");
    let record: Value = std::fs::read(folder.join("record.json"))
        .ok()
        .filter(|_| image.is_file())
        .and_then(|text| serde_json::from_slice(&text).ok())
        .ok_or_else(|| again("does not exist"))?;
    let made = &record["images"][number - 1];
    let seed = u64::from(asset.seed) + number as u64 - 1;
    let prompt = prompt(asset, style, !made["reference"].is_null());
    if made["prompt"] != prompt || made["seed"] != seed {
        return Err(again("is not what the asset file and the vibe describe"));
    }
    let reference = |path: PathBuf| {
        Ok::<_, String>(Reference {
            sha256: hash::of_file(&path)?,
            path,
        })
    };
    let mut photos = None;
    if asset.person {
        for (index, (_, prompt)) in PERSON_PHOTOS.iter().enumerate() {
            if made["photos"][index]["prompt"] != *prompt {
                return Err(again("has no photos of the body and the head"));
            }
        }
        let [body, head] = PERSON_PHOTOS
            .map(|(photo, _)| reference(folder.join(concept_file(number, Some(photo)))));
        photos = Some([body?, head?]);
    }
    Ok(Concept {
        file,
        image: reference(image)?,
        photos,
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
    for seed in (settings.seed..).take(SEEDS as usize) {
        let _ = write!(out, "{name}, seed {seed}: ");
        let (generated, person) = match &concept.photos {
            None => (generated(shop, &concept.image, seed, out)?, None),
            Some([body, head]) => {
                let object = generated(shop, body, seed, out)?;
                let _ = write!(out, "  the head: ");
                let person = PersonJob {
                    head: generated(shop, head, seed, out)?,
                    head_photo: head.path.clone(),
                    body_photo: body.path.clone(),
                    photo: concept.image.path.clone(),
                };
                (object, Some(person))
            }
        };
        let work = Work::new()?;
        let job = PropJob {
            generated,
            folder: work.0.clone(),
            name: files.leaf.clone(),
            size: settings.size,
            triangles: settings.triangles,
            texture: settings.texture,
            texture_density: vibe.map(|vibe| vibe.texture_density),
            lods: settings.lods.get(),
            person,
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
        // A palette has no skin, and a person has the colors of the photo.
        let correction = vibe
            .filter(|_| concept.photos.is_none())
            .map(|vibe| corrected(vibe, &work.0.join(PROP), &files.leaf))
            .transpose()?;
        let record = Record {
            asset: name,
            tool: shop.tool.info(),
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
        if let Some(motion) = &report.motion {
            let _ = writeln!(out, "  walks at {:.2} m/s", motion.walk_speed);
        }
        return Ok(true);
    }
    Ok(false)
}

/// Moves the textures of the prop in the file `prop` toward `vibe`.
fn corrected(vibe: &Vibe, prop: &Path, name: &str) -> Result<Correction, String> {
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
    let correction = correct(vibe, &mut color, &mut orm, |x, y| {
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

/// The 3D object the tool makes of `image`, made now unless an earlier run
/// made it.
fn generated(
    shop: &Workshop,
    image: &Reference,
    seed: u32,
    out: &mut dyn Write,
) -> Result<PathBuf, String> {
    let info = shop.tool.info();
    let stage = shop
        .stages
        .stage("model", &(image, seed, &info.arguments, info.versions()));
    if let Some(folder) = stage.finished() {
        let _ = writeln!(out, "generated before");
        return Ok(folder.join(GENERATED));
    }
    let _ = writeln!(out, "generating it with {}", info.model);
    let lock = shop.gpu.reserve(shop.tool.needs_mib(), out)?;
    // Another process may have made it while this one waited.
    let folder = match stage.finished() {
        Some(folder) => folder,
        None => stage.run(|folder| {
            let object = folder.join(GENERATED);
            let image = copy_unchanged(image, folder)?;
            shop.tool.generate(&image, seed, &object, &lock)?;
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
