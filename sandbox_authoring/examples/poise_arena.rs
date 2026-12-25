//! PROTOTYPE (#610): authors `assets/game/scenes/poise_arena.cxscene`, the
//! knockout prototype's domination match. Run from the repository root:
//! `cargo run --release -p sandbox_authoring --example poise_arena`.
//!
//! The map is one island cut in two by a river, which parts round a small
//! island in the middle. Turned half round, it is the same map, so neither
//! team has the better side. The ground, its collider, the banks and the
//! water all come from the same outlines, and one water fills the sea and
//! the river, so nothing overlaps. It takes the arena's sky, sun and ground
//! material, and none of its pieces.
#![recursion_limit = "256"]

mod poise_author;

use std::collections::HashMap;
use std::fmt::Write;

use calyx_authoring::{TYPE_MATERIAL, TYPE_MESH, TYPE_TEXTURE};
use calyx_engine::assets::AssetRef;
use calyx_engine::component::{
    ColliderShape, ComponentCollider, ComponentMesh, ComponentRigidBody, RigidBodyType,
};
use calyx_engine::math::Transform;
use calyx_engine::scene::GameObject;
use calyx_engine::terrain::ComponentTerrain;
use calyx_engine::utils::Uuid;
use calyx_engine::water::{ComponentWater, WaterLand, WaterPath, WaterPoint};
use image::{ImageBuffer, Luma, Rgba};
use nalgebra::UnitQuaternion;
use nalgebra_glm::{vec2, vec3, Vec2, Vec3};
use poise_author::{asset_id, stable, write_meta, Author, PLAYER_PREFAB};
use sandbox::arena::ComponentArena;
use sandbox::drive_surface::ComponentDriveSurface;
use sandbox::poise::domination::{ComponentCaptureZone, ComponentDomination};
use sandbox::poise::guns::Gun;
use sandbox::poise::pickups::ComponentGunPickup;
use sandbox::poise::{ComponentDummyDriver, ComponentKnockout};
use sandbox::tank_camera::ComponentTankCamera;
use sandbox::vision::fog_of_war::ComponentFogOfWar;

/// The water's surface, in metres.
const WATER_Y: f32 = -0.6;
/// Metres the sea reaches from the middle, and its cells' size.
const SEA_REACH: f32 = 130.0;
const SEA_CELL: f32 = 1.3;
/// The bank: its lip's width on the land, and how far its earth wall leans
/// out and down.
const LIP: f32 = 0.5;
const LEAN: f32 = 0.35;
const FOOT_Y: f32 = -1.25;
/// How wide the rows of the ground's collider are, in metres.
const GROUND_ROW: f32 = 0.25;

/// The river's west arm: where it runs and how wide it is. The east arm is
/// the same turned half round.
const ARM: [(f32, f32, f32); 6] = [
    (-95.0, 24.0, 10.0),
    (-72.0, 20.0, 9.5),
    (-52.0, 17.0, 8.0),
    (-38.0, 15.5, 7.2),
    (-27.0, 11.5, 6.6),
    (-13.6, 5.0, 6.5),
];
/// The channel round the middle island: its middle line and its width.
const RING: (f32, f32) = (14.5, 6.5);

/// Everything below is in the Arena's frame. Zone A is the south team's, B
/// the middle island and C the north team's.
const ZONES: [(f32, f32); 3] = [(-33.0, -6.0), (0.0, 0.0), (33.0, 6.0)];
/// Where each team starts and which way it faces, in degrees.
const BLUE: ([(f32, f32); 3], f32) = ([(1.0, -34.5), (-2.0, -39.0), (4.0, -39.0)], 0.0);
const RED: ([(f32, f32); 3], f32) = ([(-1.0, 34.5), (2.0, 39.0), (-4.0, 39.0)], 180.0);
/// The guns to pick up, by the outer bridges.
const PICKUPS: [(&str, Gun, u32, f32, f32); 2] = [
    ("Rail Gun", Gun::RailGun, 6, -44.0, 6.0),
    ("Rocket Launcher", Gun::RocketLauncher, 3, 44.0, -6.0),
];
/// The bridges: the middle of each and how far it is turned, in degrees.
const BRIDGES: [(&str, f32, f32, f32); 4] = [
    ("South", 5.0, -13.6, -20.2),
    ("North", -5.0, 13.6, -20.2),
    ("West", -32.5, 13.6, 20.0),
    ("East", 32.5, -13.6, 20.0),
];
/// The lanes worn between the starts, the bridges and the zones: the south
/// half's.
const LANES: [&[(f32, f32)]; 3] = [
    &[
        (1.0, -37.0),
        (3.0, -26.0),
        (6.6, -18.0),
        (3.4, -9.3),
        (0.0, 0.0),
    ],
    &[
        (1.0, -37.0),
        (-12.0, -22.0),
        (-24.0, -11.0),
        (-33.0, -6.0),
        (-34.0, 9.0),
    ],
    &[(3.0, -26.0), (20.0, -24.0), (31.0, -18.0)],
];
/// What stands on the south half and the middle island's south: the model,
/// where, and how far it is turned, in degrees. The north has the same turned
/// half round, but for its landmarks.
const PROPS: [(&str, f32, f32, f32); 16] = [
    ("wall_long", -14.9, -28.7, -20.0),
    ("wall_long", -11.1, -27.3, -20.0),
    // The lamps stand in line with the walls, so there is no corner to
    // catch on.
    ("lamp", -17.05, -29.5, -20.0),
    ("wall_long", 14.2, -19.2, 24.0),
    ("wall_long", 17.8, -20.8, 24.0),
    ("lamp", 19.95, -21.75, 24.0),
    ("barn", 21.5, -29.5, 35.0),
    ("tree_large", 16.5, -33.8, 40.0),
    ("water_tower", -20.0, -37.0, 0.0),
    ("tree_large", -23.6, -38.0, 120.0),
    ("hedgerow", -15.2, -14.4, 42.0),
    ("hedgerow", -24.0, 1.5, 75.0),
    ("wall_long", -33.0, -16.0, 8.0),
    ("crate_large", -43.0, -8.0, 12.0),
    ("crate_large", -42.6, -9.75, 12.0),
    ("wall_long", 7.0, -2.2, -72.0),
];
/// The north's landmarks in place of the south's.
const LANDMARKS: [(&str, &str); 2] = [("barn", "depot_shed"), ("water_tower", "silo")];

/// The smaller of two distances, rounding the corner where they are within
/// `k` of each other.
fn round_min(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

fn catmull(points: &[Vec3], at: f32) -> Vec3 {
    let i = (at as usize).min(points.len() - 2);
    let t = at - i as f32;
    let p = |k: isize| points[k.clamp(0, points.len() as isize - 1) as usize];
    let i = i as isize;
    let (a, b, c, d) = (p(i - 1), p(i), p(i + 1), p(i + 2));
    (b * 2.0
        + (c - a) * t
        + (a * 2.0 - b * 5.0 + c * 4.0 - d) * t * t
        + (b * 3.0 - a - c * 3.0 + d) * t * t * t)
        * 0.5
}

/// The shape the map is drawn from.
struct Shape {
    /// The west arm: places along it, with half its width there.
    arm: Vec<(Vec2, f32)>,
}

impl Shape {
    fn new() -> Self {
        let points = ARM.map(|(x, z, width)| vec3(x, z, width));
        let steps = 60;
        let arm = (0..=steps)
            .map(|i| {
                let p = catmull(&points, i as f32 / steps as f32 * (ARM.len() - 1) as f32);
                (vec2(p.x, p.y), p.z * 0.5)
            })
            .collect();
        Self { arm }
    }

    /// About how far `p` lies inside the land: negative over water.
    fn inland(&self, p: Vec2) -> f32 {
        let angle = p.y.atan2(p.x);
        // Even waves only: the coast is the same turned half round.
        let waves = [(2.0, 4.0, 0.5), (4.0, 2.5, 2.0), (6.0, 1.5, 0.7)];
        let coast = waves.iter().fold(50.0, |reach, &(n, size, from)| {
            reach + size * (n * angle + from).sin()
        });
        let arm = |p: Vec2| {
            let pairs = self.arm.windows(2).map(|pair| {
                let ((a, wa), (b, wb)) = (pair[0], pair[1]);
                let along = b - a;
                let share = ((p - a).dot(&along) / along.norm_squared()).clamp(0.0, 1.0);
                (p - a - along * share).norm() - (wa + (wb - wa) * share)
            });
            pairs.fold(f32::MAX, f32::min)
        };
        let ring = (p.norm() - RING.0).abs() - RING.1 * 0.5;
        // The arms round into the channel, and the river into the coast.
        let river = round_min(round_min(arm(p), ring, 3.0), arm(-p), 3.0);
        round_min(coast - p.norm(), river, 5.0)
    }

    /// The outline of each piece of land, traced at half a metre.
    fn outlines(&self) -> Vec<Vec<Vec2>> {
        const STEP: f32 = 0.5;
        const SIDE: i32 = 132;
        let spot = |x: i32, z: i32| vec2(x as f32, z as f32) * STEP;
        let mut land = HashMap::new();
        for x in -SIDE..=SIDE {
            for z in -SIDE..=SIDE {
                land.insert((x, z), self.inland(spot(x, z)));
            }
        }
        // Each cell's stretches of shore, from one crossed side to another,
        // with the land on the left.
        type Side = ((i32, i32), (i32, i32));
        let mut next: HashMap<Side, Side> = HashMap::new();
        for x in -SIDE..SIDE {
            for z in -SIDE..SIDE {
                let corners = [(x, z), (x + 1, z), (x + 1, z + 1), (x, z + 1)];
                let dry = corners.map(|corner| land[&corner] > 0.0);
                let side = |i: usize| {
                    let (a, b) = (corners[i], corners[(i + 1) % 4]);
                    (a.min(b), a.max(b))
                };
                let leaves: Vec<_> = (0..4).filter(|&i| dry[i] && !dry[(i + 1) % 4]).collect();
                for i in leaves {
                    // Round the cell to where the land begins again.
                    let back = (1..4)
                        .map(|k| (i + 4 - k) % 4)
                        .find(|&k| !dry[k] && dry[(k + 1) % 4]);
                    if let Some(back) = back {
                        next.insert(side(i), side(back));
                    }
                }
            }
        }
        let place = |(a, b): Side| {
            let (va, vb) = (land[&a], land[&b]);
            let (a, b) = (spot(a.0, a.1), spot(b.0, b.1));
            a + (b - a) * (va / (va - vb))
        };
        let mut rings = Vec::new();
        let mut starts: Vec<_> = next.keys().copied().collect();
        starts.sort();
        for start in starts {
            let mut ring = Vec::new();
            let mut at = start;
            while let Some(to) = next.remove(&at) {
                ring.push(place(at));
                at = to;
            }
            if ring.len() > 8 {
                rings.push(thin(&ring, 0.03));
            }
        }
        rings
    }
}

/// The closed `ring` without the points that lie within `off` of the line
/// between those kept.
fn thin(ring: &[Vec2], off: f32) -> Vec<Vec2> {
    fn keep(line: &[Vec2], off: f32, out: &mut Vec<Vec2>) {
        let (a, b) = (line[0], line[line.len() - 1]);
        let along = b - a;
        let away = |p: Vec2| {
            let share = (p - a).dot(&along) / along.norm_squared().max(1e-9);
            (p - a - along * share.clamp(0.0, 1.0)).norm()
        };
        let far = (1..line.len() - 1).max_by(|&i, &j| away(line[i]).total_cmp(&away(line[j])));
        match far {
            Some(i) if away(line[i]) > off => {
                keep(&line[..=i], off, out);
                keep(&line[i..], off, out);
            }
            _ => out.push(a),
        }
    }
    let half = ring.len() / 2;
    let mut out = Vec::new();
    keep(&ring[..=half], off, &mut out);
    let mut rest = ring[half..].to_vec();
    rest.push(ring[0]);
    keep(&rest, off, &mut out);
    out
}

/// `ring` moved `out` metres outwards, its corners mitred.
fn grown(ring: &[Vec2], out: f32) -> Vec<Vec2> {
    let n = ring.len();
    let area: f32 = (0..n)
        .map(|i| ring[i].x * ring[(i + 1) % n].y - ring[(i + 1) % n].x * ring[i].y)
        .sum();
    let normal = |i: usize| {
        let along = (ring[(i + 1) % n] - ring[i]).normalize();
        vec2(along.y, -along.x) * area.signum()
    };
    (0..n)
        .map(|i| {
            let (a, b) = (normal((i + n - 1) % n), normal(i));
            ring[i] + (a + b) * (out / (1.0 + a.dot(&b)).max(0.4))
        })
        .collect()
}

/// The strips between neighbouring rings round every piece of land, each ring
/// so far out and so high.
fn strips(land: &[Vec<Vec2>], rings: &[(f32, f32)]) -> Vec<([Vec3; 4], Vec3)> {
    let mut quads = Vec::new();
    for outline in land {
        let lines: Vec<Vec<Vec3>> = rings
            .iter()
            .map(|&(out, y)| {
                let ring = grown(outline, out);
                ring.into_iter().map(|p| vec3(p.x, y, p.y)).collect()
            })
            .collect();
        for i in 0..outline.len() {
            let next = (i + 1) % outline.len();
            for pair in lines.windows(2) {
                let corners = [pair[0][i], pair[0][next], pair[1][next], pair[1][i]];
                let face = (corners[1] - corners[0]).cross(&(corners[3] - corners[0]));
                if face.norm() < 1e-5 {
                    continue;
                }
                // Every face looks up, or out where it is steep.
                let normal = face.normalize();
                let normal = if normal.y < 0.0 { -normal } else { normal };
                quads.push((corners, normal));
            }
        }
    }
    quads
}

/// Writes quads, each four corners round a face with one normal, as an OBJ
/// mesh asset, and returns its id.
fn write_mesh(author: &Author, name: &str, quads: &[([Vec3; 4], Vec3)]) -> Uuid {
    let mut obj =
        String::from("# Generated by poise_arena from the arena's outline; do not edit\n");
    for (corners, normal) in quads {
        for corner in corners {
            writeln!(obj, "v {:.4} {:.4} {:.4}", corner.x, corner.y, corner.z).unwrap();
        }
        writeln!(obj, "vn {:.4} {:.4} {:.4}", normal.x, normal.y, normal.z).unwrap();
    }
    for (i, (corners, normal)) in quads.iter().enumerate() {
        let [a, b, c, d] = [1, 2, 3, 4].map(|k| i * 4 + k);
        let face = (corners[1] - corners[0]).cross(&(corners[2] - corners[0]));
        let order = if face.dot(normal) > 0.0 {
            [[a, b, c], [a, c, d]]
        } else {
            [[a, c, b], [a, d, c]]
        };
        for triangle in order {
            let corners = triangle.map(|v| format!("{v}//{}", i + 1));
            writeln!(obj, "f {}", corners.join(" ")).unwrap();
        }
    }
    let path = author.assets.join(format!("{name}.obj"));
    std::fs::write(&path, obj).unwrap();
    let id = stable(name);
    write_meta(&path.with_extension("meta"), id, name, TYPE_MESH);
    id
}

fn find(author: &Author, name: &str) -> GameObject {
    author
        .scene
        .objects()
        .find(|&object| author.scene.name(object) == name)
        .unwrap_or_else(|| panic!("no {name}"))
}

/// Smooth noise in 0..1, about `scale` metres across.
fn noise(p: Vec2, scale: f32, seed: u32) -> f32 {
    let p = p / scale;
    let hash = |x: f32, z: f32| {
        let mut h = (x as i32 as u32)
            .wrapping_mul(374_761_393)
            .wrapping_add((z as i32 as u32).wrapping_mul(668_265_263))
            .wrapping_add(seed.wrapping_mul(2_246_822_519));
        h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
        (h ^ (h >> 16)) as f32 / u32::MAX as f32
    };
    let (x, z) = (p.x.floor(), p.y.floor());
    let ease = |f: f32| f * f * (3.0 - 2.0 * f);
    let (u, v) = (ease(p.x - x), ease(p.y - z));
    let row = |z: f32| hash(x, z) + (hash(x + 1.0, z) - hash(x, z)) * u;
    row(z) + (row(z + 1.0) - row(z)) * v
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The ground's layers at `p`, `inland` metres from the shore, as the arena's
/// ground material takes them: dark and light grass, dirt and sand, then
/// gravel, field and mud, the last telling which way a field's rows run.
fn paint(p: Vec2, inland: f32) -> [f32; 8] {
    let mut layers = [0.0; 8];
    let patches = 0.7 * noise(p, 14.0, 1) + 0.3 * noise(p, 5.0, 8);
    layers[0] = smoothstep(0.6, 0.68, patches);
    layers[1] = smoothstep(0.36, 0.28, patches);
    let mut over = |layer: usize, weight: f32| {
        layers.iter_mut().for_each(|value| *value *= 1.0 - weight);
        layers[layer] += weight;
    };
    let rough = noise(p, 2.0, 3) - 0.5;
    // The lanes, on both halves.
    let mut lane = f32::MAX;
    for pair in LANES.iter().flat_map(|lane| lane.windows(2)) {
        let [a, b] = [pair[0], pair[1]].map(|(x, z)| vec2(x, z));
        for p in [p, -p] {
            let along = b - a;
            let share = ((p - a).dot(&along) / along.norm_squared()).clamp(0.0, 1.0);
            lane = lane.min((p - a - along * share).norm());
        }
    }
    over(3, smoothstep(2.0, 1.3, lane + rough));
    // Gravel where the teams start, dirt under each zone.
    let start = [p, -p].map(|p| (p - vec2(1.0, -37.0)).norm());
    over(
        4,
        smoothstep(6.0, 5.0, start[0].min(start[1]) + rough * 1.4),
    );
    for (x, z) in ZONES {
        over(
            2,
            0.8 * smoothstep(4.6, 3.6, (p - vec2(x, z)).norm() + rough * 2.0),
        );
    }
    // Mud along every shore.
    let reach = 0.9 + 1.2 * noise(p, 4.0, 7);
    over(6, smoothstep(reach, reach - 0.7, inland));
    layers
}

/// A fixed box: the middle and size of what `model` stops, as big as it is
/// drawn, so nothing passes through what it sees.
fn solid(model: &str) -> (Vec3, Vec3) {
    let (w, h, d) = match model {
        "wall_long" => (4.0, 1.6, 1.2),
        "crate_large" => (1.75, 1.7, 1.75),
        "hedgerow" => (4.6, 1.7, 1.5),
        "barn" => (7.0, 6.2, 4.9),
        "depot_shed" => (6.0, 4.2, 4.1),
        "water_tower" => (3.4, 10.0, 3.4),
        "silo" => (3.9, 12.0, 3.9),
        "tree_large" => (1.3, 4.0, 1.2),
        "lamp" => (0.5, 2.4, 0.5),
        other => panic!("no solid for {other}"),
    };
    (vec3(0.0, h * 0.5, 0.0), vec3(w, h, d))
}

fn turn(degrees: f32) -> UnitQuaternion<f32> {
    UnitQuaternion::from_euler_angles(0.0, degrees.to_radians(), 0.0)
}

fn main() {
    let mut author = Author::with_arena();
    let assets = author.assets.clone();
    let material =
        |name: &str| -> Uuid { asset_id(&assets, &format!("generated/materials/sunny/{name}")) };
    let arena = find(&author, "Arena");
    let base = author.scene.transform(arena).position;
    let shape = Shape::new();
    let land = shape.outlines();
    println!("{} pieces of land", land.len());
    let shore = WaterPath {
        points: Vec::new(),
        cell_size: SEA_CELL,
        obstacles: Vec::new(),
        waterlines: Vec::new(),
        openings: Vec::new(),
        land: land.clone(),
    };
    // Exact by the shore, where it matters, and quick elsewhere.
    let inland = |p: Vec2| match shape.inland(p) {
        far if far.abs() > 4.0 => far,
        _ => -shore.beyond_land(p),
    };

    // Out: everything of the arena's but its light and its ground.
    let creek = author
        .scene
        .read_component::<ComponentWater, _, _>(find(&author, "Arena Creek"), Clone::clone)
        .unwrap();
    let kept = ["Arena", "Sky", "Sun", "Post Process"];
    let roots: Vec<_> = author
        .scene
        .objects()
        .filter(|&object| author.scene.parent(object) == author.scene.parent(arena))
        .filter(|&object| !kept.contains(&author.scene.name(object).as_str()))
        .collect();
    let pieces: Vec<_> = author
        .scene
        .children(arena)
        .filter(|&object| author.scene.name(object) != "Arena Ground")
        .collect();
    for object in roots.into_iter().chain(pieces) {
        author.scene.delete(object);
    }
    author.scene.flush_deletes();
    let post = find(&author, "Post Process");
    author.scene.remove_component::<ComponentFogOfWar>(post);
    author
        .scene
        .write_component::<ComponentArena, _>(arena, |arena| {
            // No wall: the coast is the edge, and the sea goes on past it.
            arena.border_inner.clear();
            arena.border_outer.clear();
            (arena.columns, arena.rows) = (200, 200);
            arena.cell_size = 1.0;
        });

    // The ground tanks drive and land on, in rows cut at the shores.
    let (mut low, mut high) = (vec2(f32::MAX, f32::MAX), vec2(f32::MIN, f32::MIN));
    for p in land.iter().flatten() {
        low = low.inf(p);
        high = high.sup(p);
    }
    let mut quads = Vec::new();
    let rows = ((high.y - low.y) / GROUND_ROW).ceil() as usize;
    let columns = ((high.x - low.x) / GROUND_ROW).ceil() as usize;
    for row in 0..rows {
        let z0 = low.y + row as f32 * GROUND_ROW;
        let mut from: Option<f32> = None;
        for column in 0..=columns {
            let x = low.x + column as f32 * GROUND_ROW;
            let dry = inland(vec2(x + GROUND_ROW * 0.5, z0 + GROUND_ROW * 0.5)) > 0.0;
            match from {
                None if dry => from = Some(x),
                Some(x0) if !dry => {
                    let z1 = z0 + GROUND_ROW;
                    let corner = |x: f32, z: f32| vec3(x, 0.0, z);
                    quads.push((
                        [corner(x0, z0), corner(x, z0), corner(x, z1), corner(x0, z1)],
                        Vec3::y(),
                    ));
                    from = None;
                }
                _ => {}
            }
        }
    }
    let ground = write_mesh(&author, "game/meshes/poise_arena_ground", &quads);
    let floor = author.object("Knockout Ground", Some(arena), Vec3::zeros());
    author.scene.add_component(
        floor,
        ComponentRigidBody {
            ty: RigidBodyType::Fixed,
            gravity_scale: 0.0,
            can_sleep: false,
            ..Default::default()
        },
    );
    author.scene.add_component(
        floor,
        ComponentCollider {
            shape: ColliderShape::TriangleMesh {
                mesh: AssetRef::from_id(ground),
            },
            friction: 0.8,
            ..Default::default()
        },
    );
    author.scene.add_component(floor, ComponentDriveSurface {});

    // Each bridge's deck and its railings, as high as they are drawn.
    for (name, x, z, yaw) in BRIDGES {
        author.instance(
            "generated/prefabs/sunny/bridge",
            &format!("Arena Prop Bridge {name}"),
            Some(arena),
            vec3(x, 0.0, z),
            yaw,
        );
        let mut solid = |name: String, across: f32, y: f32, size: Vec3| {
            let center = vec3(x, y, z) + turn(yaw) * vec3(across, 0.0, 0.0);
            let object = author.solid(arena, &name, center, size);
            author.scene.set_transform(
                object,
                &Transform::from_components(center, turn(yaw), Vec3::repeat(1.0)).matrix(),
            );
            object
        };
        let deck = solid(
            format!("Bridge Deck {name}"),
            0.0,
            -0.2,
            vec3(5.0, 0.4, 9.4),
        );
        for (i, across) in [-2.3, 2.3].into_iter().enumerate() {
            solid(
                format!("Arena Bridge Rail {name} {i}"),
                across,
                0.5,
                vec3(0.35, 1.1, 9.4),
            );
        }
        author.scene.add_component(deck, ComponentDriveSurface {});
    }

    // The drawn ground: its height, dropping to the river's bed inside the
    // bank's lip, and its paint.
    const SAMPLES: u32 = 801;
    const PIXELS: u32 = 800;
    let terrain = find(&author, "Arena Ground");
    let size = author
        .scene
        .read_component::<ComponentTerrain, _, _>(terrain, |terrain| terrain.size)
        .unwrap();
    // Row 0 is the +Z edge, as the terrain lays its UVs.
    let height = ImageBuffer::<Luma<u16>, _>::from_fn(SAMPLES, SAMPLES, |column, row| {
        let share = vec2(column as f32, row as f32) / (SAMPLES - 1) as f32;
        let p = vec2((share.x - 0.5) * size.x, (0.5 - share.y) * size.y);
        let t = ((inland(p) - 0.05) / 0.4).clamp(0.0, 1.0);
        Luma([(t * f32::from(u16::MAX)).round() as u16])
    });
    let mut masks = [0; 2].map(|_| ImageBuffer::<Rgba<u8>, _>::new(PIXELS, PIXELS));
    for row in 0..PIXELS {
        for column in 0..PIXELS {
            let share = vec2(column as f32 + 0.5, row as f32 + 0.5) / PIXELS as f32;
            let p = vec2((share.x - 0.5) * size.x, (0.5 - share.y) * size.y);
            let layers = paint(p, inland(p)).map(|w| (w.clamp(0.0, 1.0) * 255.0).round() as u8);
            for (mask, layers) in masks.iter_mut().zip(layers.chunks(4)) {
                mask.put_pixel(
                    column,
                    row,
                    Rgba([layers[0], layers[1], layers[2], layers[3]]),
                );
            }
        }
    }
    let texture = |name: &str, save: &dyn Fn(&std::path::Path)| {
        let path = assets.join(format!("{name}.png"));
        save(&path);
        write_meta(
            &path.with_extension("meta"),
            stable(name),
            name,
            TYPE_TEXTURE,
        );
        stable(name)
    };
    let height = texture("game/meshes/poise_arena_height", &|path| {
        height.save(path).unwrap()
    });
    let masks = ["a", "b"].map(|which| {
        let mask = &masks[usize::from(which == "b")];
        texture(
            &format!("game/materials/poise_ground_mask_{which}"),
            &|path| mask.save(path).unwrap(),
        )
    });
    // The arena's ground material over these masks.
    let text = std::fs::read_to_string(assets.join("generated/ground/sunny.cxmat")).unwrap();
    let mut paint: serde_json::Value = serde_json::from_str(&text).unwrap();
    for variable in paint["variables"].as_array_mut().unwrap() {
        for (name, mask) in ["mask_a_texture", "mask_b_texture"].into_iter().zip(masks) {
            if variable["name"] == name {
                variable["value"] = serde_json::json!({"Texture2D": {"Asset": mask}});
            }
        }
    }
    let name = "game/materials/poise_ground";
    let path = assets.join(format!("{name}.cxmat"));
    std::fs::write(&path, serde_json::to_string_pretty(&paint).unwrap()).unwrap();
    write_meta(
        &path.with_extension("meta"),
        stable(name),
        name,
        TYPE_MATERIAL,
    );
    author
        .scene
        .write_component::<ComponentTerrain, _>(terrain, |terrain| {
            terrain.heightmap = AssetRef::from_id(height);
            terrain.material = AssetRef::from_id(stable(name));
        });

    // One water for the sea and the river.
    let sea = author.object("Sea", Some(arena), vec3(0.0, WATER_Y, 0.0));
    let mut water = creek;
    water.points = [-SEA_REACH, SEA_REACH]
        .map(|x| WaterPoint {
            position: vec2(x, 0.0),
            width: SEA_REACH * 2.0,
        })
        .to_vec();
    water.cell_size = SEA_CELL;
    water.foam_width = 0.6;
    water.obstacles.clear();
    water.openings.clear();
    water.land = land
        .iter()
        .map(|outline| WaterLand {
            outline: outline.clone(),
        })
        .collect();
    author.scene.add_component(sea, water);

    // The banks: a grassy edge's earth wall down into the water.
    let quads = strips(&land, &[(-LIP, 0.02), (0.0, 0.02), (LEAN, FOOT_Y)]);
    let mesh = write_mesh(&author, "game/meshes/poise_arena_bank", &quads);
    let bank = author.object("Coast bank", Some(arena), Vec3::zeros());
    author.scene.add_component(
        bank,
        ComponentMesh {
            mesh: AssetRef::from_id(mesh),
            material: AssetRef::from_id(material("creek_bank")),
            cast_shadows: true,
        },
    );

    // What stands on the land.
    for (half, turned) in [("South", 0.0), ("North", 180.0)] {
        for (i, (model, x, z, yaw)) in PROPS.into_iter().enumerate() {
            let other = LANDMARKS.iter().find(|(south, _)| *south == model);
            let model = match other {
                Some((_, north)) if turned > 0.0 => north,
                _ => model,
            };
            let position = turn(turned) * vec3(x, 0.0, z);
            let kind = match model {
                "wall_long" => "Wall",
                "lamp" | "tree_large" => "Prop",
                _ => "Cover",
            };
            let name = format!("Arena {kind} {half} {model} {i}");
            let root = author.instance(
                &format!("generated/prefabs/sunny/{model}"),
                &name,
                Some(arena),
                position,
                yaw + turned,
            );
            let (center, size) = solid(model);
            author.solid(root, &format!("{name} collision 0"), center, size);
            if model == "tree_large" {
                // Its crown, over the tanks that drive past the trunk.
                let (center, size) = (vec3(0.0, 2.9, 0.1), vec3(3.0, 2.4, 2.0));
                author.solid(root, &format!("{name} collision 1"), center, size);
            }
        }
    }

    let world = |x: f32, z: f32| base + vec3(x, 0.0, z);
    for (i, (x, z)) in ZONES.into_iter().enumerate() {
        let zone = author.object(&format!("Zone {i}"), None, world(x, z));
        let mut capture = ComponentCaptureZone::default();
        capture.index = i as u32;
        author.scene.add_component(zone, capture);
    }
    for (name, gun, shots, x, z) in PICKUPS {
        let pickup = author.object(&format!("{name} Pickup"), None, world(x, z));
        let mut component = ComponentGunPickup::default();
        component.gun = gun;
        component.shots = shots;
        author.scene.add_component(pickup, component);
        let rail = gun == Gun::RailGun;
        let width = if rail { 0.28 } else { 0.6 };
        let paint = material(if rail { "pickup_blue" } else { "pickup_yellow" });
        let steel = material("metal_caps");
        for (part, center, size, paint) in [
            ("Stand", vec3(0.0, 0.2, 0.0), vec3(1.2, 0.4, 1.2), steel),
            (
                "Barrel",
                vec3(0.0, 0.8, 0.2),
                vec3(width, width, 2.2),
                paint,
            ),
            ("Breech", vec3(0.0, 0.75, -0.6), vec3(0.7, 0.6, 0.7), steel),
        ] {
            author.slab(pickup, &format!("{name} {part}"), center, size, paint);
        }
    }
    let game = author.object("Domination", None, Vec3::zeros());
    author
        .scene
        .add_component(game, ComponentDomination::default());

    // The player and two bots against three bots.
    for (team, (spots, yaw), paint) in [
        (1, BLUE, "game/materials/tanks/sunny/player_1"),
        (2, RED, "game/materials/tanks/sunny/player_2"),
    ] {
        for (i, (x, z)) in spots.into_iter().enumerate() {
            let player = team == 1 && i == 0;
            let name = match (player, team) {
                (true, _) => "Player".to_string(),
                (_, 1) => format!("Blue {i}"),
                _ => format!("Red {}", i + 1),
            };
            let tank = author.instance(PLAYER_PREFAB, &name, None, world(x, z), yaw);
            if player {
                author.enlist(tank, team);
                let camera = author.part(tank, "Camera");
                author
                    .scene
                    .write_component::<ComponentTankCamera, _>(camera, |camera| {
                        camera.zoom = 1.15;
                        camera.max_zoom = 1.4;
                    });
            } else {
                let mut driver = ComponentDummyDriver::default();
                driver.gun = if i == 1 { Gun::MachineGun } else { Gun::Rifle };
                driver.boot_range = 5.0 + 0.7 * i as f32;
                driver.aim_error = 1.6 + 0.3 * i as f32;
                author.crew(tank, team, paint, driver);
            }
            // Touching the water is the end of a tank.
            let body = author.part(tank, "Tank");
            author
                .scene
                .write_component::<ComponentKnockout, _>(body, |knockout| {
                    knockout.kill_height = WATER_Y;
                });
        }
    }
    author.save("game/scenes/poise_arena", "arena/scene");
}
