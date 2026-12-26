//! The `texture` command: a tiling image of a surface, and the maps a PBR
//! material needs beside its color.

use std::io::Write;
use std::path::PathBuf;

use image::{imageops, ImageBuffer, ImageError, Luma, Rgb, RgbImage};
use serde::{Deserialize, Serialize};

use crate::concept::{self, Studio};
use crate::image::{ImageRequest, ToolInfo, Wrap};
use crate::plane::{from_srgb, luminance, to_srgb, Plane};
use crate::project::description;

/// Width and height of a texture.
const SIZE: u32 = 1024;

/// Width and height of one tile in the image for review, which has 3 x 3.
const REVIEW_TILE: u32 = 512;

/// One asset file for a texture.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextureFile {
    /// The surface in plain words, such as "weathered grey wooden planks".
    #[serde(deserialize_with = "description")]
    pub description: String,
    pub material: Material,
    #[serde(default = "one")]
    pub seed: u32,
    /// Multiplies how deep the surface is. Dark parts are the deep ones, and
    /// a negative number makes them the raised ones.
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
}

#[derive(Serialize)]
struct Record<'a> {
    asset: &'a str,
    #[serde(flatten)]
    tool: &'a ToolInfo,
    material: Material,
    relief: f32,
    images: [ImageRecord<'a>; 1],
}

#[derive(Serialize)]
struct ImageRecord<'a> {
    file: &'a str,
    #[serde(flatten)]
    request: &'a ImageRequest,
}

/// Makes the texture set of every asset file in `assets`, with a 3 x 3 tiled
/// image to look at.
pub fn texture(studio: &Studio, assets: &[PathBuf], out: &mut dyn Write) -> Result<(), String> {
    let assets = assets
        .iter()
        .map(|path| studio.project.asset::<TextureFile>(path))
        .collect::<Result<Vec<_>, _>>()?;
    for (name, asset) in &assets {
        let request = ImageRequest {
            prompt: prompt(&asset.description),
            seed: asset.seed.into(),
            width: SIZE,
            height: SIZE,
            wrap: Wrap::All,
            reference: None,
        };
        let _ = write!(out, "{name}: ");
        let path = concept::image(studio, "texture", &request, out)?;
        let source = image::open(&path)
            .map_err(|err| format!("cannot read {}: {err}", path.display()))?
            .to_rgb8();
        write_output(studio, name, asset, &request, &maps(&source, asset))
            .map_err(|err| format!("cannot write the maps of {name}: {err}"))?;
    }
    Ok(())
}

fn prompt(description: &str) -> String {
    format!(
        "{}, seamless tileable texture, photographed straight from above, flat even diffuse \
         lighting, no shadows, small even details without a single one that stands out, no \
         objects, no text, fills the whole frame",
        concept::one_line(description)
    )
}

/// The maps of the surface `source` shows, which has to tile.
pub fn maps(source: &RgbImage, asset: &TextureFile) -> Maps {
    let properties = asset.material.properties();
    let color = without_baked_light(source, properties.baked);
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
    Maps {
        normal: RgbImage::from_fn(width, height, |x, y| {
            let (x, y) = (i64::from(x), i64::from(y));
            let slope_right = (surface.at(x + 1, y) - surface.at(x - 1, y)) * 0.5 * depth;
            let slope_up = (surface.at(x, y - 1) - surface.at(x, y + 1)) * 0.5 * depth;
            let length = (slope_right * slope_right + slope_up * slope_up + 1.0).sqrt();
            Rgb([-slope_right, -slope_up, 1.0].map(|axis| byte(axis / length * 0.5 + 0.5)))
        }),
        orm: RgbImage::from_fn(width, height, |x, y| {
            let (x, y) = (i64::from(x), i64::from(y));
            Rgb([
                byte(occlusion.at(x, y)),
                byte(roughness.at(x, y)),
                byte(properties.metalness),
            ])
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
    studio: &Studio,
    name: &str,
    asset: &TextureFile,
    request: &ImageRequest,
    maps: &Maps,
) -> Result<(), String> {
    let folder = studio.project.output(name)?;
    let text = |err: ImageError| err.to_string();
    maps.color.save(folder.join("color.png")).map_err(text)?;
    maps.height.save(folder.join("height.png")).map_err(text)?;
    maps.normal.save(folder.join("normal.png")).map_err(text)?;
    maps.orm.save(folder.join("orm.png")).map_err(text)?;
    tiled(&maps.color)
        .save(folder.join("tiled.png"))
        .map_err(text)?;
    let record = Record {
        asset: name,
        tool: studio.tool.info(),
        material: asset.material,
        relief: asset.relief,
        images: [ImageRecord {
            file: "color.png",
            request,
        }],
    };
    concept::write_record(&folder, &record)
}
