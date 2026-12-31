//! The `texture` command: a tiling image of a surface, and the maps a PBR
//! material needs beside its color.

use std::io::Write;
use std::path::{Path, PathBuf};

use image::{imageops, DynamicImage, ImageBuffer, ImageError, Luma, Rgb, RgbImage};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use calyx_authoring::TYPE_MATERIAL;

use crate::colab_texture::FILES;
use crate::concept::{self, Studio};
use crate::correct::{correct, Correction};
use crate::hash;
use crate::image::{ImageRequest, Reference, ToolInfo, Wrap};
use crate::import::{asset_id, write_meta, write_repeating_meta};
use crate::material::pbr_material;
use crate::plane::{from_srgb, luminance, to_srgb, Plane};
use crate::project::{description, Project, ASSET_PREFIX};
use crate::stage::Stages;
use crate::vibe::{Style, Vibe};

/// Width and height of a texture made on this PC. The [queue](crate::queue) doubles it.
pub const SIZE: u32 = 1024;

/// Width and height of one tile in the image for review, which has 3 x 3.
const REVIEW_TILE: u32 = 512;

/// The image for review.
const TILED: &str = "tiled.png";

/// The stage that keeps the pictures.
const STAGE: &str = "texture";

/// One asset file for a texture.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TextureFile {
    /// The surface in plain words, such as "weathered grey wooden planks".
    #[serde(deserialize_with = "description")]
    pub description: String,
    pub material: Material,
    #[serde(default = "one")]
    pub seed: u32,
    /// Multiplies how deep the surface is. Dark parts are the deep ones, and
    /// a negative number makes them the raised ones. The queue's generator sees
    /// which ones are, so only the size of the number counts there.
    #[serde(default = "normal_relief")]
    pub relief: f32,
}

fn one() -> u32 {
    1
}

fn normal_relief() -> f32 {
    1.0
}

/// What a surface is made of. An image shows neither its metalness nor its
/// roughness, so they follow from this.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Material {
    Metal,
    PaintedMetal,
    Wood,
    /// Also concrete, brick and plaster.
    Stone,
    Ground,
    Snow,
    Ice,
    Fabric,
    Plastic,
}

struct Properties {
    metalness: f32,
    /// The mean roughness.
    roughness: f32,
    /// Light changes over more than this share of the tile's width are baked
    /// in. Bare metal and ice show blurred reflections, which are narrower than
    /// the stains and planks of other materials.
    baked: f32,
    /// The height between its deepest and highest parts, in tile widths, when
    /// the deepest are less than half as bright.
    depth: f32,
}

impl Material {
    fn properties(self) -> Properties {
        const BROAD: f32 = 0.08;
        const NARROW: f32 = 0.025;
        let (metalness, roughness, depth, baked) = match self {
            Self::Metal => (1.0, 0.4, 0.004, NARROW),
            Self::PaintedMetal => (0.0, 0.5, 0.003, BROAD),
            Self::Wood => (0.0, 0.75, 0.008, BROAD),
            Self::Stone => (0.0, 0.85, 0.008, BROAD),
            Self::Ground => (0.0, 0.95, 0.02, BROAD),
            Self::Snow => (0.0, 0.8, 0.02, BROAD),
            Self::Ice => (0.0, 0.2, 0.01, NARROW),
            Self::Fabric => (0.0, 0.95, 0.004, BROAD),
            Self::Plastic => (0.0, 0.45, 0.003, BROAD),
        };
        Properties {
            metalness,
            roughness,
            depth,
            baked,
        }
    }
}

/// The maps of a surface. Each one tiles.
pub struct Maps {
    pub color: RgbImage,
    /// White is high.
    pub height: ImageBuffer<Luma<u16>, Vec<u16>>,
    /// In tangent space, with +Y up the image.
    pub normal: RgbImage,
    /// Occlusion in R, roughness in G and metalness in B, as glTF packs them.
    pub orm: RgbImage,
    /// How the color and the roughness were moved toward the vibe.
    pub correction: Option<Correction>,
}

/// What made a texture or a sky, for its record.
pub(crate) struct Origin<'a> {
    pub tool: &'a ToolInfo,
    /// What made the picture, when `tool` made only the maps.
    pub picture_tool: Option<&'a ToolInfo>,
    /// The Colab units it used.
    pub units: Option<f64>,
    /// What the picture was made from.
    pub request: &'a Value,
}

#[derive(Serialize)]
struct Record<'a> {
    asset: &'a str,
    #[serde(flatten)]
    tool: &'a ToolInfo,
    #[serde(skip_serializing_if = "Option::is_none")]
    picture_tool: Option<&'a ToolInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    units: Option<f64>,
    material: Material,
    relief: f32,
    correction: &'a Option<Correction>,
    /// The width of one repeat that gives the vibe's texture density at [`SIZE`].
    #[serde(skip_serializing_if = "Option::is_none")]
    meters: Option<f32>,
    images: [ImageRecord<'a>; 1],
}

#[derive(Serialize)]
struct ImageRecord<'a> {
    file: &'a str,
    #[serde(flatten)]
    request: &'a Value,
}

/// Makes the texture set of every asset file in `assets`, with a 3 x 3 tiled
/// image to look at.
pub fn texture(studio: &Studio, assets: &[PathBuf], out: &mut dyn Write) -> Result<(), String> {
    let assets = assets
        .iter()
        .map(|path| studio.project.asset::<TextureFile>(path))
        .collect::<Result<Vec<_>, _>>()?;
    let style = Style::of(studio.project)?;
    let vibe = style.as_ref().map(|style| &style.vibe);
    for (name, asset) in &assets {
        let request = request(asset, style.as_ref());
        let _ = write!(out, "{name}: ");
        let path = concept::image(studio, STAGE, &request, out)?;
        let maps = maps(&open(&path)?.to_rgb8(), asset, vibe);
        let origin = Origin {
            tool: studio.tool.info(),
            picture_tool: None,
            units: None,
            request: &serde_json::to_value(&request).expect("requests serialize"),
        };
        write_output(studio.project, name, asset, vibe, &origin, &maps)
            .map_err(|err| format!("cannot write the maps of {name}: {err}"))?;
    }
    Ok(())
}

fn request(asset: &TextureFile, style: Option<&Style>) -> ImageRequest {
    ImageRequest {
        prompt: prompt(&asset.description, style),
        seed: asset.seed.into(),
        width: SIZE,
        height: SIZE,
        wrap: Wrap::All,
        reference: None,
    }
}

fn open(path: &Path) -> Result<DynamicImage, String> {
    image::open(path).map_err(|err| format!("cannot read {}: {err}", path.display()))
}

/// A texture that the developer approved, for the queue.
pub(crate) struct Approved {
    pub name: String,
    pub asset: TextureFile,
    /// The picture before its baked light was evened out.
    pub picture: Reference,
    /// What it was made from, as a record has it.
    pub request: Value,
}

/// The texture of the asset file at `path` as `texture` made it with `tool`, unless the
/// asset file or the look of the vibe changed since.
pub(crate) fn approved(
    project: &Project,
    stages: &Stages,
    tool: &ToolInfo,
    path: &Path,
) -> Result<Approved, String> {
    let (name, asset) = project.asset::<TextureFile>(path)?;
    let request = request(&asset, Style::of(project)?.as_ref());
    let again = |what: &str| format!("{name}: its texture {what}; run `calyx_gen texture`");
    let record: Value = std::fs::read(project.made(&name).join("record.json"))
        .ok()
        .and_then(|text| serde_json::from_slice(&text).ok())
        .ok_or_else(|| again("does not exist"))?;
    let made = &record["images"][0];
    if made["prompt"] != request.prompt.as_str() || made["seed"] != request.seed {
        return Err(again("is not what the asset file and the vibe describe"));
    }
    let folder = concept::image_stage(stages, tool, STAGE, &request)
        .finished()
        .ok_or_else(|| again("was not made on this PC"))?;
    let picture = folder.join(concept::IMAGE);
    Ok(Approved {
        picture: Reference {
            sha256: hash::of_file(&picture)?,
            path: picture,
        },
        request: serde_json::to_value(&request).expect("requests serialize"),
        name,
        asset,
    })
}

/// Finishes the maps that [`colab_texture`](crate::colab_texture) wrote to `folder`, and
/// writes them in place of the ones from this PC. Returns the image to look at.
pub(crate) fn finish(
    project: &Project,
    name: &str,
    asset: &TextureFile,
    origin: &Origin,
    folder: &Path,
) -> Result<PathBuf, String> {
    let style = Style::of(project)?;
    let vibe = style.as_ref().map(|style| &style.vibe);
    let maps = made_maps(folder, asset, vibe)?;
    write_output(project, name, asset, vibe, origin, &maps)
        .map_err(|err| format!("cannot write the maps of {name}: {err}"))?;
    Ok(project.output(name)?.join(TILED))
}

/// The maps in `folder` with the metalness and relief that `asset` sets, moved toward
/// `vibe`.
fn made_maps(folder: &Path, asset: &TextureFile, vibe: Option<&Vibe>) -> Result<Maps, String> {
    let [color, height, normal, roughness, occlusion] =
        FILES.map(|name| open(&folder.join(format!("{name}.png"))));
    let properties = asset.material.properties();
    let mut color = without_baked_light(&color?.to_rgb8(), properties.baked);
    let (width, rows) = color.dimensions();
    let (roughness, occlusion) = (roughness?.to_rgb8(), occlusion?.to_rgb8());
    let normal = normal?.to_rgb8();
    let height = height?.to_luma16();
    let sizes = [
        roughness.dimensions(),
        occlusion.dimensions(),
        normal.dimensions(),
    ];
    if sizes.iter().any(|size| *size != (width, rows)) || height.dimensions() != (width, rows) {
        return Err("the maps from Colab differ in size".to_string());
    }
    // The generator gives grey values as three channels that differ slightly.
    let grey =
        |pixel: &Rgb<u8>| (pixel.0.iter().map(|&value| u32::from(value)).sum::<u32>() / 3) as u8;
    let mut orm = RgbImage::from_fn(width, rows, |x, y| {
        let metalness = (properties.metalness * 255.0) as u8;
        Rgb([
            grey(occlusion.get_pixel(x, y)),
            grey(roughness.get_pixel(x, y)),
            metalness,
        ])
    });
    let correction = vibe.map(|vibe| correct(vibe, &mut color, &mut orm, false, |_, _| true));
    let relief = asset.relief.abs();
    let normal = RgbImage::from_fn(width, rows, |x, y| {
        let [right, up, out] = normal
            .get_pixel(x, y)
            .0
            .map(|axis| f32::from(axis) / 127.5 - 1.0);
        let (right, up, out) = (right * relief, up * relief, out.max(0.01));
        let length = (right * right + up * up + out * out).sqrt();
        Rgb([right, up, out].map(|axis| ((axis / length * 0.5 + 0.5) * 255.0).round() as u8))
    });
    Ok(Maps {
        color,
        height,
        normal,
        orm,
        correction,
    })
}

fn prompt(description: &str, style: Option<&Style>) -> String {
    let mut prompt = format!(
        "{}, seamless tileable texture, photographed straight from above, flat even diffuse \
         lighting, no shadows, small even details without a single one that stands out, no \
         objects, no text, fills the whole frame",
        concept::one_line(description)
    );
    if let Some(style) = style {
        prompt.push_str(", ");
        prompt.push_str(&style.surface_words());
    }
    prompt
}

/// The maps of the surface `source` shows, which has to tile, moved toward
/// `vibe`.
pub fn maps(source: &RgbImage, asset: &TextureFile, vibe: Option<&Vibe>) -> Maps {
    let properties = asset.material.properties();
    let mut color = without_baked_light(source, properties.baked);
    let (width, height) = source.dimensions();

    // Dark parts are taken as the deep ones. An 8-bit image has steps, which
    // the slight blur keeps out of the normals.
    let mut surface = luminance(&color).map(|value| (value + 0.01).ln());
    if asset.relief < 0.0 {
        surface = surface.map(|value| -value);
    }
    let (surface, range) = surface.blur(1.0).stretch();
    // A surface of nearly one tone is nearly flat. Without this, its noise would
    // be as deep as the gaps between planks.
    let contrast = range.min(1.0);
    let depth = asset.relief.abs() * properties.depth * contrast * width as f32;
    let occlusion = occlusion(&surface, depth);

    // Deep parts hold dirt and get no wear, so they are rougher.
    let smooth = surface.blur(2.0);
    let mean = smooth.mean();
    let roughness = smooth
        .map(|value| (properties.roughness + 0.3 * contrast * (mean - value)).clamp(0.05, 1.0));

    let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut orm = RgbImage::from_fn(width, height, |x, y| {
        let (x, y) = (i64::from(x), i64::from(y));
        Rgb([
            byte(occlusion.at(x, y)),
            byte(roughness.at(x, y)),
            byte(properties.metalness),
        ])
    });
    let correction = vibe.map(|vibe| correct(vibe, &mut color, &mut orm, false, |_, _| true));
    Maps {
        correction,
        orm,
        normal: RgbImage::from_fn(width, height, |x, y| {
            let (x, y) = (i64::from(x), i64::from(y));
            let slope_right = (surface.at(x + 1, y) - surface.at(x - 1, y)) * 0.5 * depth;
            let slope_up = (surface.at(x, y - 1) - surface.at(x, y + 1)) * 0.5 * depth;
            let length = (slope_right * slope_right + slope_up * slope_up + 1.0).sqrt();
            Rgb([-slope_right, -slope_up, 1.0].map(|axis| byte(axis / length * 0.5 + 0.5)))
        }),
        height: ImageBuffer::from_fn(width, height, |x, y| {
            Luma([(surface.at(x.into(), y.into()) * 65535.0).round() as u16])
        }),
        color,
    }
}

/// `source` with its changes of light and tint over more than `baked` of its
/// width evened out. A bright side, a vignette or a reflection of a room would
/// show as a pattern when the image repeats, and would be lit again by the
/// game's lights.
fn without_baked_light(source: &RgbImage, baked: f32) -> RgbImage {
    let broad = source.width() as f32 * baked;
    let channels = [0, 1, 2].map(|channel| {
        let light = Plane::from_image(source, |pixel| (from_srgb(pixel[channel]) + 0.01).ln());
        let blurred = light.blur(broad);
        let mean = blurred.mean();
        light.zip(&blurred, |value, blurred| {
            (value - blurred + mean).exp() - 0.01
        })
    });
    RgbImage::from_fn(source.width(), source.height(), |x, y| {
        Rgb([0, 1, 2].map(|channel: usize| to_srgb(channels[channel].at(x.into(), y.into()))))
    })
}

/// How much of the ambient light reaches each point of `surface`, whose
/// heights are 0 to 1 and `depth` pixels apart. A point below its
/// surroundings loses more the steeper they rise.
fn occlusion(surface: &Plane, depth: f32) -> Plane {
    let mut open = surface.map(|_| 1.0);
    for reach in [2.0, 6.0, 18.0] {
        let around = surface.blur(reach);
        let rise = around.zip(surface, |around, value| {
            (around - value).max(0.0) * depth / reach
        });
        open = open.zip(&rise, |open, rise| open / (1.0 + rise));
    }
    open
}

/// `image` 3 x 3 times, to look for seams and repeats.
fn tiled(image: &RgbImage) -> RgbImage {
    let tile = imageops::thumbnail(image, REVIEW_TILE, REVIEW_TILE);
    RgbImage::from_fn(REVIEW_TILE * 3, REVIEW_TILE * 3, |x, y| {
        *tile.get_pixel(x % REVIEW_TILE, y % REVIEW_TILE)
    })
}

fn write_output(
    project: &Project,
    name: &str,
    asset: &TextureFile,
    vibe: Option<&Vibe>,
    origin: &Origin,
    maps: &Maps,
) -> Result<(), String> {
    let folder = project.output(name)?;
    let leaf = name.rsplit('/').next().unwrap_or(name);
    let map = |map: &str| format!("{ASSET_PREFIX}/{name}/{map}");
    let file = |err: std::io::Error| err.to_string();
    for name in ["color", "normal", "orm", "height"] {
        write_repeating_meta(&folder, &map(name)).map_err(file)?;
    }
    let [color, normal, orm] = ["color", "normal", "orm"].map(|name| asset_id(&map(name)));
    let material = pbr_material(color, normal, orm);
    std::fs::write(folder.join(format!("{leaf}.cxmat")), material).map_err(file)?;
    write_meta(&folder, &map(leaf), TYPE_MATERIAL, Vec::new()).map_err(file)?;
    let text = |err: ImageError| err.to_string();
    maps.color.save(folder.join("color.png")).map_err(text)?;
    maps.height.save(folder.join("height.png")).map_err(text)?;
    maps.normal.save(folder.join("normal.png")).map_err(text)?;
    maps.orm.save(folder.join("orm.png")).map_err(text)?;
    tiled(&maps.color).save(folder.join(TILED)).map_err(text)?;
    let record = Record {
        asset: name,
        tool: origin.tool,
        picture_tool: origin.picture_tool,
        units: origin.units,
        material: asset.material,
        relief: asset.relief,
        correction: &maps.correction,
        meters: vibe.map(Vibe::tile_meters),
        images: [ImageRecord {
            file: "color.png",
            request: origin.request,
        }],
    };
    concept::write_record(&folder, &record)
}
