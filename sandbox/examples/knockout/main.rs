//! PROTOTYPE (#610): authors `assets/game/scenes/knockout.cxscene`, the
//! knockout prototype's domination match. Run from the repository root:
//! `cargo run --release -p sandbox --example knockout`.
//!
//! The map is four islands of about one size, one in the middle and three round
//! it, with a river between them all. Each has a theme: the west team's is a
//! farm, the east team's a depot, the north one a barnyard and the middle one a
//! windmill in an orchard. The ground, its collider, the banks and the water all
//! come from the same outlines, and one water fills the sea and the river, so
//! nothing overlaps. It keeps the scene's sky, sun, post-processing and tall
//! grass, and makes everything else anew.
#![recursion_limit = "256"]

mod author;

use std::collections::HashMap;
use std::f32::consts::FRAC_PI_2;
use std::fmt::Write;
use std::sync::LazyLock;

use author::{asset_id, stable, write_meta, Author, PLAYER_PREFAB};
use calyx_authoring::{TYPE_MATERIAL, TYPE_MESH, TYPE_TEXTURE};
use calyx_engine::assets::AssetRef;
use calyx_engine::component::{
    ColliderShape, ComponentAudioListener, ComponentCollider, ComponentID, ComponentMesh,
    ComponentRigidBody, RigidBodyType,
};
use calyx_engine::math::{Color, Transform};
use calyx_engine::scene::{GameObject, GameObjectRef};
use calyx_engine::terrain::ComponentTerrain;
use calyx_engine::utils::Uuid;
use calyx_engine::water::{ComponentWater, WaterLand, WaterPath, WaterPoint};
use image::{ImageBuffer, Luma, Rgba};
use nalgebra::UnitQuaternion;
use nalgebra_glm::{vec2, vec3, Vec2, Vec3};
use sandbox::arena::ComponentArena;
use sandbox::collision::LOW_COVER;
use sandbox::combat_sounds::ComponentCombatSounds;
use sandbox::drive_surface::ComponentDriveSurface;
use sandbox::poise::breakable::ComponentBreakable;
use sandbox::poise::domination::{ComponentCaptureZone, ComponentDomination};
use sandbox::poise::guns::Gun;
use sandbox::poise::pickups::{ComponentPickup, ComponentPowerupModel, Gives};
use sandbox::poise::powerups::Powerup;
use sandbox::poise::{ComponentDummyDriver, ComponentKnockout};
use sandbox::spin::ComponentSpin;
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
/// Where the powerups lie, each about as far to drive for one team as for the
/// other.
const POWERUPS: [(&str, f32, f32); 2] = [
    ("Powerup North", 105.0, 21.0),
    ("Powerup South", 270.0, 53.0),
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
/// How long a bridge is, in metres.
const SPAN: f32 = 14.4;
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
    (DIRT, 222.0, 61.5, 3.2),
    (GRAVEL, 97.5, 61.0, 3.8),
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

/// What stands on the map: the model, its place, and how far it is turned from
/// facing the middle, in degrees. Things of one group touch, and everything else
/// leaves room for a tank.
const STANDS: &[(&str, f32, f32, f32)] = &[
    // The west island: the farm.
    ("water_tower", 183.15, 56.63, -2.5),
    ("farmhouse", 207.0, 60.5, 0.0),
    ("hay_cart", 199.0, 62.0, 0.0),
    ("hay_bale", 200.72, 62.4, 13.8),
    ("hay_bale", 200.6, 64.4, -6.6),
    ("chicken_coop", 222.0, 61.5, 180.0),
    ("feed_trough", 219.71, 62.0, -4.9),
    ("hand_cart", 224.1, 61.52, 12.3),
    ("tool_shed", 179.88, 62.97, 178.9),
    ("woodpile", 176.75, 61.98, -1.7),
    ("greenhouse", 194.0, 46.0, 0.0),
    ("well", 212.3, 60.5, 1.2),
    ("tractor", 188.47, 63.2, 25.5),
    ("hay_bale", 194.3, 57.8, 30.0),
    ("wall_long", 189.51, 42.16, -1.2),
    ("wall_long", 182.23, 44.46, -6.7),
    ("hedgerow", 242.0, 43.5, 0.0),
    ("rock_large", 252.0, 42.5, 20.0),
    ("wall_long", 254.0, 60.0, 0.0),
    ("tree_large", 230.0, 63.0, 30.0),
    ("tree_large", 262.5, 61.0, 0.0),
    ("tree_large", 159.5, 61.0, 70.0),
    ("hedgerow", 162.0, 44.0, 0.0),
    ("lamp", 246.0, 57.5, 0.0),
    ("lamp", 199.4, 56.0, 0.0),
    ("fence", 165.24, 61.3, 62.1),
    ("fence", 163.25, 57.56, 63.8),
    // The east island: the depot.
    ("fuel_tank", 348.7, 57.35, 3.4),
    ("depot_shed", 333.0, 60.5, 0.0),
    ("depot_shed", 319.0, 61.0, 0.0),
    ("chimney", 305.74, 61.96, 179.4),
    ("depot_crane", 319.86, 46.96, -4.7),
    ("shipping_container", 346.19, 46.16, 19.0),
    ("shipping_container", 343.16, 45.81, 13.5),
    ("drain_pipe", 324.34, 43.52, 11.4),
    ("drain_pipe", 321.11, 42.72, 9.6),
    ("crate_framed", 326.75, 44.6, 25.3),
    ("shipping_container", 306.86, 45.53, 69.2),
    ("tractor", 352.5, 62.0, -25.0),
    ("crate_large", 325.67, 54.44, -17.1),
    ("crate_framed", 323.96, 54.5, -4.3),
    ("crate_pile", 328.26, 54.71, 165.5),
    ("barrier_hazard", 350.63, 41.85, 2.7),
    ("barrier_hazard", 353.09, 44.89, 0.9),
    ("wall_long", 296.72, 42.95, -0.6),
    ("crate_pile", 288.0, 43.0, 30.0),
    ("wall_long", 286.0, 60.0, 0.0),
    ("crate_pile", 9.0, 61.0, -20.0),
    ("sandbag_stack", 3.0, 61.0, 0.0),
    ("tree_large", 277.99, 60.59, 0.3),
    ("tree_large", 20.5, 61.0, 70.0),
    ("hedgerow", 18.0, 44.0, 0.0),
    ("lamp", 294.0, 57.5, 0.0),
    ("lamp", 340.0, 56.5, 0.0),
    // The north island: the barnyard.
    ("barn", 109.34, 60.47, 160.5),
    ("silo", 97.5, 61.0, 0.0),
    ("hay_cart", 121.0, 57.0, 20.0),
    ("hay_bale", 123.09, 57.66, 22.1),
    ("hay_bale", 122.44, 59.29, 41.9),
    ("chicken_coop", 78.36, 52.53, -10.4),
    ("woodpile", 76.09, 54.15, 74.8),
    ("hand_cart", 80.23, 51.83, -19.2),
    ("well", 72.57, 51.97, -4.5),
    ("greenhouse", 56.78, 57.35, -0.7),
    ("wall_long", 103.0, 44.0, 0.0),
    ("wall_long", 72.33, 45.34, -5.2),
    ("tree_large", 124.43, 63.31, 0.0),
    ("tree_large", 49.0, 62.5, 0.0),
    ("crate_pile", 133.0, 61.0, 10.0),
    ("crate_pile", 43.79, 61.43, 170.8),
    ("tree", 81.0, 62.5, 0.0),
    ("lamp", 95.28, 55.06, 0.4),
    ("lamp", 85.0, 55.5, 0.0),
    ("fence", 68.55, 62.63, 2.9),
    ("fence", 66.01, 63.59, -1.0),
    ("fence", 63.59, 64.77, -4.4),
    ("fence", 70.13, 60.12, 97.2),
    ("fence", 62.19, 63.4, 84.4),
    ("feed_trough", 66.01, 60.1, 1.3),
    // The middle island.
    ("windmill", 16.26, 8.43, 114.9),
    ("hay_bale", 51.51, 5.2, -36.7),
    ("hay_bale", 11.15, 13.13, -74.7),
    ("lighthouse", 285.03, 25.63, -178.4),
    ("market_stall", 320.85, 14.86, -129.7),
    ("market_stall", 310.0, 11.34, -144.4),
    ("hand_cart", 326.44, 17.48, 67.5),
    ("market_stall", 191.51, 23.62, 173.8),
    ("crate_framed", 185.71, 25.07, -1.6),
    ("crate_framed", 198.81, 22.67, -9.3),
    ("hand_cart", 145.75, 10.73, 21.1),
    ("crate_framed", 140.09, 10.67, 19.4),
    ("orchard_tree", 159.4, 12.8, 0.0),
    ("orchard_tree", 142.43, 15.76, 41.2),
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
    ("rock_large", 300.92, 21.5, 6.6),
];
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
/// The folder of the props' prefabs.
const PROPS: &str = "game/prefabs/props";
/// The scene this writes, and starts from.
const SCENE: &str = "game/scenes/knockout";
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
/// big as it is drawn, so nothing passes through what it sees. Only the crane's arm
/// and the windmill's sails, over the tanks, stop nothing.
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
        "crate_large" => block(1.62, 1.57, 1.62),
        "crate_framed" => block(1.0, 0.96, 1.0),
        "crate_pile" => vec![
            (vec3(0.0, 0.79, 0.0), vec3(1.62, 1.57, 1.62)),
            (vec3(0.0, 2.06, 0.0), vec3(1.0, 0.96, 1.0)),
            (vec3(1.36, 0.48, 0.1), vec3(1.0, 0.96, 1.0)),
        ],
        "chimney" => block(4.0, 3.6, 3.8),
        "farmhouse" => vec![(vec3(-0.2, 2.9, 0.0), vec3(8.6, 5.8, 7.2))],
        "hedgerow" => block(4.5, 1.5, 1.56),
        "hay_bale" => block(1.22, 1.12, 1.18),
        "fence" => block(4.0, 1.1, 0.25),
        "feed_trough" => block(1.64, 0.9, 0.9),
        "barrier_hazard" => block(2.0, 0.82, 0.64),
        "sandbag_stack" => block(1.86, 0.85, 0.6),
        "rock_large" => block(2.1, 1.2, 1.5),
        "barn" => block(8.4, 8.2, 7.6),
        "depot_shed" => block(6.6, 4.2, 4.8),
        "water_tower" => block(4.2, 10.0, 4.2),
        "silo" => block(4.6, 11.0, 4.6),
        "windmill" => block(5.4, 12.0, 5.4),
        "lighthouse" => block(5.6, 16.0, 5.6),
        "fuel_tank" => block(4.3, 3.4, 2.8),
        "tractor" => block(3.6, 2.6, 2.0),
        "greenhouse" => block(3.3, 4.0, 3.3),
        "shipping_container" => block(2.5, 2.5, 5.1),
        "depot_crane" => vec![
            (vec3(0.0, 0.22, 0.0), vec3(2.6, 0.44, 2.6)),
            (vec3(0.0, 4.0, 0.0), vec3(1.0, 8.0, 1.0)),
        ],
        "hay_cart" => block(3.0, 3.1, 2.4),
        "chicken_coop" => vec![(vec3(0.0, 0.9, 0.38), vec3(1.5, 1.8, 2.1))],
        "woodpile" => block(2.5, 0.77, 2.1),
        "market_stall" => block(3.0, 2.7, 2.1),
        "hand_cart" => block(1.04, 1.2, 2.0),
        "well" => block(1.8, 2.3, 1.55),
        "tool_shed" => block(3.4, 4.0, 3.4),
        "drain_pipe" => block(1.7, 1.68, 2.4),
        "tree_large" => tree(1.3, 5.0, 2.7, 6.4, 5.0),
        "tree" => tree(0.6, 2.7, 1.5, 3.9, 2.7),
        "orchard_tree" => tree(0.5, 2.2, 1.2, 3.1, 2.2),
        "lamp" => block(0.5, 3.0, 0.5),
        other => panic!("no solids for {other}"),
    }
}

/// How much damage `model` takes before it breaks, and the colour of its dust.
/// `None` for what never does. A rifle round does 6, the rail gun 38 and a
/// rocket from 11 to 22.
fn breaks(model: &str) -> Option<(f32, Color)> {
    let wood = Color::from_rgb(150, 118, 82);
    let hay = Color::from_rgb(214, 184, 104);
    let leaves = Color::from_rgb(112, 152, 66);
    let stone = Color::from_rgb(178, 172, 158);
    let metal = Color::from_rgb(130, 134, 136);
    Some(match model {
        "fence" | "hand_cart" | "crate_framed" => (6.0, wood),
        "feed_trough" | "hay_bale" => (6.0, hay),
        "lamp" => (6.0, metal),
        "barrier_hazard" => (12.0, stone),
        "crate_large" | "chicken_coop" | "market_stall" | "woodpile" => (12.0, wood),
        "hay_cart" => (12.0, hay),
        "sandbag_stack" => (12.0, Color::from_rgb(190, 168, 126)),
        "tree" | "orchard_tree" | "hedgerow" => (12.0, leaves),
        "crate_pile" => (18.0, wood),
        "tree_large" => (18.0, leaves),
        "tool_shed" => (24.0, wood),
        "greenhouse" => (18.0, Color::from_rgb(214, 226, 226)),
        "well" | "drain_pipe" => (24.0, stone),
        "tractor" => (24.0, metal),
        "shipping_container" => (36.0, metal),
        _ => return None,
    })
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
    let apart = |i: usize, j: usize| -> f32 {
        if (stands[i].1 - stands[j].1).norm() > 20.0 {
            return f32::MAX;
        }
        let gaps = spots[i]
            .iter()
            .flat_map(|a| spots[j].iter().map(move |b| (a - b).norm()));
        gaps.fold(f32::MAX, f32::min)
    };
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
            let gap = apart(i, j);
            // Side by side, room for a tank between them, or something else
            // that fills the space.
            let filled = || (0..stands.len()).any(|k| apart(i, k) < 0.75 && apart(k, j) < 0.75);
            if gap < 0.03 || ((0.75..2.6).contains(&gap) && !filled()) {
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

    // Out: everything but the light, the ground and the grass.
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
            name != "Arena Ground" && !name.starts_with("Arena Brush")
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
        author.instance(
            &format!("{PROPS}/bridge"),
            &format!("Arena Prop Bridge {name}"),
            Some(arena),
            // The planks' tops just clear of the banks they rest on.
            vec3(x, -0.08, z),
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
            vec3(5.0, 0.4, SPAN),
        );
        for (i, across) in [-2.38, 2.38].into_iter().enumerate() {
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
            shadow_only: false,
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
    let mut stands: Vec<_> = STANDS.iter().map(place).collect();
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
            "lamp" | "tree_large" | "tree" | "orchard_tree" => "Prop",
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
                ("crate_framed", vec3(0.0, 1.58, 0.0), 12.0),
                ("crate_framed", vec3(1.36, 0.0, 0.1), 6.0),
            ],
            _ => &[(model, vec3(0.0, 0.0, 0.0), 0.0)],
        };
        if let Some((strength, dust)) = breaks(model) {
            let mut breakable = ComponentBreakable::default();
            breakable.strength = strength;
            breakable.look = GameObjectRef::new(author.scene.uuid(look));
            breakable.pieces =
                AssetRef::from_id(asset_id(&author.assets, &format!("{PROPS}/broken/{model}")));
            breakable.dust = dust;
            author.scene.add_component(root, breakable);
        }
        for (piece, at, turned) in pieces {
            let prefab = format!("{PROPS}/{piece}");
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
    for (i, (angle, radius)) in STONES.into_iter().enumerate() {
        let p = spot(angle, radius);
        let model = if i % 3 == 0 {
            "rock_medium"
        } else {
            "rock_large"
        };
        author.instance(
            &format!("{PROPS}/{model}"),
            &format!("Arena River Stone {i}"),
            Some(looks),
            vec3(p.x, -0.85, p.y),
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
        let mut component = ComponentPickup::default();
        component.gun = gun;
        component.shots = shots;
        author.scene.add_component(pickup, component);
        let rail = gun == Gun::RailGun;
        let width = if rail { 0.28 } else { 0.6 };
        let paint = if rail { "pickup_blue" } else { "pickup_yellow" };
        let paint = asset_id(&assets, &format!("game/materials/{paint}"));
        let steel = asset_id(&assets, "game/materials/metal_caps");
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
    for (name, angle, radius) in POWERUPS {
        let at = world(spot(angle, radius));
        // The pad stays while the powerup is gone.
        author.instance(
            &format!("{PROPS}/powerup_pad"),
            &format!("{name} Pad"),
            None,
            at,
            0.0,
        );
        let pickup = author.object(name, None, at);
        let mut component = ComponentPickup::default();
        component.gives = Gives::Powerup;
        component.random_powerup = true;
        component.respawn_time = 20.0;
        author.scene.add_component(pickup, component);
        for (powerup, model) in Powerup::ALL.into_iter().zip([
            "powerup_turbo",
            "powerup_heavy_hits",
            "powerup_rapid_fire",
            "powerup_repair",
        ]) {
            // It spins round its own Z axis, so that axis stands up.
            let spin = author.object(&format!("{powerup:?}"), Some(pickup), Vec3::zeros());
            let lift = vec3(0.0, 0.9, 0.0);
            let up = UnitQuaternion::from_euler_angles(-FRAC_PI_2, 0.0, 0.0);
            let place = Transform::from_components(lift, up, Vec3::repeat(1.0));
            author.scene.set_transform(spin, &place.matrix());
            let mut marker = ComponentPowerupModel::default();
            marker.powerup = powerup;
            author.scene.add_component(spin, marker);
            let mut turn = ComponentSpin::default();
            turn.speed = 90.0;
            author.scene.add_component(spin, turn);
            let model = author.instance(
                &format!("{PROPS}/{model}"),
                model,
                Some(spin),
                Vec3::zeros(),
                0.0,
            );
            let place = Transform::from_components(Vec3::zeros(), up.inverse(), Vec3::repeat(1.0));
            author.scene.set_transform(model, &place.matrix());
        }
    }
    let game = author.object("Domination", None, Vec3::zeros());
    author
        .scene
        .add_component(game, ComponentDomination::default());
    let sound = |name| AssetRef::from_id(asset_id(&assets, &format!("game/sounds/{name}")));
    let mut sounds = ComponentCombatSounds::default();
    sounds.rail_charge = sound("rail_gun_charge");
    sounds.rail_shot = sound("rail_gun_shot");
    sounds.rail_volume = 0.55;
    sounds.powerup_taken = sound("powerup_taken");
    author.scene.add_component(game, sounds);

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
            if player {
                // The player hears the match from the tank, not from the camera high above it.
                author
                    .scene
                    .add_component(body, ComponentAudioListener::default());
            } else {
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
