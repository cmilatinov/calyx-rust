//! The `pieces` command: walls, corners, openings, a floor and a ceiling that
//! fit together on one grid, and a door leaf, as prefabs with colliders.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use calyx_authoring::{TYPE_MATERIAL, TYPE_MESH, TYPE_PREFAB, TYPE_TEXTURE};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::import::{cuboid, part_entry, part_id, write_meta, write_prefab, Object};
use crate::mesh::MeshTool;
use crate::model::Work;
use crate::project::{Project, ASSET_PREFIX};
use crate::vibe::Vibe;

/// The pieces in a job's folder.
pub const PIECES: &str = "pieces.glb";

/// The materials without a texture set: the windows, and a door's handles and hinges.
const PLAIN: [&str; 2] = ["glass", "metal"];

/// How much wall has to be left around an opening, for its frame, the boards
/// along the floor and the ceiling, and the lines between panels. In meters.
const AROUND_OPENING: f64 = 0.2;

/// One asset file for a set of pieces. Lengths are in meters.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PiecesFile {
    /// The width of the square cells a room is made of, and so of every wall.
    #[serde(default = "two_meters")]
    pub grid: f64,
    /// From the floor to the ceiling.
    pub height: f64,
    /// Of the walls.
    #[serde(default = "twenty_centimeters")]
    pub thickness: f64,
    /// Width and height of the door opening, inside its frame.
    pub door: [f64; 2],
    /// Width and height of the window opening, inside its frame.
    pub window: [f64; 2],
    /// From the floor to the window opening.
    pub sill: f64,
    /// How often a texture repeats in a meter. A cell has to hold whole
    /// repeats, so that they run on in the next one. When left out, it is what
    /// comes nearest to the vibe's texture density.
    pub repeats_per_meter: Option<f64>,
    pub surfaces: Surfaces,
}

/// The names of the texture assets, such as `surfaces/planks`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Surfaces {
    /// The inner face of the walls.
    pub wall: String,
    /// The posts and boards on the walls, the frames of the openings and the
    /// beams. The grain of wood has to run from left to right in it.
    pub trim: String,
    pub floor: String,
    pub ceiling: String,
    /// Every face on the outside.
    pub outside: String,
    /// The leaf of the door.
    pub door: String,
}

/// What to make.
#[derive(Clone, Debug, Serialize)]
pub struct PiecesJob {
    /// Where the result goes: [`PIECES`].
    pub folder: PathBuf,
    #[serde(flatten)]
    pub asset: PiecesFile,
    /// The folder of the texture set of each surface. A piece has a mesh
    /// `<piece>_<surface>` for each surface it shows, and the materials are
    /// called like the surfaces.
    pub textures: BTreeMap<&'static str, PathBuf>,
}

/// What was made.
#[derive(Clone, Debug, Deserialize)]
pub struct PiecesReport {
    pub pieces: Vec<Piece>,
    /// The names of the textures in the file.
    pub textures: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Piece {
    pub name: String,
    /// The surfaces it has a mesh for.
    pub surfaces: Vec<String>,
    /// The boxes it collides as, each from one place to another on X, Y and Z.
    pub colliders: Vec<[[f64; 2]; 3]>,
    pub triangles: u32,
}

/// The `record.json` of a set of pieces: where it came from.
#[derive(Serialize)]
struct Record<'a> {
    asset: &'a str,
    mesh_tool: &'a str,
    settings: &'a PiecesFile,
    /// The `record.json` of the texture set of each surface.
    textures: BTreeMap<&'static str, Value>,
}

fn two_meters() -> f64 {
    2.0
}

fn twenty_centimeters() -> f64 {
    0.2
}

impl PiecesFile {
    /// Sets `repeats_per_meter` from `vibe` when it is left out.
    fn follow(&mut self, vibe: Option<&Vibe>) -> Result<(), String> {
        if self.repeats_per_meter.is_none() {
            let vibe = vibe.ok_or("it needs repeats_per_meter, or a vibe.toml in the project")?;
            let repeats = (self.grid / f64::from(vibe.tile_meters())).round().max(1.0);
            self.repeats_per_meter = Some(repeats / self.grid);
        }
        Ok(())
    }

    fn check(&self) -> Result<(), String> {
        let [door_width, door_height] = self.door;
        let [window_width, window_height] = self.window;
        let lengths = [
            self.grid,
            self.height,
            self.thickness,
            door_width,
            door_height,
            window_width,
            window_height,
            self.sill,
        ];
        // The lines between panels cut into both sides of a wall, and the bars
        // of a window stand in its middle.
        if !lengths.iter().all(|length| (0.05..100.0).contains(length)) {
            return Err("every length has to be from 0.05 to 100 meters".into());
        }
        let fits = |what: &str, width: f64, top: f64| {
            if width + 2.0 * AROUND_OPENING > self.grid || top + AROUND_OPENING > self.height {
                return Err(format!(
                    "the {what} needs {AROUND_OPENING} m of wall beside and above it"
                ));
            }
            Ok(())
        };
        fits("door", door_width, door_height)?;
        // Its leaf has a border, two panels and a handle.
        if door_width < 0.5 || door_height < 1.0 {
            return Err("door has to be at least 0.5 m wide and 1 m high".into());
        }
        fits("window", window_width, self.sill + window_height)?;
        if self.sill < AROUND_OPENING {
            return Err(format!("sill has to be at least {AROUND_OPENING} m"));
        }
        // An outer corner holds two walls in one cell.
        if self.thickness >= self.grid / 2.0 {
            return Err("thickness has to be less than half of grid".into());
        }
        let repeats = self.grid * self.repeats_per_meter.unwrap_or_default();
        let whole = repeats.round() >= 1.0 && (repeats - repeats.round()).abs() < 1e-3;
        if !whole {
            return Err(format!(
                "a cell of {} m holds {repeats:.2} repeats of a texture, and it has to hold a \
                 whole number, so that they run on in the next piece",
                self.grid
            ));
        }
        Ok(())
    }
}

impl Surfaces {
    fn all(&self) -> [(&'static str, &str); 6] {
        [
            ("wall", &self.wall),
            ("trim", &self.trim),
            ("floor", &self.floor),
            ("ceiling", &self.ceiling),
            ("outside", &self.outside),
            ("door", &self.door),
        ]
    }
}

/// Makes the pieces of every asset file in `assets`.
pub fn pieces(
    project: &Project,
    tool: &dyn MeshTool,
    assets: &[PathBuf],
    out: &mut dyn Write,
) -> Result<(), String> {
    let vibe = Vibe::of(project)?;
    // A mistake in any file shows before the first one is made.
    let assets = assets
        .iter()
        .map(|path| {
            let (name, mut asset) = project.asset::<PiecesFile>(path)?;
            asset
                .follow(vibe.as_ref())
                .and_then(|()| asset.check())
                .and_then(|()| textures(project, &asset.surfaces))
                .map_err(|err| format!("{}: {err}", path.display()))?;
            Ok((name, asset))
        })
        .collect::<Result<Vec<_>, String>>()?;
    for (name, asset) in &assets {
        let work = Work::new()?;
        let job = PiecesJob {
            folder: work.0.clone(),
            asset: asset.clone(),
            textures: textures(project, &asset.surfaces)?,
        };
        let report = tool.pieces(&job)?;
        let folder = project.output(name)?;
        write_output(&folder, name, &job, &report)
            .and_then(|()| {
                let record = record(name, &job, tool);
                std::fs::write(folder.join("record.json"), record)
            })
            .map_err(|err| format!("cannot write the pieces of {name}: {err}"))?;
        let _ = writeln!(out, "{name}: in {}", folder.display());
        for piece in &report.pieces {
            let _ = writeln!(out, "  {}: {} triangles", piece.name, piece.triangles);
        }
    }
    Ok(())
}

/// The folder of the texture set of each surface.
fn textures(
    project: &Project,
    surfaces: &Surfaces,
) -> Result<BTreeMap<&'static str, PathBuf>, String> {
    let set = |(surface, asset): (&'static str, &str)| {
        let folder = std::path::absolute(project.made(asset))
            .map_err(|err| format!("cannot find {asset}: {err}"))?;
        for file in ["color.png", "normal.png", "orm.png"] {
            if !folder.join(file).is_file() {
                return Err(format!(
                    "{asset}, the texture of {surface}, has no {file}; run `calyx_gen texture`"
                ));
            }
        }
        Ok((surface, folder))
    };
    surfaces.all().into_iter().map(set).collect()
}

/// Writes the model with all pieces, which share its textures, and a prefab for
/// each piece.
fn write_output(
    folder: &Path,
    name: &str,
    job: &PiecesJob,
    report: &PiecesReport,
) -> std::io::Result<()> {
    let leaf = name.rsplit('/').next().unwrap_or(name);
    // An asset's name leaves out the extension, and a piece may be called like
    // the leaf.
    let model = format!("{ASSET_PREFIX}/{name}/{leaf}_mesh");
    std::fs::copy(
        job.folder.join(PIECES),
        folder.join(format!("{leaf}_mesh.glb")),
    )?;
    let mesh = |piece: &Piece, surface: &str| format!("{}_{surface}", piece.name);
    let mut parts = Vec::new();
    for piece in &report.pieces {
        for surface in &piece.surfaces {
            parts.push(part_entry(&model, &mesh(piece, surface), TYPE_MESH));
        }
    }
    for material in job.textures.keys().chain(&PLAIN) {
        parts.push(part_entry(&model, material, TYPE_MATERIAL));
    }
    for texture in &report.textures {
        parts.push(part_entry(&model, texture, TYPE_TEXTURE));
    }
    write_meta(folder, &model, TYPE_PREFAB, parts)?;
    for piece in &report.pieces {
        let mut children = Vec::new();
        for surface in &piece.surfaces {
            let mesh = mesh(piece, surface);
            let mut object = Object::new(&mesh, surface);
            object.mesh = Some((part_id(&model, &mesh), part_id(&model, surface)));
            children.push(object);
        }
        for (index, sides) in piece.colliders.iter().enumerate() {
            let mut object = Object::new(&format!("collider_{index}"), "Collider");
            object.position = sides.map(|[from, to]| (from + to) / 2.0);
            object.collider = Some(cuboid(sides.map(|[from, to]| (to - from) / 2.0)));
            children.push(object);
        }
        let prefab = format!("{ASSET_PREFIX}/{name}/{}", piece.name);
        write_prefab(
            folder,
            &prefab,
            &Object::new("root", &piece.name),
            &children,
        )?;
    }
    Ok(())
}

fn record(name: &str, job: &PiecesJob, tool: &dyn MeshTool) -> String {
    let texture = |(surface, folder): (&&'static str, &PathBuf)| {
        let record = std::fs::read(folder.join("record.json"))
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default();
        (*surface, record)
    };
    let record = Record {
        asset: name,
        mesh_tool: tool.version(),
        settings: &job.asset,
        textures: job.textures.iter().map(texture).collect(),
    };
    serde_json::to_string_pretty(&record).expect("records serialize")
}
