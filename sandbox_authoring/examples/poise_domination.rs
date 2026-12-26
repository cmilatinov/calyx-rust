//! PROTOTYPE (#610): authors `assets/game/scenes/poise_domination.cxscene`,
//! the knockout prototype's domination match. Run from the repository root:
//! `cargo run -p sandbox_authoring --example poise_domination`.
//!
//! A deck floating over water, open on every side, with three capture zones
//! and some cover. The player and two bots play against three bots. The deck
//! looks the same from both sides: everything is placed twice, turned half
//! round its middle.
#![recursion_limit = "256"]

mod poise_author;

use calyx_engine::utils::Uuid;
use nalgebra_glm::{vec3, Vec3};
use poise_author::{asset_id, slab_box, Author, PAVING_MATERIAL_PATH, PLAYER_PREFAB};
use sandbox::drive_surface::ComponentDriveSurface;
use sandbox::poise::domination::{ComponentCaptureZone, ComponentDomination};
use sandbox::poise::guns::Gun;
use sandbox::poise::pickups::ComponentGunPickup;
use sandbox::poise::ComponentDummyDriver;
use sandbox::tank_camera::ComponentTankCamera;

/// The deck's pieces, as (min x, max x, min z, max z).
const DECK: [(f32, f32, f32, f32); 3] = [
    (-25.0, 25.0, -11.0, 11.0),
    (-15.0, 15.0, 11.0, 19.0),
    (-15.0, 15.0, -19.0, -11.0),
];
const DECK_THICKNESS: f32 = 1.6;
/// The painted line along the edges, in metres.
const EDGE_WIDTH: f32 = 0.45;
/// How far below the deck the water lies, in metres.
const WATER_DEPTH: f32 = 22.0;
/// The zones' middles: B in the middle, A and C a metre from an edge.
const ZONES: [(f32, f32); 3] = [(-19.0, 3.0), (0.0, 0.0), (19.0, -3.0)];

fn main() {
    let mut author = Author::with_rig();
    let assets = author.assets.clone();
    let material = |name: &str| -> Uuid { asset_id(&assets, name) };
    let paving = material(PAVING_MATERIAL_PATH);
    let hull = material("generated/materials/sunny/metal");
    let line = material("generated/materials/sunny/hazard_yellow");
    let water = material("game/materials/tanks/sunny/player_1");

    let level = author.object("Deck", None, Vec3::zeros());
    for (i, rect) in DECK.into_iter().enumerate() {
        let (center, size) = slab_box(rect, 0.0, DECK_THICKNESS);
        let floor = author.solid(level, &format!("Floor {i}"), center, size);
        author.scene.add_component(floor, ComponentDriveSurface {});
        let (center, size) = slab_box(rect, 0.0, 0.3);
        author.slab(level, &format!("Paving {i}"), center, size, paving);
        let (center, size) = slab_box(rect, -0.3, DECK_THICKNESS - 0.3);
        author.slab(level, &format!("Underside {i}"), center, size, hull);
    }
    // The painted edge, all the way round.
    let w = EDGE_WIDTH;
    for (i, (x0, x1, z0, z1)) in [
        (-15.0, 15.0, 19.0 - w, 19.0),
        (15.0 - w, 15.0, 11.0, 19.0),
        (-15.0, -15.0 + w, 11.0, 19.0),
        (15.0 - w, 25.0, 11.0 - w, 11.0),
        (-25.0, -15.0 + w, 11.0 - w, 11.0),
        (25.0 - w, 25.0, -11.0, 11.0),
    ]
    .into_iter()
    .enumerate()
    {
        for (side, rect) in [(0, (x0, x1, z0, z1)), (1, (-x1, -x0, -z1, -z0))] {
            let (center, size) = slab_box(rect, 0.02, 0.1);
            author.slab(level, &format!("Edge {i} {side}"), center, size, line);
        }
    }
    let (center, size) = slab_box((-140.0, 140.0, -140.0, 140.0), -WATER_DEPTH, 1.0);
    author.slab(level, "Water", center, size, water);

    let cover = author.object("Cover", Some(level), Vec3::zeros());
    for (model, name, x, z, yaw) in [
        ("wall_long", "Wall", -8.5, 7.0, 0.0),
        ("wall_short", "Short Wall", -9.5, -5.0, 90.0),
        ("crate_large", "Crate", 3.0, 9.5, 12.0),
        ("crate_framed", "Small Crate", 4.6, 9.0, 40.0),
        ("sandbag_stack", "Sandbags", -5.5, -11.5, 20.0),
        ("barrier_hazard", "Barrier", -18.5, -5.5, 25.0),
    ] {
        for (side, x, z, yaw) in [("South", x, z, yaw), ("North", -x, -z, yaw + 180.0)] {
            author.prop(cover, model, &format!("{name} {side}"), x, z, yaw);
        }
    }

    for (i, (x, z)) in ZONES.into_iter().enumerate() {
        let zone = author.object(&format!("Zone {i}"), None, vec3(x, 0.0, z));
        let mut capture = ComponentCaptureZone::default();
        capture.index = i as u32;
        author.scene.add_component(zone, capture);
    }
    // A gun on either side of the middle, as far from both teams.
    let steel = material("generated/materials/sunny/metal_caps");
    let rail = material("generated/materials/sunny/pickup_blue");
    let rocket = material("generated/materials/sunny/pickup_yellow");
    for (name, gun, shots, x, barrel) in [
        ("Rail Gun", Gun::RailGun, 4, -11.5, rail),
        ("Rocket Launcher", Gun::RocketLauncher, 3, 11.5, rocket),
    ] {
        let pickup = author.object(&format!("{name} Pickup"), None, vec3(x, 0.0, 0.0));
        let mut component = ComponentGunPickup::default();
        component.gun = gun;
        component.shots = shots;
        author.scene.add_component(pickup, component);
        // A gun lying on a stand, thin for the rail and fat for the rocket.
        let width = if gun == Gun::RailGun { 0.28 } else { 0.6 };
        for (part, center, size, material) in [
            ("Stand", vec3(0.0, 0.2, 0.0), vec3(1.2, 0.4, 1.2), steel),
            (
                "Barrel",
                vec3(0.0, 0.8, 0.2),
                vec3(width, width, 2.2),
                barrel,
            ),
            ("Breech", vec3(0.0, 0.75, -0.6), vec3(0.7, 0.6, 0.7), steel),
        ] {
            author.slab(pickup, &format!("{name} {part}"), center, size, material);
        }
    }
    let game = author.object("Domination", None, Vec3::zeros());
    author
        .scene
        .add_component(game, ComponentDomination::default());

    // Blue in the south facing north, red the other way round.
    let blue = "game/materials/tanks/sunny/player_1";
    let red = "game/materials/tanks/sunny/player_2";
    let player = author.instance(PLAYER_PREFAB, "Player", None, vec3(0.0, 0.0, -15.5), 0.0);
    author.enlist(player, 1);
    // Edges matter here, so the camera sees further than in the arena.
    let camera = author.part(player, "Camera");
    author
        .scene
        .write_component::<ComponentTankCamera, _>(camera, |camera| {
            camera.zoom = 1.15;
            camera.max_zoom = 1.4;
        });
    for (name, team, x, gun) in [
        ("Blue 1", 1, -7.0, Gun::Rifle),
        ("Blue 2", 1, 7.0, Gun::MachineGun),
        ("Red 1", 2, -7.0, Gun::Rifle),
        ("Red 2", 2, 0.0, Gun::MachineGun),
        ("Red 3", 2, 7.0, Gun::Rifle),
    ] {
        let (z, yaw, paint) = if team == 1 {
            (-15.5, 0.0, blue)
        } else {
            (15.5, 180.0, red)
        };
        let tank = author.instance(PLAYER_PREFAB, name, None, vec3(x, 0.0, z), yaw);
        // No two bots move or aim alike.
        let mut driver = ComponentDummyDriver::default();
        driver.gun = gun;
        driver.boot_range = 5.0 + x.abs() * 0.2;
        driver.aim_error = 1.0 + 0.1 * x.abs();
        author.crew(tank, team, paint, driver);
    }
    author.save("game/scenes/poise_domination", "domination/scene");
}
