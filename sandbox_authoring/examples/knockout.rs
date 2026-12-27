//! PROTOTYPE (#610): authors `assets/game/scenes/knockout.cxscene`, the
//! knockout prototype's domination match. Run from the repository root:
//! `cargo run --release -p sandbox_authoring --example knockout`.
//!
//! The map is four islands of about one size, one in the middle and three round
//! it, with a river between them all. Each has a theme: the west team's is a
//! farm, the east team's a depot, the north one a barnyard and the middle one a
//! windmill in an orchard. The ground, its collider, the banks and the water all
//! come from the same outlines, and one water fills the sea and the river, so
//! nothing overlaps. It keeps the scene's sky, sun, post-processing, farmhouse and
//! tall grass, and makes everything else anew.
#![recursion_limit = "256"]

mod author;

use std::collections::HashMap;
use std::fmt::Write;
use std::sync::LazyLock;

use author::{asset_id, stable, write_meta, Author, PLAYER_PREFAB};
use calyx_authoring::{TYPE_MATERIAL, TYPE_MESH, TYPE_TEXTURE};
use calyx_engine::assets::AssetRef;
use calyx_engine::component::{
    ColliderShape, ComponentCollider, ComponentID, ComponentMesh, ComponentRigidBody, RigidBodyType,
};
use calyx_engine::math::Transform;
use calyx_engine::scene::GameObject;
use calyx_engine::terrain::ComponentTerrain;
use calyx_engine::utils::Uuid;
use calyx_engine::water::{ComponentWater, WaterLand, WaterPath, WaterPoint};
use image::{ImageBuffer, Luma, Rgba};
use nalgebra::UnitQuaternion;
use nalgebra_glm::{vec2, vec3, Vec2, Vec3};
use sandbox::arena::ComponentArena;
use sandbox::collision::LOW_COVER;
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

/// The map is laid out round its middle, in angles from east to north in
/// degrees and metres from the middle, and then `bend` pushes all of it out of
/// round. The shores of the channel round the middle island, before the bend.
const RING: (f32, f32) = (30.0, 40.0);
/// The arms that run from it to the sea: which way, and how fast each widens
/// near the sea.
const ARMS: [(f32, f32); 3] = [(30.0, 0.7), (150.0, 0.15), (270.0, 0.4)];
/// Half an arm's width, before it widens.
const ARM: f32 = 5.0;
/// Capes and bays along the coast and the channel's two shores: where, how wide
/// in degrees, and how far out from the middle the shore moves there.
const COAST: [(f32, f32, f32); 11] = [
    (200.0, 8.0, 6.0),
    (176.0, 6.0, 4.0),
    (253.0, 7.0, 6.0),
    (232.0, 6.0, -1.5),
    (322.0, 9.0, 3.0),
    (350.0, 6.0, 6.0),
    (300.0, 7.0, -1.5),
    (95.0, 8.0, 8.0),
    (60.0, 8.0, 3.0),
    (131.0, 6.0, 5.0),
    (115.0, 6.0, -1.0),
];
const INNER: [(f32, f32, f32); 6] = [
    (125.0, 11.0, -1.5),
    (52.0, 10.0, -1.0),
    (2.0, 12.0, -2.0),
    (270.0, 20.0, 1.5),
    (94.0, 11.0, 2.3),
    (219.0, 12.0, 4.0),
];
const OUTER: [(f32, f32, f32); 5] = [
    (113.0, 6.0, 3.0),
    (66.0, 6.0, 3.5),
    (178.0, 6.0, 1.5),
    (312.0, 7.0, 1.5),
    (210.0, 7.0, -1.6),
];

/// Zone A is on the west island, B on the middle one, C on the east one and D on
/// the north one. B and D are about as far to drive for one team as for the other.
const ZONES: [(f32, f32); 4] = [(188.0, 52.0), (195.0, 11.4), (352.0, 52.0), (104.0, 52.0)];
/// Where the west team starts, and which way it faces, in degrees. The east
/// team's is the same mirrored.
const START: ([(f32, f32); 3], f32) = ([(236.0, 51.5), (239.0, 55.5), (233.0, 55.5)], 0.0);
/// The guns to pick up, as far from one team as from the other.
const PICKUPS: [(&str, Gun, u32, f32, f32); 2] = [
    ("Rail Gun", Gun::RailGun, 6, 90.0, 58.0),
    ("Rocket Launcher", Gun::RocketLauncher, 3, 270.0, 22.0),
];
/// The bridges, each square to the water: over the ring, and over the arms.
const BRIDGES: [(&str, f32, f32); 6] = [
    ("North", 90.0, 35.0),
    ("West", 210.0, 35.0),
    ("East", 330.0, 35.0),
    ("Northwest", 150.0, 53.0),
    ("Northeast", 30.0, 53.0),
    ("South", 270.0, 53.0),
];
/// How long a bridge is, in metres, and how long its model is.
const SPAN: f32 = 14.4;
const BRIDGE_MODEL: f32 = 9.4;
/// The lanes worn between the starts, the bridges and the zones: the west's,
/// and the same mirrored.
const LANES: [&[(f32, f32)]; 4] = [
    &[(236.0, 52.0), (255.0, 53.0), (270.0, 53.0)],
    &[(236.0, 52.0), (217.0, 51.5), (210.0, 35.0), (195.0, 11.4)],
    &[
        (217.0, 51.5),
        (188.0, 52.0),
        (150.0, 53.0),
        (118.0, 52.0),
        (90.0, 51.0),
    ],
    &[(90.0, 58.0), (90.0, 35.0), (90.0, 7.0), (195.0, 11.4)],
];
/// The crop fields: the middle and the size of each.
const FIELDS: [(f32, f32, f32, f32); 4] = [
    (-58.4, 9.7, 8.0, 11.0),
    (-31.3, -32.4, 8.0, 7.0),
    (-28.0, 35.6, 8.0, 6.0),
    (28.0, 35.6, 8.0, 6.0),
];
/// Round yards: how the ground is painted, the middle and the radius.
const YARDS: [(usize, f32, f32, f32); 8] = [
    (GRAVEL, 236.0, 54.0, 6.0),
    (GRAVEL, 304.0, 54.0, 6.0),
    (GRAVEL, 222.0, 61.5, 3.6),
    (GRAVEL, 99.3, 61.5, 3.6),
    (GRAVEL, 90.0, 58.0, 2.8),
    (DIRT, 207.0, 59.0, 6.4),
    (DIRT, 109.0, 57.5, 6.0),
    (DIRT, 20.6, 8.5, 5.2),
];
/// The depot's gravel yard: from one angle to another, and from one radius to
/// another.
const DEPOT: (f32, f32, f32, f32) = (312.0, 349.0, 41.5, 65.0);
/// The orchard's rows, along Z: how far each is from the middle, and where it
/// begins and ends.
const ROWS: [(f32, f32, f32); 2] = [(-12.0, 2.5, 16.0), (-17.5, 2.5, 15.5)];
const DARK: usize = 0;
const DIRT: usize = 2;
const SAND: usize = 3;
const GRAVEL: usize = 4;
const FIELD: usize = 5;
const MUD: usize = 6;

/// What stands on the west, east and north islands: the model, its place, and
/// how far it is turned from facing the middle, in degrees.
const PROPS: &[(&str, f32, f32, f32)] = &[
    // The farm. The farmhouse is at 207, 60.5.
    ("water_tower", 222.0, 61.5, 0.0),
    ("hay_bale", 202.65, 61.2, 0.0),
    ("hay_bale", 202.65, 59.3, 0.0),
    ("hay_bale", 194.3, 57.8, 30.0),
    ("tractor", 187.5, 62.0, 25.0),
    ("wall_long", 190.6, 42.5, 0.0),
    ("wall_long", 185.3, 42.5, 0.0),
    ("hedgerow", 242.0, 43.5, 0.0),
    ("rock_large", 252.0, 42.5, 20.0),
    ("wall_long", 254.0, 60.0, 0.0),
    ("tree_large", 230.0, 63.0, 30.0),
    ("tree_large", 262.5, 61.0, 0.0),
    ("tree_large", 159.5, 61.0, 70.0),
    ("hedgerow", 162.0, 44.0, 0.0),
    // The depot.
    ("depot_shed", 333.0, 61.0, 0.0),
    ("depot_shed", 319.0, 61.5, 0.0),
    ("fuel_tank", 345.0, 62.0, 0.0),
    ("crate_pile", 320.5, 44.5, 10.0),
    ("crate_pile", 340.0, 44.0, 200.0),
    ("crate_large", 326.5, 55.5, 5.0),
    ("tractor", 352.5, 62.0, -25.0),
    ("barrier_hazard", 349.0, 42.5, 0.0),
    ("barrier_hazard", 353.0, 42.5, 0.0),
    ("wall_long", 298.0, 43.5, 0.0),
    ("crate_pile", 288.0, 43.0, 30.0),
    ("wall_long", 286.0, 60.0, 0.0),
    ("crate_pile", 9.0, 61.0, -20.0),
    ("sandbag_stack", 3.0, 61.0, 0.0),
    ("chimney", 310.0, 63.5, 0.0),
    ("tree_large", 277.5, 61.0, 0.0),
    ("tree_large", 20.5, 61.0, 70.0),
    ("hedgerow", 18.0, 44.0, 0.0),
    // The barnyard, with its paddock on the east.
    ("barn", 109.0, 60.5, 180.0),
    ("silo", 99.3, 61.5, 0.0),
    ("hay_bale", 113.7, 60.0, 0.0),
    ("hay_bale", 113.7, 61.6, 0.0),
    ("wall_long", 103.0, 44.0, 0.0),
    ("wall_long", 75.5, 44.0, 0.0),
    ("tree_large", 124.0, 62.5, 0.0),
    ("tree_large", 49.0, 62.5, 0.0),
    ("crate_pile", 133.0, 61.0, 10.0),
    ("crate_pile", 43.5, 61.0, 170.0),
    ("tree", 81.0, 62.5, 0.0),
    // Lamps away from the bridges.
    ("lamp", 246.0, 57.5, 0.0),
    ("lamp", 294.0, 57.5, 0.0),
    ("lamp", 199.4, 56.0, 0.0),
    ("lamp", 340.0, 56.5, 0.0),
    ("lamp", 95.0, 55.5, 0.0),
    ("lamp", 85.0, 55.5, 0.0),
];
/// The paddock on the north island: its place, and its pieces: how far each is
/// to the side and outwards, and its turn.
const PADDOCK: (f32, f32) = (66.0, 62.0);
const PIECES: [(&str, f32, f32, f32); 6] = [
    ("fence", -4.05, 1.6, 0.0),
    ("fence", 0.0, 1.6, 0.0),
    ("fence", 4.05, 1.6, 0.0),
    ("fence", -6.25, -0.5, 90.0),
    ("fence", 6.25, -0.5, 90.0),
    ("feed_trough", 0.0, -1.9, 0.0),
];
/// What stands on the middle island besides the windmill: an orchard on the
/// west, hedges and walls elsewhere.
const MIDDLE: &[(&str, f32, f32, f32)] = &[
    ("orchard_tree", 159.4, 12.8, 0.0),
    ("orchard_tree", 141.6, 15.3, 40.0),
    ("orchard_tree", 129.6, 18.8, 80.0),
    ("orchard_tree", 165.6, 18.1, 10.0),
    ("orchard_tree", 151.5, 19.9, 60.0),
    ("orchard_tree", 141.3, 22.4, 20.0),
    ("wall_long", 58.0, 14.5, 0.0),
    ("lamp", 115.0, 21.5, 0.0),
    ("wall_short", 262.0, 15.0, 0.0),
    ("hedgerow", 20.0, 21.5, 0.0),
    ("tree_large", 48.0, 21.5, 0.0),
    ("hedgerow", 239.0, 22.0, 0.0),
    ("hedgerow", 254.5, 22.0, 0.0),
    ("rock_large", 295.0, 21.5, 0.0),
];
/// The windmill, before the bend.
const WINDMILL: Vec2 = Vec2::new(8.0, 3.0);
/// Boulders in the river. Nothing stands on them: the water has a tank first.
const STONES: [(f32, f32); 9] = [
    (62.0, 33.8),
    (121.0, 35.4),
    (184.0, 34.0),
    (243.0, 35.2),
    (296.0, 33.9),
    (358.0, 35.2),
    (148.5, 62.0),
    (31.5, 63.0),
    (271.5, 62.5),
];
/// The scene this writes, and starts from.
const SCENE: &str = "game/scenes/knockout";
/// Where the farmhouse stands.
const FARMHOUSE: (f32, f32) = (207.0, 60.5);
/// The scene's parts of the farmhouse: how far each is from its middle, and
/// how far it is turned.
const FARMHOUSE_PARTS: [(&str, (f32, f32), f32); 2] = [
    ("Arena Wall Farmhouse", (11.0, 13.0), 0.0),
    ("Arena Prop Farmhouse Roof", (0.0, 0.0), -12.0),
];
/// Where the patches of tall grass go.
const BRUSH: [(&str, f32, f32); 7] = [
    ("Creek West", 173.5, 44.5),
    ("Farmyard", 246.5, 62.0),
    ("Barn", 6.5, 44.5),
    ("Depot", 293.0, 62.5),
    ("Orchard", 138.5, 46.5),
    ("Fork East", 41.5, 46.5),
    ("Yard East", 180.0, 22.5),
];

/// The place at `angle` degrees and `radius` metres.
fn polar(angle: f32, radius: f32) -> Vec2 {
    let (sin, cos) = angle.to_radians().sin_cos();
    vec2(cos, sin) * radius
}

/// Where the laid out `p` goes: slow waves shift it by up to about 9 m, so
/// what stands close together still does, and nothing comes out round.
fn bend(p: Vec2) -> Vec2 {
    p + shift(p)
}

fn shift(p: Vec2) -> Vec2 {
    vec2(
        6.0 * (0.055 * p.y + 0.6).sin() + 3.5 * (0.075 * p.x + 0.04 * p.y + 2.0).sin(),
        6.0 * (0.06 * p.x + 1.1).sin() + 3.5 * (0.07 * p.y - 0.05 * p.x + 4.0).sin(),
    )
}

/// The laid out place that `bend` puts at `p`.
fn unbend(p: Vec2) -> Vec2 {
    (0..14).fold(p, |from, _| p - shift(from))
}

/// Where the place at `angle` and `radius` goes.
fn spot(angle: f32, radius: f32) -> Vec2 {
    bend(polar(angle, radius))
}

/// The angle that points away from the middle there, after the bend.
fn outward(angle: f32, radius: f32) -> f32 {
    let along = spot(angle, radius + 0.5) - spot(angle, radius - 0.5);
    along.y.atan2(along.x).to_degrees()
}

/// Where a bridge stands and its yaw, straight over its water.
fn over_water(angle: f32, radius: f32) -> (Vec2, f32) {
    let yaw = if ARMS.iter().any(|arm| arm.0 == angle) {
        -outward(angle, radius)
    } else {
        let shore = spot(angle + 2.0, radius) - spot(angle - 2.0, radius);
        180.0 - shore.y.atan2(shore.x).to_degrees()
    };
    (spot(angle, radius), yaw)
}

/// How far `bumps` move a shore at `angle` degrees.
fn bumps(bumps: &[(f32, f32, f32)], angle: f32) -> f32 {
    let one = |&(at, wide, out): &(f32, f32, f32)| {
        let off = (angle - at + 540.0).rem_euclid(360.0) - 180.0;
        out * (-(off / wide).powi(2)).exp()
    };
    bumps.iter().map(one).sum()
}

/// The smaller of two distances, rounding the corner where they are within
/// `k` of each other.
fn round_min(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

/// The shape the map is drawn from.
struct Shape;

impl Shape {
    /// About how far `p` lies inside the land: negative over water.
    fn inland(&self, p: Vec2) -> f32 {
        let p = unbend(p);
        let angle = p.y.atan2(p.x).to_degrees();
        let coast = 65.8 + 2.0 * (3.0 * (angle - 90.0)).to_radians().cos() + bumps(&COAST, angle);
        let inner = RING.0 + bumps(&INNER, angle);
        let outer = RING.1 + bumps(&OUTER, angle);
        let mut river = (inner - p.norm()).max(p.norm() - outer);
        for (arm, widens) in ARMS {
            let along = polar(arm, 1.0);
            let out = p.dot(&along);
            if out > 0.0 {
                // From the ring outwards.
                let half = ARM + (out - 59.0).max(0.0) * widens;
                let across = (p - along * out.max((RING.0 + RING.1) * 0.5)).norm();
                river = round_min(river, across - half, 3.0);
            }
        }
        round_min(coast - p.norm(), river, 5.0)
    }

    /// The outline of each piece of land, traced at half a metre.
    fn outlines(&self) -> Vec<Vec<Vec2>> {
        const STEP: f32 = 0.5;
        const SIDE: i32 = 184;
        let corner = |x: i32, z: i32| vec2(x as f32, z as f32) * STEP;
        let mut land = HashMap::new();
        for x in -SIDE..=SIDE {
            for z in -SIDE..=SIDE {
                land.insert((x, z), self.inland(corner(x, z)));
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
            let (a, b) = (corner(a.0, a.1), corner(b.0, b.1));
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
    let mut obj = String::from("# Generated by knockout from the arena's outline; do not edit\n");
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

/// A random share in 0..1 for a cell.
fn hash(x: i32, z: i32, seed: u32) -> f32 {
    let mut h = (x as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((z as u32).wrapping_mul(668_265_263))
        .wrapping_add(seed.wrapping_mul(2_246_822_519));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    (h ^ (h >> 16)) as f32 / u32::MAX as f32
}

/// Smooth noise in 0..1, about `scale` metres across.
fn noise(p: Vec2, scale: f32, seed: u32) -> f32 {
    let p = p / scale;
    let hash = |x: f32, z: f32| hash(x as i32, z as i32, seed);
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

/// The lanes' stretches after the bend. Where one meets a bridge, it runs
/// straight on and off it.
static STRETCHES: LazyLock<Vec<(Vec2, Vec2)>> = LazyLock::new(|| {
    let mut stretches = Vec::new();
    for lane in LANES {
        for mirrored in [false, true] {
            let mut line: Vec<Vec2> = Vec::new();
            for &(angle, radius) in lane {
                let middle = (angle, radius) == ZONES[1];
                let angle = if mirrored && !middle {
                    (540.0 - angle) % 360.0
                } else {
                    angle
                };
                let bridge = BRIDGES
                    .iter()
                    .any(|&(_, at, out)| (at, out) == (angle, radius));
                if !bridge {
                    line.push(spot(angle, radius));
                    continue;
                }
                let (p, yaw) = over_water(angle, radius);
                let off = turn(yaw) * vec3(0.0, 0.0, SPAN * 0.5 + 2.3);
                let mut ends = [p + vec2(off.x, off.z), p - vec2(off.x, off.z)];
                let from = line[line.len() - 1];
                if (ends[1] - from).norm() < (ends[0] - from).norm() {
                    ends.reverse();
                }
                line.extend(ends);
            }
            stretches.extend(line.windows(2).map(|pair| (pair[0], pair[1])));
        }
    }
    stretches
});

/// How far `p` is from the middle of the nearest lane.
fn off_lanes(p: Vec2) -> f32 {
    let away = STRETCHES.iter().map(|&(a, b)| {
        let along = b - a;
        let share = ((p - a).dot(&along) / along.norm_squared()).clamp(0.0, 1.0);
        (p - a - along * share).norm()
    });
    away.fold(f32::MAX, f32::min)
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
    // Longer grass along every shore.
    let verge = 2.6 + 2.0 * noise(p, 3.5, 14);
    over(DARK, 0.9 * smoothstep(verge, verge - 1.0, inland));
    // Dirt worn into the grass here and there.
    over(DIRT, smoothstep(0.78, 0.86, noise(p, 6.0, 2)));
    // Where it was laid out.
    let laid = unbend(p);
    for (x, from, to) in ROWS {
        let past = (laid.x - x).abs().max(from - laid.y).max(laid.y - to);
        over(DARK, smoothstep(1.2, 0.7, past + rough * 0.6));
    }
    over(SAND, smoothstep(2.0, 1.3, off_lanes(p) + rough));
    let (from, to, near, far) = DEPOT;
    let (angle, out) = (laid.y.atan2(laid.x).to_degrees(), laid.norm());
    let angle = angle.rem_euclid(360.0);
    let along = (from - angle).max(angle - to).to_radians() * out;
    let yard = along.max(near - out).max(out - far);
    over(GRAVEL, smoothstep(0.6, -0.4, yard + rough * 1.8));
    for (layer, angle, radius, size) in YARDS {
        let away = (p - spot(angle, radius)).norm() + rough * 1.6;
        over(layer, smoothstep(size, size - 0.9, away));
    }
    // Dirt under each zone.
    for (angle, radius) in ZONES {
        let away = (p - spot(angle, radius)).norm() + rough * 2.0;
        over(DIRT, 0.8 * smoothstep(4.6, 3.6, away));
    }
    for (x, z, w, d) in FIELDS {
        let off = p - bend(vec2(x, z));
        if off.x.abs() < w * 0.5 && off.y.abs() < d * 0.5 {
            over(FIELD, 1.0);
            layers[7] = if w > d { 1.0 } else { 0.0 };
            return layers;
        }
    }
    // Mud along every shore.
    let reach = 0.9 + 1.2 * noise(p, 4.0, 7);
    over(MUD, smoothstep(reach, reach - 0.7, inland));
    layers
}

/// The boxes that `model` stops things with, each its middle and its size: as
/// big as it is drawn, so nothing passes through what it sees.
fn solids(model: &str) -> Vec<(Vec3, Vec3)> {
    let block = |w: f32, h: f32, d: f32| vec![(vec3(0.0, h * 0.5, 0.0), vec3(w, h, d))];
    // A trunk with a crown over the tanks that drive past it.
    let tree = |trunk: f32, w: f32, low: f32, high: f32, d: f32| {
        let crown = vec3(w, high - low, d);
        vec![
            (vec3(0.0, high * 0.5, 0.0), vec3(trunk, high, trunk)),
            (vec3(0.0, (low + high) * 0.5, 0.0), crown),
        ]
    };
    match model {
        "wall_long" => block(4.0, 1.6, 1.2),
        "wall_short" => block(2.0, 1.6, 1.2),
        "crate_large" => block(1.75, 1.7, 1.75),
        "crate_framed" => block(1.2, 1.15, 1.2),
        "crate_pile" => vec![
            (vec3(0.0, 0.85, 0.0), vec3(1.75, 1.7, 1.75)),
            (vec3(0.0, 2.28, 0.0), vec3(1.2, 1.15, 1.2)),
            (vec3(1.55, 0.58, 0.1), vec3(1.2, 1.15, 1.2)),
        ],
        "chimney" => block(1.2, 3.8, 1.0),
        "farmhouse" => block(7.2, 2.7, 7.2),
        "hedgerow" => block(4.6, 1.7, 1.5),
        "hay_bale" => block(1.2, 1.25, 1.3),
        "fence" => block(4.0, 1.1, 0.25),
        "feed_trough" => block(2.4, 0.8, 1.1),
        "barrier_hazard" => block(2.5, 1.25, 1.1),
        "sandbag_stack" => block(1.9, 1.25, 0.45),
        "rock_large" => block(2.0, 1.6, 1.6),
        "barn" => block(7.0, 6.2, 4.9),
        "depot_shed" => block(6.0, 4.2, 4.1),
        "water_tower" => block(3.4, 10.0, 3.4),
        "silo" => block(3.9, 12.0, 3.9),
        "windmill" => block(4.5, 10.0, 4.5),
        "fuel_tank" => block(4.7, 4.5, 2.1),
        "tractor" => vec![(vec3(0.25, 1.3, 0.0), vec3(3.9, 2.6, 2.0))],
        "tree_large" => tree(1.2, 3.0, 1.7, 4.1, 2.0),
        "tree" => tree(0.6, 2.4, 1.2, 3.0, 2.2),
        "orchard_tree" => tree(0.5, 2.4, 1.2, 2.7, 2.4),
        "lamp" => block(0.5, 2.4, 0.5),
        other => panic!("no solids for {other}"),
    }
}

/// Whether a tank sees past a box of `model` that is `top` metres high: over a
/// low one, and between the legs of the water tower.
fn seen_past(model: &str, top: f32) -> bool {
    top < 1.5 || model == "water_tower"
}

fn turn(degrees: f32) -> UnitQuaternion<f32> {
    UnitQuaternion::from_euler_angles(0.0, degrees.to_radians(), 0.0)
}

/// Panics where something that stands on the map hangs over the water, or
/// blocks a lane, a zone or something else.
fn check(stands: &[(&str, Vec2, f32)], inland: &dyn Fn(Vec2) -> f32) {
    // Places all over each one's footprint.
    let spots: Vec<Vec<Vec2>> = stands
        .iter()
        .map(|&(model, p, yaw)| {
            let low = |(center, size): &(Vec3, Vec3)| center.y - size.y * 0.5 < 0.5;
            let boxes = solids(model).into_iter().filter(low);
            let grid = (0..=16).flat_map(|i| (0..=16).map(move |j| (i, j)));
            boxes
                .flat_map(|(center, size)| grid.clone().map(move |cell| (center, size, cell)))
                .map(|(center, size, (i, j))| {
                    let share = vec3(i as f32 / 16.0 - 0.5, 0.0, j as f32 / 16.0 - 0.5);
                    let off =
                        turn(yaw) * (vec3(center.x, 0.0, center.z) + share.component_mul(&size));
                    p + vec2(off.x, off.z)
                })
                .collect()
        })
        .collect();
    let mut wrong = Vec::new();
    for (i, &(model, p, _)) in stands.iter().enumerate() {
        let mut fault = |what: String| {
            let laid = unbend(p);
            let angle = laid.y.atan2(laid.x).to_degrees().rem_euclid(360.0);
            wrong.push(format!("{model} at {angle:.1}, {:.1}: {what}", laid.norm()));
        };
        let least =
            |of: &dyn Fn(Vec2) -> f32| spots[i].iter().map(|&at| of(at)).fold(f32::MAX, f32::min);
        let shore = least(inland);
        if shore < 0.6 {
            fault(format!("{shore:.1} m from the water"));
        }
        let lane = least(&off_lanes);
        if lane < 2.0 {
            fault(format!("{lane:.1} m from a lane's middle"));
        }
        for (angle, radius) in ZONES {
            let zone = least(&|at| (at - spot(angle, radius)).norm());
            if zone < 4.4 {
                fault(format!("{zone:.1} m from a zone's middle"));
            }
        }
        for (j, &(other, ..)) in stands.iter().enumerate().skip(i + 1) {
            let gap = least(&|spot| {
                let away = spots[j].iter().map(|&b| (spot - b).norm());
                away.fold(f32::MAX, f32::min)
            });
            // Side by side, or room for a tank between them.
            if gap < 0.03 || (0.75..2.6).contains(&gap) {
                fault(format!("{gap:.1} m from {other}"));
            }
        }
    }
    for (name, angle, radius) in BRIDGES {
        let (p, yaw) = over_water(angle, radius);
        let end = SPAN * 0.5 - 0.4;
        for (across, along) in [(-2.0, -end), (2.0, -end), (-2.0, end), (2.0, end)] {
            let off = turn(yaw) * vec3(across, 0.0, along);
            let shore = inland(p + vec2(off.x, off.z));
            if shore < 0.2 {
                wrong.push(format!("bridge {name}: an end {shore:.1} m from the water"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn main() {
    let mut author = Author::open(SCENE);
    let assets = author.assets.clone();
    let material =
        |name: &str| -> Uuid { asset_id(&assets, &format!("generated/materials/sunny/{name}")) };
    let arena = find(&author, "Arena");
    let base = author.scene.transform(arena).position;
    let shape = Shape;
    let land = shape.outlines();
    for outline in &land {
        let next = outline.iter().cycle().skip(1);
        let area: f32 = outline
            .iter()
            .zip(next)
            .map(|(a, b)| a.x * b.y - b.x * a.y)
            .sum();
        println!("An island of {:.0} m²", area.abs() * 0.5);
    }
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

    // Out: everything but the light, the ground, the farmhouse and the grass.
    let creek = author
        .scene
        .read_component::<ComponentWater, _, _>(find(&author, "Sea"), Clone::clone)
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
        .filter(|&object| {
            let name = author.scene.name(object);
            let house = FARMHOUSE_PARTS.iter().any(|part| part.0 == name);
            !house && name != "Arena Ground" && !name.starts_with("Arena Brush")
        })
        .collect();
    for object in roots.into_iter().chain(pieces) {
        author.scene.delete(object);
    }
    author.scene.flush_deletes();
    let post = find(&author, "Post Process");
    if !author.scene.has::<ComponentFogOfWar>(post) {
        author
            .scene
            .add_component(post, ComponentFogOfWar::default());
    }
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
    let ground = write_mesh(&author, "game/meshes/knockout_ground", &quads);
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
    for (name, angle, radius) in BRIDGES {
        let (p, yaw) = over_water(angle, radius);
        let (x, z) = (p.x, p.y);
        let bridge = author.instance(
            "generated/prefabs/sunny/bridge",
            &format!("Arena Prop Bridge {name}"),
            Some(arena),
            vec3(x, 0.0, z),
            yaw,
        );
        let mut place = author.scene.transform(bridge);
        place.scale.z = SPAN / BRIDGE_MODEL;
        author.scene.set_transform(bridge, &place.matrix());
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
            vec3(5.0, 0.4, SPAN),
        );
        for (i, across) in [-2.3, 2.3].into_iter().enumerate() {
            solid(
                format!("Arena Bridge Rail {name} {i}"),
                across,
                0.5,
                vec3(0.35, 1.1, SPAN),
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
    let height = texture("game/meshes/knockout_height", &|path| {
        height.save(path).unwrap()
    });
    let masks = ["a", "b"].map(|which| {
        let mask = &masks[usize::from(which == "b")];
        texture(
            &format!("game/materials/knockout_ground_mask_{which}"),
            &|path| mask.save(path).unwrap(),
        )
    });
    // The ground material keeps its look, over these masks.
    let name = "game/materials/knockout_ground";
    let path = assets.join(format!("{name}.cxmat"));
    let text = std::fs::read_to_string(&path).unwrap();
    let mut look: serde_json::Value = serde_json::from_str(&text).unwrap();
    for variable in look["variables"].as_array_mut().unwrap() {
        for (name, mask) in ["mask_a_texture", "mask_b_texture"].into_iter().zip(masks) {
            if variable["name"] == name {
                variable["value"] = serde_json::json!({"Texture2D": {"Asset": mask}});
            }
        }
    }
    std::fs::write(&path, serde_json::to_string_pretty(&look).unwrap()).unwrap();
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
    let mesh = write_mesh(&author, "game/meshes/knockout_bank", &quads);
    let bank = author.object("Coast bank", Some(arena), Vec3::zeros());
    author.scene.add_component(
        bank,
        ComponentMesh {
            mesh: AssetRef::from_id(mesh),
            material: AssetRef::from_id(asset_id(&assets, "game/materials/creek_bank")),
            cast_shadows: true,
        },
    );

    // What stands on the land: the model, where, and how far it is turned.
    let place = |&(model, angle, radius, turned): &(&'static str, f32, f32, f32)| {
        (
            model,
            spot(angle, radius),
            90.0 - outward(angle, radius) + turned,
        )
    };
    let mut stands: Vec<_> = PROPS.iter().chain(MIDDLE).map(place).collect();
    let windmill = bend(WINDMILL);
    stands.push(("windmill", windmill, 0.0));
    for x in [-3.3, 3.3] {
        stands.push(("hay_bale", windmill + vec2(x, 0.4), 0.0));
    }
    let (angle, radius) = PADDOCK;
    let facing = 90.0 - outward(angle, radius);
    for (model, side, out, turned) in PIECES {
        let off = turn(facing) * vec3(side, 0.0, out);
        let p = spot(angle, radius) + vec2(off.x, off.z);
        stands.push((model, p, facing + turned));
    }
    // Along the end of the first field.
    let field = bend(vec2(FIELDS[0].0, FIELDS[0].1));
    for x in [-0.55, 3.55] {
        stands.push(("fence", field + vec2(x, 6.2), 0.0));
    }
    let (angle, radius) = FARMHOUSE;
    let (to, facing) = (spot(angle, radius), 90.0 - outward(angle, radius));
    stands.push(("farmhouse", to, facing));
    // A lamp at each side of both ends of every bridge.
    for (_, angle, radius) in BRIDGES {
        let (p, yaw) = over_water(angle, radius);
        let end = SPAN * 0.5 + 0.7;
        for (across, along) in [(-3.2, -end), (3.2, -end), (-3.2, end), (3.2, end)] {
            let off = turn(yaw) * vec3(across, 0.0, along);
            stands.push(("lamp", p + vec2(off.x, off.z), yaw));
        }
    }
    check(&stands, &inland);
    // What is only drawn stands apart from the Arena, whose objects the minimap
    // goes through every frame.
    let looks = author.object("Map Looks", None, base);
    let river = spot(45.0, 35.0) - spot(195.0, 11.4);
    println!("The river is at {river:?} from zone B");
    println!("{} props", stands.len());
    for (i, &(model, p, yaw)) in stands.iter().enumerate() {
        let kind = match model {
            "wall_long" | "wall_short" => "Wall",
            "lamp" | "tree_large" | "tree" | "orchard_tree" | "chimney" => "Prop",
            _ => "Cover",
        };
        let name = format!("Arena {kind} {model} {i}");
        let place = Transform::from_components(vec3(p.x, 0.0, p.y), turn(yaw), Vec3::repeat(1.0));
        let [root, look] =
            [(arena, name.clone()), (looks, format!("{name} look"))].map(|(parent, name)| {
                let object = author.object(&name, Some(parent), vec3(p.x, 0.0, p.y));
                author.scene.set_transform(object, &place.matrix());
                object
            });
        let pieces: &[(&str, Vec3, f32)] = match model {
            "crate_pile" => &[
                ("crate_large", vec3(0.0, 0.0, 0.0), 0.0),
                ("crate_framed", vec3(0.0, 1.71, 0.0), 12.0),
                ("crate_framed", vec3(1.55, 0.0, 0.1), 6.0),
            ],
            // Already in the scene, and moved below.
            "farmhouse" => &[],
            _ => &[(model, vec3(0.0, 0.0, 0.0), 0.0)],
        };
        for (piece, at, turned) in pieces {
            let prefab = format!("generated/prefabs/sunny/{piece}");
            author.instance(
                &prefab,
                &format!("{name} {piece}"),
                Some(look),
                *at,
                *turned,
            );
        }
        for (part, (center, size)) in solids(model).into_iter().enumerate() {
            let solid = author.solid(root, &format!("{name} collision {part}"), center, size);
            if seen_past(model, center.y + size.y * 0.5) {
                author
                    .scene
                    .write_component::<ComponentCollider, _>(solid, |collider| {
                        collider.groups = LOW_COVER;
                    });
            }
        }
    }
    let house = Transform::from_components(vec3(to.x, 0.0, to.y), turn(facing), Vec3::repeat(1.0));
    for (part, (x, z), turned) in FARMHOUSE_PARTS {
        let part = find(&author, part);
        let place = Transform::from_components(vec3(x, 0.0, z), turn(turned), Vec3::repeat(1.0));
        author
            .scene
            .set_transform(part, &(house.matrix() * place.matrix()));
    }
    for (i, (angle, radius)) in STONES.into_iter().enumerate() {
        let p = spot(angle, radius);
        let model = if i % 3 == 0 {
            "rock_medium"
        } else {
            "rock_large"
        };
        author.instance(
            &format!("generated/prefabs/sunny/{model}"),
            &format!("Arena River Stone {i}"),
            Some(looks),
            vec3(p.x, -1.2, p.y),
            i as f32 * 67.0,
        );
    }
    // Tufts of grass on open ground, and reeds along the shores.
    let mut tufts = 0;
    for i in 0..4000 {
        let chance = |seed| hash(i, 7, seed);
        let p = vec2(chance(1) - 0.5, chance(2) - 0.5) * 164.0;
        let off = inland(p);
        let reeds = i % 3 == 0;
        let layers = paint(p, off.max(3.0));
        let bare: f32 = layers[DIRT..=MUD].iter().sum();
        let near = stands.iter().any(|(_, at, _)| (p - at).norm() < 2.4);
        let grows = if reeds {
            (0.7..1.0).contains(&off)
        } else {
            off > 3.0
        };
        if !grows || bare > 0.1 || near || tufts >= 90 {
            continue;
        }
        author.instance(
            "generated/prefabs/sunny/grass_tuft",
            &format!("Arena Grass {tufts}"),
            Some(looks),
            vec3(p.x, 0.0, p.y),
            chance(3) * 360.0,
        );
        tufts += 1;
    }
    for (name, angle, radius) in BRUSH {
        let patch = find(&author, &format!("Arena Brush {name}"));
        let p = spot(angle, radius);
        let place =
            Transform::from_components(vec3(p.x, 0.0, p.y), turn(90.0 - angle), Vec3::repeat(1.0));
        author.scene.set_transform(patch, &place.matrix());
    }

    let world = |p: Vec2| base + vec3(p.x, 0.0, p.y);
    for (i, (angle, radius)) in ZONES.into_iter().enumerate() {
        let zone = author.object(&format!("Zone {i}"), None, world(spot(angle, radius)));
        let mut capture = ComponentCaptureZone::default();
        capture.index = i as u32;
        author.scene.add_component(zone, capture);
    }
    for (name, gun, shots, angle, radius) in PICKUPS {
        let pickup = author.object(&format!("{name} Pickup"), None, world(spot(angle, radius)));
        let mut component = ComponentGunPickup::default();
        component.gun = gun;
        component.shots = shots;
        author.scene.add_component(pickup, component);
        let rail = gun == Gun::RailGun;
        let width = if rail { 0.28 } else { 0.6 };
        let paint = if rail { "pickup_blue" } else { "pickup_yellow" };
        let paint = asset_id(&assets, &format!("game/materials/{paint}"));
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
    for (team, side, paint) in [
        (1, 1.0, "game/materials/tanks/player_1"),
        (2, -1.0, "game/materials/tanks/player_2"),
    ] {
        let (spots, yaw) = START;
        for (i, (angle, radius)) in spots.into_iter().enumerate() {
            let p = polar(angle, radius);
            let p = bend(vec2(p.x * side, p.y));
            let yaw = yaw * side;
            let player = team == 1 && i == 0;
            let name = match (player, team) {
                (true, _) => "Player".to_string(),
                (_, 1) => format!("Blue {i}"),
                _ => format!("Red {}", i + 1),
            };
            let tank = author.instance(PLAYER_PREFAB, &name, None, world(p), yaw);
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
            let body = author.part(tank, "Tank");
            if !player {
                // So that "Tank" alone names the player's.
                author
                    .scene
                    .write_component::<ComponentID, _>(body, |id| id.name = format!("{name} Tank"));
            }
            // Touching the water is the end of a tank.
            author
                .scene
                .write_component::<ComponentKnockout, _>(body, |knockout| {
                    knockout.kill_height = WATER_Y;
                });
        }
    }
    author.save(SCENE, "arena/scene");
}
