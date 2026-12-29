//! The look and feel that all assets of a project share, in its
//! `asset_sources/vibe.toml`, and the style sheets to choose one look from.

use std::io::Write;
use std::path::Path;

use image::imageops::{self, FilterType};
use image::{Rgb, RgbImage};
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::concept::{self, one_line, write_record, Studio};
use crate::hash;
use crate::image::{ImageRequest, Reference, ToolInfo, Wrap};
use crate::project::Project;

/// The name of the vibe's file and output folder.
const NAME: &str = "vibe";

/// How many style sheets there are to choose from.
const SHEETS: usize = 4;

/// A project's `vibe.toml`. The agents that make a scene read all of it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vibe {
    /// What a player should feel, and where the game takes place.
    pub feeling: String,
    /// What should not appear. An image model draws what a prompt names, also
    /// after "no", so this is only for the agents that write and judge.
    pub avoid: String,
    /// The colors that everything is moved toward.
    #[serde(deserialize_with = "palette")]
    pub palette: Vec<Hex>,
    /// The light of a scene. Images of assets have flat light, since the game
    /// lights them.
    pub light: String,
    pub shapes: String,
    pub materials: String,
    /// From 0, new and clean, to 1, falling apart.
    #[serde(deserialize_with = "share")]
    pub wear: f32,
    pub detail: String,
    /// The lowest and the highest roughness.
    #[serde(deserialize_with = "range")]
    pub roughness: [f32; 2],
    /// Texture pixels per meter.
    #[serde(deserialize_with = "density")]
    pub texture_density: f32,
    pub sound: String,
    pub music: String,
    /// What the style sheets show, each with its article.
    pub props: [String; 5],
    /// Four ways to draw them, one for each style sheet.
    pub looks: [String; SHEETS],
    /// The seed of the style sheets.
    #[serde(default = "one")]
    pub seed: u32,
    /// The number of the chosen style sheet.
    #[serde(default, deserialize_with = "sheet")]
    pub sheet: Option<usize>,
    /// The assets a new one is photographed beside, such as `props/crate`.
    #[serde(default)]
    pub approved: Vec<String>,
}

/// A color, written as `"#8fa3ad"`.
#[derive(Clone, Copy, Debug)]
pub struct Hex(pub [u8; 3]);

impl Hex {
    pub fn read(text: &str) -> Result<Self, String> {
        text.strip_prefix('#')
            .filter(|digits| digits.len() == 6)
            .and_then(|digits| u32::from_str_radix(digits, 16).ok())
            .map(|number| {
                let [_, r, g, b] = number.to_be_bytes();
                Self([r, g, b])
            })
            .ok_or_else(|| format!("{text:?} is no color like #8fa3ad"))
    }
}

fn one() -> u32 {
    1
}

fn palette<'de, D: Deserializer<'de>>(value: D) -> Result<Vec<Hex>, D::Error> {
    let texts = Vec::<String>::deserialize(value)?;
    if texts.is_empty() {
        return Err(D::Error::custom("the palette is empty"));
    }
    texts
        .iter()
        .map(|text| Hex::read(text).map_err(D::Error::custom))
        .collect()
}

fn share<'de, D: Deserializer<'de>>(value: D) -> Result<f32, D::Error> {
    f32::deserialize(value).and_then(|share| {
        let good = (0.0..=1.0).contains(&share);
        good.then_some(share)
            .ok_or_else(|| D::Error::custom("wear has to be from 0 to 1"))
    })
}

fn range<'de, D: Deserializer<'de>>(value: D) -> Result<[f32; 2], D::Error> {
    <[f32; 2]>::deserialize(value).and_then(|range| {
        let good = 0.0 <= range[0] && range[0] < range[1] && range[1] <= 1.0;
        good.then_some(range)
            .ok_or_else(|| D::Error::custom("roughness has to be two rising numbers from 0 to 1"))
    })
}

fn density<'de, D: Deserializer<'de>>(value: D) -> Result<f32, D::Error> {
    f32::deserialize(value).and_then(|density| {
        let good = (16.0..=4096.0).contains(&density);
        good.then_some(density)
            .ok_or_else(|| D::Error::custom("texture_density has to be from 16 to 4096"))
    })
}

fn sheet<'de, D: Deserializer<'de>>(value: D) -> Result<Option<usize>, D::Error> {
    let number = usize::deserialize(value)?;
    if !(1..=SHEETS).contains(&number) {
        return Err(D::Error::custom("sheet has to be from 1 to 4"));
    }
    Ok(Some(number))
}

/// A vibe with the look that was chosen, for the images of assets.
pub struct Style {
    pub vibe: Vibe,
    pub look: String,
    /// Pieces of the chosen style sheet, for the image model to look at.
    pub swatches: Reference,
}

impl Style {
    /// The style of `project`, if it has a vibe. Its style sheet has to be
    /// chosen, and still be what the vibe describes.
    pub fn of(project: &Project) -> Result<Option<Self>, String> {
        let Some(vibe) = Vibe::of(project)? else {
            return Ok(None);
        };
        let make = "run `calyx_gen concept` on vibe.toml, look at the style sheets";
        let number = vibe
            .sheet
            .ok_or_else(|| format!("no style sheet is chosen: {make} and set `sheet`"))?;
        let index = number - 1;
        let folder = project.output(NAME)?;
        let swatches = folder.join(swatches_file(index));
        let record: Value = std::fs::read(folder.join("record.json"))
            .ok()
            .filter(|_| swatches.is_file())
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default();
        let made = &record["images"][index];
        let request = vibe.sheet_request(index);
        if made["prompt"] != request.prompt || made["seed"] != request.seed {
            return Err(format!(
                "{} is not what vibe.toml describes: {make} and check `sheet`",
                sheet_file(index)
            ));
        }
        Ok(Some(Self {
            look: vibe.looks[index].clone(),
            swatches: Reference {
                sha256: hash::of_file(&swatches)?,
                path: swatches,
            },
            vibe,
        }))
    }

    /// What a prop's prompt says about the style.
    pub fn prop_words(&self) -> String {
        self.vibe.prop_words(&self.look)
    }

    /// What a texture's prompt says about it. The shapes and materials are those
    /// of objects.
    pub fn surface_words(&self) -> String {
        [&self.look, self.vibe.wear_words()]
            .map(one_line)
            .join(", ")
    }
}

impl Vibe {
    /// Whether `path` is the vibe's file and not that of an asset.
    pub fn is_at(project: &Project, path: &Path) -> bool {
        project.name_of(path).is_ok_and(|name| name == NAME)
    }

    /// The vibe of `project`, if it has one.
    pub fn of(project: &Project) -> Result<Option<Self>, String> {
        let path = project.sources().join("vibe.toml");
        if !path.exists() {
            return Ok(None);
        }
        Ok(Some(project.asset(&path)?.1))
    }

    /// The width of a texture whose pixels have the vibe's density.
    pub fn tile_meters(&self) -> f32 {
        crate::texture::SIZE as f32 / self.texture_density
    }

    fn wear_words(&self) -> &'static str {
        match self.wear {
            ..0.15 => "new and clean",
            ..0.4 => "lightly worn",
            ..0.7 => "worn",
            _ => "heavily worn",
        }
    }

    /// The words that a prop's image and a style sheet share.
    fn prop_words(&self, look: &str) -> String {
        [
            look,
            &self.shapes,
            &self.materials,
            self.wear_words(),
            &self.detail,
            &format!("in the colors {}", self.palette_words()),
        ]
        .map(one_line)
        .join(", ")
    }

    /// The image model knows colors by their numbers.
    fn palette_words(&self) -> String {
        let colors = self
            .palette
            .iter()
            .map(|Hex([red, green, blue])| format!("#{red:02x}{green:02x}{blue:02x}"));
        colors.collect::<Vec<_>>().join(" ")
    }

    /// What the style sheet with the look `index` shows.
    fn sheet_request(&self, index: usize) -> ImageRequest {
        ImageRequest {
            prompt: format!(
                "{look}, video game prop concept sheet of five separate objects in one row with \
                 space between them: {props}, every object whole and fully visible, three-quarter \
                 view from slightly above, plain light grey background, flat even diffuse \
                 lighting, no shadows, no text, {words}",
                look = one_line(&self.looks[index]),
                props = self.props.each_ref().map(|prop| one_line(prop)).join(", "),
                words = self.prop_words(&self.looks[index])
            ),
            seed: self.seed.into(),
            width: 1024,
            height: 576,
            wrap: Wrap::None,
            reference: None,
        }
    }
}

#[derive(Serialize)]
struct Record<'a> {
    #[serde(flatten)]
    tool: &'a ToolInfo,
    images: Vec<ImageRecord>,
}

#[derive(Serialize)]
struct ImageRecord {
    file: String,
    #[serde(flatten)]
    request: ImageRequest,
}

fn sheet_file(index: usize) -> String {
    format!("sheet-{}.png", index + 1)
}

fn swatches_file(index: usize) -> String {
    format!("sheet-{}-swatches.png", index + 1)
}

/// Squares cut from the five props of `sheet` and mixed. With a whole sheet as
/// its reference the image model builds the sheet's props into every new one.
/// These show the same colors, brushwork and wear without a whole object.
fn swatches(sheet: &RgbImage) -> RgbImage {
    /// The side of a square, in pixels.
    const SIDE: u32 = 64;
    /// How many squares each prop gives, and how many props there are.
    const COUNT: u32 = 5;
    let background = sheet[(0, 0)];
    let is_prop = |pixel: &Rgb<u8>| {
        let differences = (0..3).map(|channel| pixel[channel].abs_diff(background[channel]));
        differences.map(u32::from).sum::<u32>() > 60
    };
    let strip = sheet.width() / COUNT;
    let mut result = RgbImage::new(COUNT * SIDE, COUNT * SIDE);
    for prop in 0..COUNT {
        // The props stand in one row, so each has its strip of the sheet.
        let left = prop * strip;
        let mut squares = Vec::new();
        for y in (0..=sheet.height() - SIDE).step_by(16) {
            for x in (left..=left + strip - SIDE).step_by(16) {
                let square = imageops::crop_imm(sheet, x, y, SIDE, SIDE).to_image();
                let covered = square.pixels().filter(|pixel| is_prop(pixel)).count();
                squares.push((covered, square));
            }
        }
        let best = squares.iter().map(|(covered, _)| *covered).max();
        squares.retain(|(covered, _)| covered * 10 >= best.unwrap_or(0) * 9);
        for row in 0..COUNT {
            let index = row as usize * squares.len() / COUNT as usize;
            let column = (prop + row * 2) % COUNT;
            let place = [column * SIDE, row * SIDE].map(i64::from);
            imageops::replace(&mut result, &squares[index].1, place[0], place[1]);
        }
    }
    imageops::resize(&result, 640, 640, FilterType::CatmullRom)
}

/// Makes the style sheets of the project's vibe: the same props in each of its
/// looks.
pub fn sheets(studio: &Studio, out: &mut dyn Write) -> Result<(), String> {
    let vibe = Vibe::of(studio.project)?.ok_or("the project has no vibe.toml")?;
    let folder = studio.project.output(NAME)?;
    let mut images = Vec::new();
    for index in 0..SHEETS {
        let request = vibe.sheet_request(index);
        let file = sheet_file(index);
        let _ = write!(out, "{NAME}, {file}: ");
        let made = concept::image(studio, "concept", &request, out)?;
        let failed = |err: String| format!("cannot write {file}: {err}");
        let sheet = image::open(&made).map_err(|err| failed(err.to_string()))?;
        std::fs::copy(&made, folder.join(&file)).map_err(|err| failed(err.to_string()))?;
        swatches(&sheet.to_rgb8())
            .save(folder.join(swatches_file(index)))
            .map_err(|err| failed(err.to_string()))?;
        images.push(ImageRecord { file, request });
    }
    let record = Record {
        tool: studio.tool.info(),
        images,
    };
    write_record(&folder, &record)?;
    let _ = writeln!(
        out,
        "Look at them in {} and write the number of the best one as `sheet` in vibe.toml",
        folder.display()
    );
    Ok(())
}
