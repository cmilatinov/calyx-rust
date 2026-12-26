//! The `photo` command: photographs new assets beside the approved ones, in one
//! scene under one light, so that one that looks like another game shows.

use std::io::Write;
use std::path::{Path, PathBuf};

use calyx_authoring::{ids, TYPE_MATERIAL, TYPE_SCENE};
use calyx_engine::component::{
    ComponentCamera, ComponentDirectionalLight, ComponentID, ComponentMesh, ComponentSkyLight,
    ComponentTransform,
};
use calyx_engine::utils::TypeUuid;
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::editor::{Ctl, Editor};
use crate::gpu::Gpu;
use crate::import::{asset_id, part_id, write_meta, NAMESPACE};
use crate::material::plain_material;
use crate::model::{Files, Made};
use crate::project::{Project, ASSET_PREFIX};
use crate::vibe::Vibe;

/// The output folder of the scene and its photos.
const NAME: &str = "photo";

/// The scene. It may not be called like a photo, since the `.meta` file of an
/// asset has its name without the extension.
const SCENE: &str = "lookdev";

/// The width of a texture whose record has none, in meters.
const TILE: f64 = 2.0;

/// The most approved props side by side. More make another row behind.
const ROW: usize = 6;

/// The horizontal angle the camera sees, in radians.
const VIEW: f64 = 0.7;

/// How far the camera looks down, in radians.
const DOWN: f64 = 0.3;

const SIZE: [u32; 2] = [1920, 1080];

const PLANE: &str = "d19899a9-da22-448b-6b0c-4b35c4b289aa";
const SKY: &str = "87cc85b9-cc76-cae2-ba91-b4dc1c9fe3a8";

/// An asset in the photo.
struct Shown {
    name: String,
    is_new: bool,
    /// Width, height and depth in meters.
    size: [f64; 3],
    mesh: String,
    material: Uuid,
    /// A texture hangs on a board, and a prop stands.
    is_board: bool,
    /// The middle of its base.
    place: [f64; 3],
}

/// Photographs the assets whose files are `new` beside those the project's vibe
/// lists as approved. Writes `photo.png` with all of them and `new.png` with the
/// new ones up close.
pub fn photo(
    project: &Project,
    ctl: &dyn Ctl,
    gpu: &Gpu,
    new: &[PathBuf],
    out: &mut dyn Write,
) -> Result<(), String> {
    let new = new
        .iter()
        .map(|path| project.name_of(path))
        .collect::<Result<Vec<_>, _>>()?;
    let approved = Vibe::of(project)?.map_or_else(Vec::new, |vibe| vibe.approved);
    let old = approved.into_iter().filter(|name| !new.contains(name));
    let mut shown = Vec::new();
    for (name, is_new) in new
        .iter()
        .map(|name| (name.clone(), true))
        .chain(old.map(|name| (name, false)))
    {
        shown.push(Shown::load(project, name, is_new)?);
    }
    arrange(&mut shown);

    let folder = project.output(NAME)?;
    let all = camera(&bounds(shown.iter()));
    write_scene(&folder, &shown, all)
        .map_err(|err| format!("cannot write the scene in {}: {err}", folder.display()))?;
    let folder = std::path::absolute(&folder).map_err(|err| err.to_string())?;
    let path = |file: &str| folder.join(file).display().to_string();

    let editor = Editor::start(ctl, project, gpu, out)?;
    editor.run(&["scene", "load", &path(&format!("{SCENE}.cxscene"))])?;
    let size = SIZE.map(|side| side.to_string()).join("x");
    for (file, position) in [
        ("photo.png", all),
        (
            "new.png",
            camera(&bounds(shown.iter().filter(|one| one.is_new))),
        ),
    ] {
        let position = position.map(|value| value.to_string());
        let [x, y, z] = position.each_ref().map(String::as_str);
        editor.run(&["transform", "Camera", "--position", x, y, z])?;
        let file = path(file);
        editor.run(&[
            "screenshot",
            "--target",
            "game",
            "--size",
            &size,
            "--out",
            &file,
        ])?;
        let _ = writeln!(out, "Look at {file}");
    }
    Ok(())
}

impl Shown {
    /// The finished asset called `name`.
    fn load(project: &Project, name: String, is_new: bool) -> Result<Self, String> {
        let folder = project.output(&name)?;
        let files = Files::new(&folder, &name);
        let leaf = &files.leaf;
        let asset = format!("{ASSET_PREFIX}/{name}/{leaf}");
        let read = |path: &Path| std::fs::read(path).ok();
        let made = read(&files.record).and_then(|text| serde_json::from_slice::<Made>(&text).ok());
        let place = [0.0; 3];
        if let Some(made) = made {
            if !files.glb.with_extension("meta").is_file() {
                return Err(format!(
                    "{name} is not in the project; run `calyx_gen import`"
                ));
            }
            let part = |part: &str| part_id(&format!("{asset}_mesh"), part);
            return Ok(Self {
                is_new,
                size: made.report.size,
                mesh: part(&format!("{leaf}_LOD0")).to_string(),
                material: part(leaf),
                is_board: false,
                place,
                name,
            });
        }
        if !folder.join(format!("{leaf}.cxmat")).is_file() {
            return Err(format!("{name} is neither a finished prop nor a texture"));
        }
        let record: Value = read(&folder.join("record.json"))
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default();
        let width = record["meters"].as_f64().unwrap_or(TILE);
        Ok(Self {
            is_new,
            size: [width, width, 0.0],
            mesh: PLANE.to_string(),
            material: asset_id(&asset),
            is_board: true,
            place,
            name,
        })
    }
}

/// Puts the new ones in one row, where nothing hides them, and the approved ones
/// beside them.
fn arrange(shown: &mut [Shown]) {
    shown.sort_by(|a, b| {
        let key = |one: &Shown| (!one.is_new, one.is_board);
        key(a).cmp(&key(b)).then(a.size[1].total_cmp(&b.size[1]))
    });
    let new = shown.partition_point(|one| one.is_new);
    let (new, approved) = shown.split_at_mut(new);
    side_by_side(new, widest(new, 0) * 0.25, 0.0);
    in_rows(approved);
    if !approved.is_empty() {
        let right = bounds(new.iter())[1][0];
        let left = bounds(approved.iter())[0][0];
        let gap = (widest(new, 0) + widest(approved, 0)) * 0.1;
        for one in approved {
            one.place[0] += right + gap - left;
        }
    }
}

/// Puts the props in rows, the lowest in front, and the textures on boards behind
/// them.
fn in_rows(shown: &mut [Shown]) {
    let props = shown.partition_point(|one| !one.is_board);
    let (props, boards) = shown.split_at_mut(props);
    let mut back = 0.0;
    for row in props.chunks_mut(ROW) {
        let depth = widest(row, 2);
        side_by_side(row, widest(row, 0) * 0.25, back - depth / 2.0);
        // Room to see the next row over this one.
        back -= depth + widest(row, 1);
    }
    let gap = widest(boards, 0) * 0.05;
    side_by_side(boards, gap, back);
}

fn widest(row: &[Shown], axis: usize) -> f64 {
    row.iter().map(|one| one.size[axis]).fold(0.0, f64::max)
}

fn side_by_side(row: &mut [Shown], gap: f64, z: f64) {
    let width: f64 = row.iter().map(|one| one.size[0] + gap).sum::<f64>() - gap;
    let mut x = -width / 2.0;
    for one in row {
        one.place = [x + one.size[0] / 2.0, 0.0, z];
        x += one.size[0] + gap;
    }
}

/// The lowest and the highest corner around all of them.
fn bounds<'a>(shown: impl Iterator<Item = &'a Shown>) -> [[f64; 3]; 2] {
    let mut bounds = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
    for one in shown {
        let [width, height, depth] = one.size;
        let [x, y, z] = one.place;
        let low = [x - width / 2.0, y, z - depth / 2.0];
        let high = [x + width / 2.0, y + height, z + depth / 2.0];
        for axis in 0..3 {
            bounds[0][axis] = bounds[0][axis].min(low[axis]);
            bounds[1][axis] = bounds[1][axis].max(high[axis]);
        }
    }
    bounds
}

/// Where the camera has to be to see all of `bounds`.
fn camera(bounds: &[[f64; 3]; 2]) -> [f64; 3] {
    let [low, high] = bounds;
    let middle = [0, 1, 2].map(|axis| (low[axis] + high[axis]) / 2.0);
    let (sin, cos) = DOWN.sin_cos();
    let wide = (VIEW / 2.0).tan() * 0.92;
    let tall = wide * f64::from(SIZE[1]) / f64::from(SIZE[0]);
    let mut distance: f64 = 0.0;
    for corner in 0..8 {
        let [x, y, z] = [0, 1, 2].map(|axis| bounds[corner >> axis & 1][axis] - middle[axis]);
        // The camera looks along -Z and down.
        let ahead = -y * sin - z * cos;
        let up = y * cos - z * sin;
        distance = distance
            .max(x.abs() / wide - ahead)
            .max(up.abs() / tall - ahead);
    }
    [
        middle[0],
        middle[1] + distance * sin,
        middle[2] + distance * cos,
    ]
}

/// The rotation of something that looks along +Z, turned by `turn` around Y and
/// then `down`, both in radians.
fn looking(turn: f64, down: f64) -> [f64; 4] {
    let (sin_y, cos_y) = (turn / 2.0).sin_cos();
    let (sin_x, cos_x) = (down / 2.0).sin_cos();
    [cos_y * sin_x, sin_y * cos_x, -sin_y * sin_x, cos_y * cos_x]
}

fn write_scene(folder: &Path, shown: &[Shown], camera: [f64; 3]) -> std::io::Result<()> {
    use std::f64::consts::{FRAC_1_SQRT_2, PI};
    let asset = |leaf: &str| format!("{ASSET_PREFIX}/{NAME}/{leaf}");
    let grey = asset("grey");
    std::fs::write(
        folder.join("grey.cxmat"),
        plain_material([0.35, 0.35, 0.35, 1.0]),
    )?;
    write_meta(folder, &grey, TYPE_MATERIAL, Vec::new())?;

    let mut objects = Map::new();
    let mut add = |name: &str,
                   position: [f64; 3],
                   rotation: [f64; 4],
                   scale: f64,
                   component: (Uuid, Value)| {
        let id = ids::uuid_v5(&NAMESPACE, asset(name).as_bytes()).to_string();
        let components = json!({
            ComponentID::type_uuid().to_string(): { "id": id, "name": name, "visible": true },
            ComponentTransform::type_uuid().to_string(): { "transform": {
                "position": position, "rotation": rotation, "scale": [scale, scale, scale],
            }},
            component.0.to_string(): component.1,
        });
        objects.insert(id, components);
    };
    let upright = [0.0, 0.0, 0.0, 1.0];
    let mesh = |mesh: &str, material: Uuid| {
        let value = json!({ "mesh": mesh, "material": material.to_string() });
        (ComponentMesh::type_uuid(), value)
    };
    add(
        "Floor",
        [0.0; 3],
        upright,
        200.0,
        mesh(PLANE, asset_id(&grey)),
    );
    let lens = json!({ "fov": VIEW, "near_plane": 0.02, "far_plane": 200.0 });
    let lens = (ComponentCamera::type_uuid(), lens);
    add("Camera", camera, looking(PI, DOWN), 1.0, lens);
    // From the upper left behind the camera.
    let sun = json!({ "intensity": 2.0, "cast_shadows": true, "light_size": 3.0 });
    let sun = (ComponentDirectionalLight::type_uuid(), sun);
    add("Sun", [0.0; 3], looking(PI - 0.7, 0.9), 1.0, sun);
    let sky = json!({ "intensity": 1.0, "skybox": SKY });
    add(
        "Sky",
        [0.0; 3],
        upright,
        1.0,
        (ComponentSkyLight::type_uuid(), sky),
    );
    for one in shown {
        let [x, y, z] = one.place;
        let name = format!("Asset {}", one.name);
        let mesh = mesh(&one.mesh, one.material);
        if one.is_board {
            let place = [x, y + one.size[1] / 2.0, z];
            let standing = [FRAC_1_SQRT_2, 0.0, 0.0, FRAC_1_SQRT_2];
            add(&name, place, standing, one.size[0], mesh);
        } else {
            add(&name, one.place, upright, 1.0, mesh);
        }
    }
    let roots: Vec<_> = objects.keys().cloned().collect();
    let scene = json!({ "components": objects, "hierarchy": {}, "roots": roots });
    let text = serde_json::to_string_pretty(&scene).expect("JSON values serialize");
    std::fs::write(folder.join(format!("{SCENE}.cxscene")), text)?;
    write_meta(folder, &asset(SCENE), TYPE_SCENE, Vec::new())
}
