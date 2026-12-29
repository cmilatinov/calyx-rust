//! `pieces` with a fake tool, and `pieces.py` in the real Blender.

#[path = "support/meshes.rs"]
mod meshes;

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use calyx_authoring::tools;
use calyx_engine::utils::uuid_from_str;
use calyx_gen::mesh::{Blender, MeshTool, PropJob, Report};
use calyx_gen::pieces::{pieces, Piece, PiecesJob, PiecesReport, PIECES};
use calyx_gen::project::Project;
use meshes::{assert_unmirrored, contents, triangles, Corner};
use serde_json::{json, Value};

const MESH: &str = "93fd32b1-7127-4c88-8e89-893512af58de";
const COLLIDER: &str = "53a682cb-a207-4c4c-8795-63f38351c7ef";
const TRANSFORM: &str = "c5b3b71f-1f14-4b5b-9881-436118684d29";

const SHELL: &str = r#"
height = 2.8
door = [1.0, 2.1]
window = [1.2, 1.0]
sill = 1.0
repeats_per_meter = 0.5
[surfaces]
wall = "surfaces/panel"
trim = "surfaces/steel"
floor = "surfaces/planks"
ceiling = "surfaces/panel"
outside = "surfaces/steel"
door = "surfaces/steel"
"#;

/// Makes one wall with a hole.
struct FakeMason;

impl MeshTool for FakeMason {
    fn version(&self) -> &str {
        "Mason 1"
    }

    fn make(&self, _: &PropJob) -> Result<Option<Report>, String> {
        unreachable!("a set of pieces is no prop")
    }

    fn pieces(&self, job: &PiecesJob) -> Result<PiecesReport, String> {
        std::fs::write(job.folder.join(PIECES), "pieces").unwrap();
        Ok(PiecesReport {
            pieces: vec![Piece {
                name: "door".into(),
                surfaces: vec!["trim".into(), "wall".into()],
                colliders: vec![
                    [[-1.0, -0.5], [0.0, 2.8], [-1.2, -1.0]],
                    [[0.5, 1.0], [0.0, 2.8], [-1.2, -1.0]],
                ],
                triangles: 100,
            }],
            textures: vec!["wall_color".into()],
        })
    }
}

/// A project of its own for each test, with small texture sets.
struct Setup {
    game: PathBuf,
}

impl Setup {
    fn new(name: &str) -> Self {
        let game = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("pieces {name}"));
        let _ = std::fs::remove_dir_all(&game);
        std::fs::create_dir_all(game.join("asset_sources/station")).unwrap();
        std::fs::write(game.join("project.toml"), "").unwrap();
        for texture in ["panel", "steel", "planks"] {
            let folder = game.join("assets/calyx_gen/surfaces").join(texture);
            std::fs::create_dir_all(&folder).unwrap();
            for file in ["color.png", "normal.png", "orm.png"] {
                std::fs::write(folder.join(file), GREY_PNG).unwrap();
            }
            let record = json!({ "asset": texture, "license": "Apache-2.0" });
            std::fs::write(folder.join("record.json"), record.to_string()).unwrap();
        }
        Self { game }
    }

    fn pieces(&self, tool: &dyn MeshTool, asset: &str) -> Result<String, String> {
        let path = self.game.join("asset_sources/station/shell.toml");
        std::fs::write(&path, asset).unwrap();
        let mut out = Vec::new();
        pieces(&Project::open(&self.game)?, tool, &[path], &mut out)?;
        Ok(String::from_utf8(out).unwrap())
    }

    fn output(&self) -> PathBuf {
        self.game.join("assets/calyx_gen/station/shell")
    }

    fn json(&self, file: &str) -> Value {
        let text = std::fs::read(self.output().join(file)).unwrap();
        serde_json::from_slice(&text).unwrap()
    }
}

/// One grey pixel.
const GREY_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x68, 0x68, 0x68, 0x00,
    0x00, 0x03, 0x04, 0x01, 0x81, 0x4b, 0xd3, 0xd2, 0x10, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];

#[test]
fn repeats_left_out_follow_the_vibe() {
    /// Keeps how often the textures repeat.
    struct Counting(Cell<f64>);
    impl MeshTool for Counting {
        fn version(&self) -> &str {
            "Mason 1"
        }

        fn make(&self, job: &PropJob) -> Result<Option<Report>, String> {
            FakeMason.make(job)
        }

        fn pieces(&self, job: &PiecesJob) -> Result<PiecesReport, String> {
            self.0.set(job.asset.repeats_per_meter.unwrap());
            FakeMason.pieces(job)
        }
    }
    let setup = Setup::new("vibe");
    let tool = Counting(Cell::new(0.0));
    let shell = SHELL.replace("repeats_per_meter = 0.5\n", "");
    let missing = setup.pieces(&tool, &shell).unwrap_err();
    assert!(missing.contains("vibe.toml"), "{missing}");

    // A texture has 1024 pixels and a cell 2 meters, so 1.6 repeats become 2.
    let vibe = include_str!("support/vibe.toml");
    let vibe = vibe.replace("texture_density = 512", "texture_density = 800");
    std::fs::write(setup.game.join("asset_sources/vibe.toml"), vibe).unwrap();
    setup.pieces(&tool, &shell).unwrap();
    assert_eq!(tool.0.get(), 1.0);
    setup.pieces(&tool, SHELL).unwrap();
    assert_eq!(tool.0.get(), 0.5);
}

#[test]
fn a_piece_becomes_a_prefab_with_a_mesh_per_surface_and_its_boxes() {
    let setup = Setup::new("prefab");
    setup.pieces(&FakeMason, SHELL).unwrap();
    let model = "calyx_gen/station/shell/shell_mesh";
    let id = |part: &str| uuid_from_str(&format!("{model}/{part}")).to_string();
    let prefab = setup.json("door.cxprefab");
    let root = prefab["root"].as_str().unwrap();
    let children: Vec<&Value> = prefab["data"]["hierarchy"][root]
        .as_array()
        .unwrap()
        .iter()
        .map(|child| &prefab["data"]["components"][child.as_str().unwrap()])
        .collect();
    assert_eq!(children.len(), 4);
    assert_eq!(children[0][MESH]["mesh"], id("door_trim"));
    assert_eq!(children[0][MESH]["material"], id("trim"));
    assert_eq!(children[1][MESH]["mesh"], id("door_wall"));
    let half = &children[2][COLLIDER]["shape"]["Cuboid"]["half_extents"];
    assert_eq!(half[1], 1.4);
    let position = &children[3][TRANSFORM]["transform"]["position"];
    assert_eq!(position[0], 0.75);

    let meta = setup.json("shell_mesh.meta");
    assert_eq!(meta["main"]["name"], model);
    let parts: Vec<_> = meta["inner"].as_array().unwrap().iter().collect();
    let names: Vec<_> = parts.iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "door_trim",
            "door_wall",
            "ceiling",
            "door",
            "floor",
            "outside",
            "trim",
            "wall",
            "glass",
            "metal",
            "wall_color"
        ]
    );
    assert_eq!(parts[0]["id"], id("door_trim"));
}

#[test]
fn the_record_names_the_textures_and_their_licenses() {
    let setup = Setup::new("record");
    let said = setup.pieces(&FakeMason, SHELL).unwrap();
    assert!(said.contains("door: 100 triangles"), "{said}");
    let record = setup.json("record.json");
    assert_eq!(record["asset"], "station/shell");
    assert_eq!(record["mesh_tool"], "Mason 1");
    assert_eq!(record["settings"]["grid"], 2.0);
    assert_eq!(record["settings"]["surfaces"]["floor"], "surfaces/planks");
    assert_eq!(record["textures"]["floor"]["license"], "Apache-2.0");
}

#[test]
fn mistakes_in_the_asset_file_are_refused() {
    let setup = Setup::new("mistakes");
    let refused = |from: &str, to: &str, message: &str| {
        let err = setup
            .pieces(&FakeMason, &SHELL.replace(from, to))
            .unwrap_err();
        assert!(err.contains(message), "{err}");
    };
    refused("height = 2.8", "height = nan", "every length");
    refused("height = 2.8", "height = 2.8\ngridd = 3", "gridd");
    refused("door = [1.0", "door = [1.7", "the door needs");
    refused("door = [1.0", "door = [0.4", "at least 0.5 m wide");
    refused(
        "window = [1.2, 1.0",
        "window = [1.2, 1.7",
        "the window needs",
    );
    refused("sill = 1.0", "sill = 0.1", "sill has to be");
    refused(
        "height = 2.8",
        "height = 2.8\nthickness = 1.0",
        "less than half",
    );
    refused("meter = 0.5", "meter = 0.7", "1.40 repeats");
    refused("meter = 0.5", "meter = 0.0", "0.00 repeats");
    refused("meter = 0.5", "meter = nan", "repeats");
    refused("surfaces/planks", "surfaces/rug", "calyx_gen texture");
    assert!(!setup.output().exists());
    assert!(!setup.game.join("assets/calyx_gen/surfaces/rug").exists());
}

/// To a hundredth of a millimeter.
fn rounded(value: f64) -> i64 {
    (value * 1e5).round() as i64
}

/// Turns a point a number of quarter turns around Y.
fn turned([x, y, z]: [f64; 3], quarters: usize) -> [f64; 3] {
    (0..quarters).fold([x, y, z], |[x, y, z], _| [z, y, -x])
}

/// The piece and the surface that a mesh belongs to.
fn parts(mesh: &str) -> (&str, &str) {
    mesh.rsplit_once('_').unwrap()
}

/// The set of pieces, to compare the joints of two neighbours.
struct Room(BTreeMap<String, Vec<[Corner; 3]>>);

/// A corner on a joint and, for a face that shows, its surface, the way it looks
/// and its place in the texture.
type JointCorner = ([i64; 3], Option<(String, [i64; 3], [i64; 2])>);

impl Room {
    /// The corners of `piece` on the plane at `joint` on X (axis 0) or Z (2),
    /// when it stands in the cell around `cell` after some quarter turns.
    fn joint(
        &self,
        (piece, cell, quarters): (&str, [f64; 2], usize),
        (axis, joint): (usize, f64),
    ) -> BTreeSet<JointCorner> {
        let level = matches!(piece, "floor" | "ceiling");
        let mut found = BTreeSet::new();
        for (name, triangles) in &self.0 {
            let (of, surface) = parts(name);
            if of != piece {
                continue;
            }
            for corner in triangles.iter().flatten() {
                let mut at = turned(corner.at, quarters);
                at[0] += cell[0];
                at[2] += cell[1];
                let at = at.map(rounded);
                if at[axis] != rounded(joint) {
                    continue;
                }
                found.insert((at, None));
                // The faces on the joint are hidden. The narrow tops of the
                // boards do not follow a corner's second wall.
                let normal = turned(corner.normal, quarters).map(|n| n.round() as i64);
                if normal[axis] == 0 && (normal[1] == 0 || level) {
                    let place = corner.texture.map(|t| rounded(t).rem_euclid(100_000));
                    found.insert((at, Some((surface.to_string(), normal, place))));
                }
            }
        }
        assert!(found.len() > 8, "{piece} has nothing at the joint");
        found
    }

    fn assert_joined(
        &self,
        a: (&str, [f64; 2], usize),
        b: (&str, [f64; 2], usize),
        at: (usize, f64),
    ) {
        assert!(
            self.joint(a, at) == self.joint(b, at),
            "{a:?} and {b:?} do not fit"
        );
    }
}

/// Whether a face of `triangles` that looks along `axis` in direction `way`
/// covers the point `at`.
fn covered(triangles: &[[Corner; 3]], axis: usize, way: f64, at: [f64; 3]) -> bool {
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    triangles.iter().any(|corners| {
        let level = corners
            .iter()
            .all(|c| c.normal[axis] * way > 0.5 && rounded(c.at[axis]) == rounded(at[axis]));
        let sides = [0, 1, 2].map(|i| {
            let [a, b] = [corners[i].at, corners[(i + 1) % 3].at];
            (b[u] - a[u]) * (at[v] - a[v]) - (b[v] - a[v]) * (at[u] - a[u])
        });
        level && (sides.iter().all(|s| *s >= 0.0) || sides.iter().all(|s| *s <= 0.0))
    })
}

/// The pieces that stand on one side of a cell.
const STRAIGHT: [&str; 6] = ["wall", "wall_2", "wall_3", "door", "window", "window_2"];

/// Makes the pieces with Blender and reads their meshes.
fn made(setup: &Setup, shell: &str) -> (Value, BTreeMap<String, Vec<[Corner; 3]>>) {
    setup
        .pieces(
            &Blender::find(None, &tools::default_folder()).unwrap(),
            shell,
        )
        .unwrap();
    let glb = std::fs::read(setup.output().join("shell_mesh.glb")).unwrap();
    let (gltf, bin) = contents(&glb);
    let meshes = triangles(&gltf, bin);
    (gltf, meshes)
}

#[test]
#[ignore = "needs an installed Blender"]
fn no_two_wall_panels_show_the_same_part_of_the_texture() {
    let (_, meshes) = made(&Setup::new("panels"), SHELL);
    // Where the texture starts on each large face that looks into the room.
    let mut starts = BTreeSet::new();
    for (name, triangles) in &meshes {
        let (piece, "wall") = parts(name) else {
            continue;
        };
        for corners in triangles {
            // The front of a panel lies on the edge of the cell.
            let flat = |axis: usize| {
                corners.iter().all(|c| {
                    let face = rounded(c.at[axis].abs()) == rounded(1.0);
                    c.normal[axis] > 0.99 && face
                })
            };
            let Some(axis) = [0, 2].into_iter().find(|axis| flat(*axis)) else {
                continue;
            };
            // Two meters for each repeat.
            let start = |corner: &Corner| {
                let along = corner.at[2 - axis] * if axis == 2 { -0.5 } else { 0.5 };
                let place = [
                    corner.texture[0] - along,
                    corner.texture[1] + corner.at[1] * 0.5,
                ];
                place.map(|p| (p.rem_euclid(1.0) * 1000.0).round() as i64 % 1000)
            };
            let known = start(&corners[0]);
            for corner in corners {
                let now = start(corner);
                let off = [0, 1].map(|i| (now[i] - known[i]).rem_euclid(1000));
                assert!(
                    off.iter().all(|o| *o <= 1 || *o >= 999),
                    "{piece} has a cut within a panel"
                );
            }
            starts.insert(known);
        }
    }
    // Rounding can split one start into two that are beside each other.
    let mut apart: Vec<[i64; 2]> = Vec::new();
    for start in starts {
        let near = |other: &[i64; 2], by: i64| {
            [0, 1].iter().all(|i| {
                let off = (start[*i] - other[*i]).rem_euclid(1000);
                off <= by || off >= 1000 - by
            })
        };
        if !apart.iter().any(|other| near(other, 1)) {
            assert!(!apart.iter().any(|other| near(other, 30)), "{start:?}");
            apart.push(start);
        }
    }
    assert!(apart.len() > 40, "only {} panels", apart.len());
}

#[test]
#[ignore = "needs an installed Blender"]
fn a_door_leaf_covers_its_opening_and_turns_out_of_it() {
    let setup = Setup::new("leaf");
    let (_, meshes) = made(&setup, SHELL);
    // The hinge's place that asset-gen.md gives.
    let hinge = [-0.53, 0.0, -0.96];
    let frame = -1.0 + 0.02;
    let leaf: Vec<[Corner; 3]> = ["door", "metal"]
        .iter()
        .flat_map(|surface| meshes[&format!("door_leaf_{surface}")].clone())
        .collect();
    // The lid lies on the frame, beside and above the opening.
    for [x, y] in [
        [-0.51, 1.0],
        [0.51, 1.0],
        [0.0, 2.11],
        [-0.51, 2.11],
        [0.51, 0.01],
    ] {
        let at = [x - hinge[0], y, frame - hinge[2]];
        assert!(covered(&leaf, 2, -1.0, at), "light comes in at {x}, {y}");
        assert!(covered(&meshes["door_trim"], 2, 1.0, [x, y, frame]));
    }

    let inside = |[from, to]: [f64; 2], value: f64| from + 1e-5 < value && value < to - 1e-5;
    let prefab = setup.json("door_leaf.cxprefab").to_string();
    assert!(prefab.contains(COLLIDER));
    let body = [[0.04, 1.02], [-0.085, 0.0]];
    for degrees in 0..=120 {
        let (sin, cos) = f64::from(degrees).to_radians().sin_cos();
        for corner in leaf.iter().flatten() {
            let [x, y, z] = corner.at;
            assert!(y > 0.0, "it scrapes over the floor");
            let x_now = hinge[0] + x * cos - z * sin;
            let z_now = hinge[2] + x * sin + z * cos;
            let beside = x_now.abs() > 0.5 + 1e-5 || y > 2.1 + 1e-5;
            assert!(
                !(beside && inside([-1.22, frame], z_now)),
                "the leaf is in the wall at {degrees} degrees"
            );
        }
        // The edges of the frame stay out of the leaf.
        for (x, z) in [(-0.5, frame), (0.5, frame), (-0.5, -1.22), (0.5, -1.22)] {
            let (x, z) = (x - hinge[0], z - hinge[2]);
            let there = [x * cos + z * sin, z * cos - x * sin];
            assert!(!(inside(body[0], there[0]) && inside(body[1], there[1])));
        }
    }
}

/// Run with `cargo test -p calyx_gen --test pieces -- --ignored`.
#[test]
#[ignore = "needs an installed Blender"]
fn neighbouring_pieces_share_their_edges() {
    let setup = Setup::new("blender");
    // A thickness and height that have no exact binary form.
    let shell = SHELL.replace("height = 2.8", "height = 2.7\nthickness = 0.13");
    let (gltf, meshes) = made(&setup, &shell);
    for (name, triangles) in &meshes {
        assert_unmirrored(name, triangles);
    }

    // The parts have the names and so the ids that the prefabs refer to, and
    // surfaces with one texture share it.
    let mut names = Vec::new();
    for list in ["meshes", "materials", "images"] {
        let parts = gltf[list].as_array().unwrap().iter();
        names.extend(parts.map(|part| part["name"].as_str().unwrap().to_string()));
    }
    names.sort();
    let meta = setup.json("shell_mesh.meta");
    let inner = meta["inner"].as_array().unwrap().iter();
    let mut listed: Vec<_> = inner.map(|part| part["name"].as_str().unwrap()).collect();
    listed.sort();
    assert_eq!(names, listed);
    assert_eq!(gltf["images"].as_array().unwrap().len(), 9);

    // Every piece is closed: each side of a triangle has one the other way.
    let names = [
        "wall",
        "wall_2",
        "wall_3",
        "door",
        "window",
        "window_2",
        "door_leaf",
        "inner_corner",
        "outer_corner",
        "floor",
        "ceiling",
    ];
    for piece in names {
        let mut sides: BTreeMap<[[i64; 3]; 2], i32> = BTreeMap::new();
        for (name, triangles) in &meshes {
            if parts(name).0 != piece {
                continue;
            }
            for corners in triangles {
                for side in 0..3 {
                    let [a, b] = [side, (side + 1) % 3].map(|i| corners[i].at.map(rounded));
                    let (key, way) = if a < b { ([a, b], 1) } else { ([b, a], -1) };
                    *sides.entry(key).or_default() += way;
                }
            }
        }
        assert!(sides.len() > 12, "{piece} was not made");
        assert!(sides.values().all(|sum| *sum == 0), "{piece} is open");
    }

    // The room shows no outside surface between its floor and its ceiling.
    for (name, triangles) in &meshes {
        let faces: &[(usize, f64)] = match parts(name) {
            (piece, "outside") if STRAIGHT.contains(&piece) => &[(2, -1.0)],
            ("inner_corner", "outside") => &[(0, -1.0), (2, -1.0)],
            ("outer_corner", "outside") => &[(0, 1.0), (2, 1.0)],
            _ => continue,
        };
        for corner in triangles.iter().flatten() {
            let height = rounded(corner.at[1]);
            let inside = height > 0 && height < rounded(2.7);
            let looks_in = |(axis, face): &(usize, f64)| {
                corner.normal[*axis] > 0.5 && rounded(corner.at[*axis]) == rounded(*face)
            };
            assert!(
                !(inside && faces.iter().any(looks_in)),
                "{name} shows at {:?}",
                corner.at
            );
        }
    }

    // Boards cover the joints of a wall with the floor and the ceiling, and a rim
    // covers the one on the roof. The rim takes the place that the wall of a
    // second floor leaves free below its outer board.
    let (top, face) = (2.7 + 0.1, -1.0);
    let walls = STRAIGHT.map(|piece| (piece, 1.0));
    let corners = [("inner_corner", 1.0), ("outer_corner", -1.0)];
    for (piece, way) in walls.into_iter().chain(corners) {
        let trim = &meshes[&format!("{piece}_trim")];
        // An outer corner's wall is on the other side of its cell.
        let face = face * way;
        for step in -9..=9 {
            let x = f64::from(step) / 10.0 + 0.003;
            let board = |y| covered(trim, 2, 1.0, [x, y, face + 0.02]);
            assert!(board(2.65), "{piece} is open at the ceiling at {x}");
            let doorway = piece == "door" && x.abs() < 0.5;
            assert!(doorway || board(0.05), "{piece} is open at the floor");
            assert!(covered(trim, 1, 1.0, [x, top + 0.02, face]), "{piece}");
            let outer = |y| covered(trim, 2, -1.0, [x, y, face - 0.13 - 0.02]);
            // The second wall of an outer corner stands before the last bit.
            if piece != "outer_corner" || x < 0.8 {
                assert!(outer(top + 0.01), "{piece} has no rim at {x}");
                assert!(outer(-0.07), "{piece} has no outer board at {x}");
                assert!(!outer(-0.09), "{piece} overlaps the rim below it");
            }
        }
    }
    // Nothing covers the joint in a doorway, so the corners there are shared.
    let doorway = |mesh: &str| -> BTreeSet<[i64; 3]> {
        let corners = meshes[mesh].iter().flatten().map(|c| c.at.map(rounded));
        let shown =
            |at: &[i64; 3]| at[1] == 0 && at[2] == rounded(-1.0) && at[0].abs() <= rounded(0.5);
        corners.filter(shown).collect()
    };
    assert_eq!(doorway("door_trim").len(), 2);
    assert_eq!(doorway("door_trim"), doorway("floor_floor"));

    let room = Room(meshes);
    let corner = ("inner_corner", [0.0; 2], 0);
    for piece in STRAIGHT {
        // The walls of the corner go on in +X and +Z.
        let beside = (piece, [2.0, 0.0], 0);
        room.assert_joined(corner, beside, (0, 1.0));
        room.assert_joined(corner, (piece, [0.0, 2.0], 1), (2, 1.0));
        for next in STRAIGHT {
            room.assert_joined(beside, (next, [4.0, 0.0], 0), (0, 3.0));
        }
        // The next corner of the room, turned to the other side.
        room.assert_joined(beside, ("inner_corner", [4.0, 0.0], 3), (0, 3.0));
    }
    // An outer corner fills a cell outside the room, whose walls come from -X
    // and -Z.
    let corner = ("outer_corner", [0.0; 2], 0);
    room.assert_joined(corner, ("wall", [-2.0, 2.0], 0), (0, -1.0));
    room.assert_joined(corner, ("wall", [2.0, -2.0], 1), (2, -1.0));
    for piece in ["floor", "ceiling"] {
        let here = (piece, [0.0; 2], 0);
        room.assert_joined(here, (piece, [2.0, 0.0], 0), (0, 1.0));
        room.assert_joined(here, (piece, [0.0, 2.0], 0), (2, 1.0));
    }
}

#[test]
#[ignore = "needs an installed Blender"]
fn short_boards_beside_a_wide_door_go_on_in_the_next_piece() {
    // They are higher than they are long.
    let shell = SHELL.replace("door = [1.0", "door = [1.6");
    let (_, meshes) = made(&Setup::new("wide door"), &shell);
    let room = Room(meshes);
    let next = ("wall", [2.0, 0.0], 0);
    room.assert_joined(("door", [0.0; 2], 0), next, (0, 1.0));
}
