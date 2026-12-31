//! The `sky` command: a panorama that Calyx draws as a sky and lights a scene
//! with, and the directional light that goes with it.

use std::f32::consts::{PI, TAU};
use std::io::Write;
use std::path::{Path, PathBuf};

use image::{DynamicImage, GrayImage, ImageError, Luma, Rgb, Rgb32FImage, RgbImage};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::concept::{self, Studio};
use crate::hash;
use crate::image::{ImageRequest, Reference, ToolInfo, Wrap};
use crate::plane::{from_srgb, to_srgb};
use crate::project::{description, Project};
use crate::stage::Stages;
use crate::texture::Origin;

/// The panorama's size. One of 2816 x 1408 took 105 s and all 8 GB of an
/// RTX 2070, and this one takes 70 s and 5.4 GB.
const WIDTH: u32 = 2048;
const HEIGHT: u32 = WIDTH / 2;

/// The radiance of white in the EXR, its highest. Calyx's tone mapping shows it
/// as nearly white.
const BRIGHTEST: f32 = 6.0;

/// The sun's light on a surface that faces it, from the disc in the image and
/// the directional light together, over the light of the sky on the ground. The
/// image holds neither, so this is a choice: real ones go from 0 behind clouds
/// to about 9 in a clear summer sky.
const SUN_TO_SKY: f32 = 3.0;

/// What a sun is brighter than in its brightest color channel. A flat cloud of
/// sRGB 243 reaches 3.6, and a sunset sun of [255, 220, 130] 4.5.
const SUN_RADIANCE: f32 = 4.0;

/// The radius of the smallest sun, in degrees. Specks as bright as a sun in
/// generated overcast skies stay below 0.2, and the suns are larger than 2.
const SMALLEST_SUN: f32 = 0.3;

/// The most that Calyx counts of a sky's radiance when it lights a scene with it, in
/// `environment/irradiance.wgsl`.
const MOST_LIGHT: f32 = 50.0;

/// The stage that keeps the pictures.
const STAGE: &str = "sky";

/// The panorama as it is seen.
const PANORAMA: &str = "panorama.png";

/// The light that [`colab_sky`](crate::colab_sky) restored. White in the picture is 1.
pub(crate) const LIGHT: &str = "light.exr";

/// One asset file for a sky.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SkyFile {
    /// The sky and the land under it in plain words, such as "clear arctic
    /// sky with a low sun over a flat snowy plain".
    #[serde(deserialize_with = "description")]
    pub description: String,
    #[serde(default = "one")]
    pub seed: u32,
    /// Where the horizon is in the generated image, from 0 at its top to 1,
    /// when it is not found right. The image is stretched to bring it to the
    /// middle.
    pub horizon: Option<f32>,
}

fn one() -> u32 {
    1
}

/// What a panorama becomes.
pub struct Sky {
    /// The panorama as it is seen.
    pub image: RgbImage,
    /// Its linear radiance, for the EXR.
    pub radiance: Rgb32FImage,
    pub sun: Option<Sun>,
}

/// The directional light for the sun of a sky.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Sun {
    /// The unit vector from the scene to the sun.
    pub towards: [f32; 3],
    /// The light's rotation, as `calyx_ctl transform --rotation` takes it.
    pub rotation_euler_deg: [f32; 3],
    /// The `color` of a `ComponentDirectionalLight`.
    pub color: [u8; 4],
    /// Its `intensity`.
    pub intensity: f32,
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
    directional_light: Option<Sun>,
    images: [ImageRecord<'a>; 1],
}

#[derive(Serialize)]
struct ImageRecord<'a> {
    file: &'a str,
    #[serde(flatten)]
    request: &'a Value,
}

/// Makes the panorama of every asset file in `assets`, as `panorama.png` and
/// `sky.exr`, and puts the light of its sun in `record.json`.
pub fn sky(studio: &Studio, assets: &[PathBuf], out: &mut dyn Write) -> Result<(), String> {
    let mut skies = Vec::new();
    for path in assets {
        skies.push(read(studio.project, path)?);
    }
    for (name, asset) in &skies {
        let folder = studio.project.output(name)?;
        let layout = folder.join("layout.png");
        let request = request(asset, &layout)?;
        let _ = write!(out, "{name}: ");
        let path = concept::image(studio, STAGE, &request, out);
        let _ = std::fs::remove_file(&layout);
        let path = path?;
        let made = expand(&open(&path)?.to_rgb8(), asset);
        let origin = Origin {
            tool: studio.tool.info(),
            picture_tool: None,
            units: None,
            request: &serde_json::to_value(&request).expect("requests serialize"),
        };
        write_output(studio.project, name, &origin, made, out)?;
    }
    Ok(())
}

/// The name and content of the asset file at `path`.
fn read(project: &Project, path: &Path) -> Result<(String, SkyFile), String> {
    let (name, asset) = project.asset::<SkyFile>(path)?;
    if asset.horizon.is_some_and(|at| !(0.1..=0.9).contains(&at)) {
        return Err(format!(
            "{}: the horizon has to be from 0.1 to 0.9",
            path.display()
        ));
    }
    Ok((name, asset))
}

/// What the picture of `asset` is made from. The layout it needs goes to `layout`.
fn request(asset: &SkyFile, layout: &Path) -> Result<ImageRequest, String> {
    Ok(ImageRequest {
        prompt: prompt(&asset.description),
        seed: asset.seed.into(),
        width: WIDTH,
        height: HEIGHT,
        wrap: Wrap::LeftRight,
        reference: Some(write_layout(layout)?),
    })
}

fn open(path: &Path) -> Result<DynamicImage, String> {
    image::open(path).map_err(|err| format!("cannot read {}: {err}", path.display()))
}

/// A sky that the developer approved, for the queue.
pub(crate) struct Approved {
    pub name: String,
    pub asset: SkyFile,
    /// The picture as the model made it, before its horizon was moved.
    pub picture: Reference,
    /// What it was made from, as a record has it.
    pub request: Value,
}

/// The sky of the asset file at `path` as `sky` made it with `tool`, unless the asset file
/// changed since.
pub(crate) fn approved(
    project: &Project,
    stages: &Stages,
    tool: &ToolInfo,
    path: &Path,
) -> Result<Approved, String> {
    let (name, asset) = read(project, path)?;
    let again = |what: &str| format!("{name}: its sky {what}; run `calyx_gen sky`");
    let record: Value = std::fs::read(project.made(&name).join("record.json"))
        .ok()
        .and_then(|text| serde_json::from_slice(&text).ok())
        .ok_or_else(|| again("does not exist"))?;
    let layout = project.made(&name).join("layout.png");
    let request = request(&asset, &layout);
    let _ = std::fs::remove_file(&layout);
    let request = request?;
    let made = &record["images"][0];
    if made["prompt"] != request.prompt.as_str() || made["seed"] != request.seed {
        return Err(again("is not what the asset file describes"));
    }
    let folder = concept::image_stage(stages, tool, STAGE, &request)
        .finished()
        .ok_or_else(|| again("was not made on this PC"))?;
    let picture = folder.join(concept::IMAGE);
    // The record does not have the horizon, which changes the picture too.
    let shown = open(&project.made(&name).join(PANORAMA))?.to_rgb8();
    if leveled(&open(&picture)?.to_rgb8(), &asset) != shown {
        return Err(again("is not what the asset file describes"));
    }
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

/// Writes `picture` as the developer saw it, with its horizon in the middle, to `level`.
pub(crate) fn write_level(picture: &Path, asset: &SkyFile, level: &Path) -> Result<(), String> {
    leveled(&open(picture)?.to_rgb8(), asset)
        .save(level)
        .map_err(|err| format!("cannot write {}: {err}", level.display()))
}

/// Writes the sky of `picture` with the [`LIGHT`] in `folder`, in place of the one from this
/// PC. Returns the image to look at.
pub(crate) fn finish(
    project: &Project,
    name: &str,
    picture: &Path,
    asset: &SkyFile,
    origin: &Origin,
    folder: &Path,
    out: &mut dyn Write,
) -> Result<PathBuf, String> {
    let image = leveled(&open(picture)?.to_rgb8(), asset);
    let light = open(&folder.join(LIGHT))?.to_rgb32f();
    if light.dimensions() != image.dimensions() {
        return Err("the light from Colab has another size than the picture".to_string());
    }
    write_output(project, name, origin, restored(image, &light), out)?;
    Ok(project.output(name)?.join(PANORAMA))
}

/// The sky that looks like `image`, with the `light` that a model restored in its white
/// parts. A picture shows everything else as it is.
fn restored(image: RgbImage, light: &Rgb32FImage) -> Sky {
    /// Where a color begins to count as white, and where it is.
    const WHITE: [f32; 2] = [235.0, 253.0];
    let darkest = |shown: &Rgb<u8>| f32::from(shown.0.into_iter().min().unwrap_or(0));
    let mut radiance = radiance(&image);
    // What is nearly white has a brightness in both, which shows how much 1 is. The ground
    // below the middle does not count.
    let above = (image.width() * image.height() / 2) as usize;
    let mut shares: Vec<f32> = image
        .pixels()
        .zip(radiance.pixels().zip(light.pixels()))
        .take(above)
        .filter(|(shown, _)| (WHITE[0]..=WHITE[1]).contains(&darkest(shown)))
        .map(|(_, (own, light))| brightness(own.0) / brightness(light.0))
        .filter(|share| share.is_finite())
        .collect();
    // Without such a color, the picture lost no light.
    if !shares.is_empty() {
        let middle = shares.len() / 2;
        let share = *shares.select_nth_unstable_by(middle, f32::total_cmp).1;
        for ((shown, own), light) in image
            .pixels()
            .zip(radiance.pixels_mut())
            .zip(light.pixels())
        {
            let white = ((darkest(shown) - WHITE[0]) / (WHITE[1] - WHITE[0])).clamp(0.0, 1.0);
            let white = white * white * (3.0 - 2.0 * white);
            for (own, light) in own.0.iter_mut().zip(light.0) {
                *own = (*own * (1.0 - white) + light * share * white).clamp(0.0, MOST_LIGHT);
            }
        }
    }
    with_sun(image, radiance)
}

fn prompt(description: &str) -> String {
    format!(
        "Turn this layout into a photographic 360 degree equirectangular panorama: {}. The \
         horizon is a straight level line at exactly the same height as in the layout, in the \
         middle of the image.",
        concept::one_line(description)
    )
}

/// Writes the image the model sees beside the prompt: a light sky over dark
/// ground. From words alone, the model puts the horizon at two thirds of the
/// height and bends it.
fn write_layout(path: &Path) -> Result<Reference, String> {
    let layout = GrayImage::from_fn(WIDTH, HEIGHT, |_, y| {
        let middle = HEIGHT / 2;
        Luma([if y < middle {
            (130 + 90 * y / middle) as u8
        } else {
            50
        }])
    });
    layout
        .save(path)
        .map_err(|err| format!("cannot write {}: {err}", path.display()))?;
    Ok(Reference {
        path: path.to_path_buf(),
        sha256: hash::of_file(path)?,
    })
}

/// The sky that `source`, a panorama from the model, shows.
pub fn expand(source: &RgbImage, asset: &SkyFile) -> Sky {
    let image = leveled(source, asset);
    let radiance = radiance(&image);
    with_sun(image, radiance)
}

/// The radiance that Calyx shows as `image`.
fn radiance(image: &RgbImage) -> Rgb32FImage {
    Rgb32FImage::from_fn(image.width(), image.height(), |x, y| {
        let shown = image.get_pixel(x, y).0.map(from_srgb);
        Rgb(before_tone_mapping(shown))
    })
}

/// `source` with its horizon in the middle and calm poles.
fn leveled(source: &RgbImage, asset: &SkyFile) -> RgbImage {
    let horizon = asset.horizon.unwrap_or_else(|| find_horizon(source));
    smooth_poles(&level(source, horizon))
}

fn with_sun(image: RgbImage, radiance: Rgb32FImage) -> Sky {
    let sun =
        find_sun(&radiance).map(|(towards, radius)| sunlight(&image, &radiance, towards, radius));
    Sky {
        image,
        radiance,
        sun,
    }
}

/// Where the horizon of `source` is, from 0 at its top to 1: where the colors
/// above and below differ most over the whole width. The layout makes it level,
/// but the model places it from 0.51 to 0.62.
fn find_horizon(source: &RgbImage) -> f32 {
    /// How many rows count on each side.
    const ROWS: u32 = 4;
    let (width, height) = source.dimensions();
    let row = |y: u32| {
        (0..width).fold([0.0; 3], |sum: [f32; 3], x| {
            let pixel = source.get_pixel(x, y);
            [0, 1, 2].map(|channel| sum[channel] + f32::from(pixel[channel]))
        })
    };
    let rows: Vec<_> = (0..height).map(row).collect();
    let side = |first: u32, channel: usize| -> f32 {
        let rows = &rows[first as usize..(first + ROWS) as usize];
        rows.iter().map(|row| row[channel]).sum()
    };
    let step = |y: u32| -> f32 {
        (0..3)
            .map(|channel| (side(y, channel) - side(y - ROWS, channel)).abs())
            .sum()
    };
    let found = (height * 2 / 5..height * 3 / 4).max_by(|a, b| step(*a).total_cmp(&step(*b)));
    found.unwrap_or(height / 2) as f32 / height as f32
}

/// `source` with its rows moved so that the one at `horizon` is in the middle.
fn level(source: &RgbImage, horizon: f32) -> RgbImage {
    let (width, height) = source.dimensions();
    RgbImage::from_fn(width, height, |x, y| {
        let v = (y as f32 + 0.5) / height as f32;
        let from = if v < 0.5 {
            v * 2.0 * horizon
        } else {
            1.0 - (1.0 - v) * 2.0 * (1.0 - horizon)
        };
        let row = (from * height as f32 - 0.5).clamp(0.0, height as f32 - 1.0);
        let (above, share) = (row as u32, row.fract());
        let below = (above + 1).min(height - 1);
        let (above, below) = (source.get_pixel(x, above), source.get_pixel(x, below));
        Rgb([0, 1, 2].map(|channel| {
            let mixed =
                f32::from(above[channel]) * (1.0 - share) + f32::from(below[channel]) * share;
            mixed.round() as u8
        }))
    })
}

/// `source` with a calm top and bottom. All of the top row is one point of the
/// sky, which the model does not know: it draws streaks and a strip of another
/// color there, and they would meet in a star.
fn smooth_poles(source: &RgbImage) -> RgbImage {
    /// How far from a pole the image changes, and how far it is ignored.
    const REACH: f32 = 20.0 * PI / 180.0;
    const IGNORED: f32 = 6.0 * PI / 180.0;
    /// The angle the image is averaged over at a pole.
    const BLUR: f32 = 6.0 * PI / 180.0;
    let (width, height) = source.dimensions();
    let mut smooth = source.clone();
    for y in 0..height {
        let from_top = (y as f32 + 0.5) / height as f32 * PI;
        let angle = from_top.min(PI - from_top);
        if angle >= REACH {
            continue;
        }
        let used = (angle.max(IGNORED) / PI * height as f32) as u32;
        let used = if from_top < PI / 2.0 {
            used
        } else {
            height - 1 - used
        };
        // The same angle covers more of a row the nearer it is to a pole.
        let half = BLUR * (1.0 - angle / REACH) / angle.sin() / TAU * width as f32;
        let half = (half as i64).min(i64::from(width) / 2);
        let row: Vec<_> = (0..width)
            .map(|x| {
                source
                    .get_pixel(x, used)
                    .0
                    .map(|channel| f64::from(from_srgb(channel)))
            })
            .collect();
        let at = |x: i64| row[x.rem_euclid(i64::from(width)) as usize];
        let mut sum = (-half..=half).map(at).fold([0.0; 3], add);
        for x in 0..width {
            let count = (2 * half + 1) as f64;
            smooth.put_pixel(x, y, Rgb(sum.map(|sum| to_srgb((sum / count) as f32))));
            let leaves = at(i64::from(x) - half).map(|channel| -channel);
            sum = add(add(sum, at(i64::from(x) + half + 1)), leaves);
        }
    }
    smooth
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// The scene color that Calyx's ACES tone mapping shows as `shown`, both
/// linear. The generated image looks like a finished photo, so this makes the
/// sky look like it in a game, and gives its bright parts more than 1.
/// White would become 26, so the curve stops at [`BRIGHTEST`]. The curve and
/// its matrices are in `engine/shaders/postprocess/tonemap.wgsl`, and these are
/// the inverse matrices.
fn before_tone_mapping(shown: [f32; 3]) -> [f32; 3] {
    const OUTPUT: [[f32; 3]; 3] = [
        [0.643038, 0.311187, 0.045776],
        [0.059269, 0.931436, 0.009295],
        [0.005962, 0.063930, 0.930118],
    ];
    const INPUT: [[f32; 3]; 3] = [
        [1.764741, -0.675778, -0.088963],
        [-0.147028, 1.160252, -0.013224],
        [-0.036337, -0.162436, 1.198774],
    ];
    let apply = |matrix: [[f32; 3]; 3], color: [f32; 3]| {
        matrix.map(|row| row[0] * color[0] + row[1] * color[1] + row[2] * color[2])
    };
    let curve = apply(OUTPUT, shown).map(|shown| {
        // Solves a v^2 + b v + c = 0, where `shown` is
        // (v (v + 0.0245786) - 0.000090537) / (v (0.983729 v + 0.432951) + 0.238081).
        let shown = shown.clamp(0.0, 1.0);
        let a = 0.983729 * shown - 1.0;
        let b = 0.432951 * shown - 0.0245786;
        let c = 0.238081 * shown + 0.000090537;
        ((-b - (b * b - 4.0 * a * c).sqrt()) / (2.0 * a)).min(BRIGHTEST)
    });
    apply(INPUT, curve).map(|channel| channel.max(0.0))
}

/// The unit direction that the point `x`, `y` of a panorama shows, by
/// `docs/design/rendering/skies.md`.
fn direction(x: f32, y: f32, width: u32, height: u32) -> [f32; 3] {
    let longitude = (x / width as f32 - 0.5) * TAU;
    let latitude = (0.5 - y / height as f32) * PI;
    [
        latitude.cos() * longitude.cos(),
        latitude.sin(),
        -latitude.cos() * longitude.sin(),
    ]
}

/// The direction and the radius in radians of the widest bright circle that
/// fits in the sky, or none for a sky without a sun. Blurring finds a wide
/// cloud instead, and the middle of all bright pixels is too low when haze
/// joins a sun to the horizon. The horizon does not bound the circle, so that a
/// sun it cuts off is not found too high.
fn find_sun(radiance: &Rgb32FImage) -> Option<([f32; 3], f32)> {
    let (width, height) = radiance.dimensions();
    let middle = height / 2;
    let seen = |x: u32, y: u32| direction(x as f32 + 0.5, y as f32 + 0.5, width, height);

    // How bright each pixel that a sun can have is, and how bright the
    // brightest are. As much as the smallest sun covers is left out, so that a
    // few specks do not count.
    let level = |x: u32, y: u32| {
        let light = radiance.get_pixel(x, y).0;
        let is_sun = light.iter().any(|channel| *channel > SUN_RADIANCE);
        is_sun.then(|| light.iter().sum::<f32>())
    };
    let mut levels: Vec<_> = (0..middle)
        .flat_map(|y| (0..width).filter_map(move |x| level(x, y)))
        .collect();
    levels.sort_by(|a, b| b.total_cmp(a));
    let smallest = PI * (SMALLEST_SUN / 180.0 * height as f32).powi(2);
    let brightest = *levels.get(smallest as usize)?;
    // Haze that joins a sun to the horizon is nearly as bright, but yellower.
    let is_bright = |x: u32, y: u32| level(x, y).is_some_and(|level| level > 0.9 * brightest);

    let mut bright = Vec::new();
    let mut around = Vec::new();
    for y in 0..middle {
        for x in 0..width {
            if is_bright(x, y) {
                bright.push(seen(x, y));
            } else if is_bright((x + 1) % width, y)
                || is_bright((x + width - 1) % width, y)
                || (y > 0 && is_bright(x, y - 1))
                || (y + 1 < middle && is_bright(x, y + 1))
            {
                around.push(seen(x, y));
            }
        }
    }

    let cosine = |a: &[f32; 3], b: &[f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let mut sun = None;
    // The cosine of the radius: the smaller it is, the wider the circle.
    let mut best = SMALLEST_SUN.to_radians().cos();
    // What bounded the last circle most likely bounds the next one too, which
    // saves looking at the others.
    let mut last = around.first()?;
    for centre in &bright {
        if cosine(centre, last) >= best {
            continue;
        }
        let mut nearest = -1.0;
        for edge in &around {
            let cosine = cosine(centre, edge);
            if cosine > nearest {
                nearest = cosine;
                last = edge;
                if nearest >= best {
                    break;
                }
            }
        }
        if nearest < best {
            best = nearest;
            sun = Some((*centre, nearest.acos()));
        }
    }
    sun
}

/// The light for the sun that covers `radius` radians around `towards`.
fn sunlight(image: &RgbImage, radiance: &Rgb32FImage, towards: [f32; 3], radius: f32) -> Sun {
    let (width, height) = image.dimensions();
    let middle = height / 2;
    // The disc and its glow.
    let reach = radius.max(15.0_f32.to_radians()).cos();

    // The disc itself is white, so its color comes from the glow around it.
    let mut glow = [0.0; 3];
    // The light of the sky on the ground, and of the disc on a surface that
    // faces the sun. The disc is what is brighter than 1 near the sun, so a
    // warm one counts as a white one does.
    let mut on_ground = 0.0;
    let mut from_disc = 0.0;
    let texel = TAU / width as f32 * PI / height as f32;
    for y in 0..middle {
        for x in 0..width {
            let seen = direction(x as f32 + 0.5, y as f32 + 0.5, width, height);
            let light = radiance.get_pixel(x, y).0;
            let across = (1.0 - seen[1] * seen[1]).sqrt();
            let brightness = brightness(light);
            on_ground += brightness * seen[1] * across * texel;

            let pixel = image.get_pixel(x, y).0;
            let near = seen.iter().zip(&towards).map(|(a, b)| a * b).sum::<f32>();
            if near < reach {
                continue;
            }
            from_disc += (brightness - 1.0).max(0.0) * near * across * texel;
            if pixel.iter().any(|channel| *channel < 250) {
                let shown = pixel.map(from_srgb);
                let weight = shown.iter().sum::<f32>().powi(4) * across;
                for channel in 0..3 {
                    glow[channel] += shown[channel] * weight;
                }
            }
        }
    }
    // The blue of the sky is in the glow, and sunlight is never blue.
    let [red, green, blue] = glow;
    let green = green.min(red);
    let blue = blue.min(green);
    let color = [red, green, blue].map(|channel| {
        if red > 0.0 {
            (channel / red * 255.0).round() as u8
        } else {
            255
        }
    });
    Sun {
        towards,
        // A directional light shines along its +Z axis.
        rotation_euler_deg: [
            towards[1].asin().to_degrees(),
            (-towards[0]).atan2(-towards[2]).to_degrees(),
            0.0,
        ],
        color: [color[0], color[1], color[2], 255],
        // The disc in the sky lights the scene already, so its share is left
        // out: the sun would count twice. The engine multiplies the intensity
        // by the color, which would make a warm sun darker.
        intensity: (SUN_TO_SKY * on_ground - from_disc).max(0.0)
            / brightness(color.map(|channel| f32::from(channel) / 255.0)),
    }
}

fn brightness(light: [f32; 3]) -> f32 {
    0.2126 * light[0] + 0.7152 * light[1] + 0.0722 * light[2]
}

/// Writes `sky` to the folder of the asset called `name`.
fn write_output(
    project: &Project,
    name: &str,
    origin: &Origin,
    sky: Sky,
    out: &mut dyn Write,
) -> Result<(), String> {
    if sky.sun.is_none() {
        let _ = writeln!(out, "{name}: no sun found, so it gets no directional light");
    }
    let folder = project.output(name)?;
    let failed = |err: ImageError| format!("cannot write the sky {name}: {err}");
    sky.image.save(folder.join(PANORAMA)).map_err(failed)?;
    sky.radiance.save(folder.join("sky.exr")).map_err(failed)?;
    let record = Record {
        asset: name,
        tool: origin.tool,
        picture_tool: origin.picture_tool,
        units: origin.units,
        directional_light: sky.sun,
        images: [ImageRecord {
            file: PANORAMA,
            request: origin.request,
        }],
    };
    concept::write_record(&folder, &record)
}
