//! PROTOTYPE (#610): authors the poise prototype's player prefab and test
//! scene. Run from the repository root:
//! `cargo run -p sandbox_authoring --example poise_poc`.
//!
//! - `assets/game/prefabs/poise_player.cxprefab`: the tank prefab's tank,
//!   camera rig and crosshair, re-rooted so the tank itself is unscaled (its
//!   model sits under a scaled `Model` child) and its colliders are in metres,
//!   with a kinematic rigid body that turns dynamic on a knockdown, a
//!   knockout meter in place of health, the abilities, and the prototype HUD.
//! - `assets/game/scenes/poise_poc.cxscene`: flat ground walled in, a few
//!   walls and obstacles, the player and an enemy bot, both linked instances
//!   of that prefab, lit like the arena. Tanks are knocked out in two places
//!   only: a water channel by the north wall, and an open cliff edge in the
//!   middle of the east side, where the wall stops and the ground ends. It
//!   plays straight away, with no menu.
#![recursion_limit = "256"]

mod poise_author;

use calyx_engine::scene::GameObject;
use nalgebra_glm::{vec3, Vec3};
use poise_author::{asset_id, slab_box, Author, PAVING_MATERIAL_PATH, PLAYER_PREFAB};
use sandbox::drive_surface::ComponentDriveSurface;
use sandbox::poise::{ComponentDummyDriver, ComponentKnockoutZone};

/// `generated/materials/sunny/ground`, Sunny Battlefield's grass.
const GROUND_MATERIAL: &str = "3a0456d8-d892-5462-b382-823fda3f541d";
/// Half the walled play area's side, in metres.
const HALF: f32 = 24.0;
/// The border's solid rises far above its wall, so a thrown tank never
/// leaves the area.
const BORDER_HEIGHT: f32 = 12.0;
const WALL_THICKNESS: f32 = 1.2;

/// The water: the sky blue of `game/materials/tanks/sunny/player_1`, matte,
/// where the pickups' blue glows. The channel's banks: Sunny Battlefield's
/// `ground_dirt`. The canyon floor far below the cliff: `hazard_black`, dark
/// so the drop reads.
const WATER_MATERIAL: &str = "35e0c5c9-c703-563c-9a17-c6ad1b0e9482";
const BANK_MATERIAL: &str = "2828d45b-5505-5a37-85e3-e4c61f4bdb2c";
const CANYON_MATERIAL: &str = "38294ccb-6ce1-55d1-a7cd-758e8daccc2f";
/// The water channel along the north wall, as (min x, max x, min z, max z):
/// it runs up to the wall's face, so a tank thrown over it hits the wall and
/// drops in.
const CHANNEL: (f32, f32, f32, f32) = (-16.0, 6.0, 16.0, HALF - WALL_THICKNESS * 0.5);
/// The stretch of the east side, in z, with no wall and no ground beyond.
const CLIFF: (f32, f32) = (-8.0, 8.0);
/// The east edge of the ground, at the outer face of the east wall.
const EAST_EDGE: f32 = HALF + WALL_THICKNESS * 0.5;

/// The rectangle `(x0, x1, z0, z1)` without the hole `(hx0, hx1, hz0, hz1)`
/// inside it, as up to four rectangles.
fn without_hole(
    (x0, x1, z0, z1): (f32, f32, f32, f32),
    (hx0, hx1, hz0, hz1): (f32, f32, f32, f32),
) -> Vec<(f32, f32, f32, f32)> {
    [
        (x0, x1, z0, hz0),
        (x0, x1, hz1, z1),
        (x0, hx0, hz0, hz1),
        (hx1, x1, hz0, hz1),
    ]
    .into_iter()
    .filter(|&(a, b, c, d)| b > a && d > c)
    .collect()
}

/// One side of the border: kit walls along it and tall solids, except
/// across `gap` (from, to along the side), which is left open.
fn border_side(
    author: &mut Author,
    parent: GameObject,
    side: &str,
    center: Vec3,
    along_x: bool,
    gap: Option<(f32, f32)>,
) {
    let length = HALF * 2.0;
    let count = (length / 4.0) as i32;
    let open = |offset: f32| gap.is_some_and(|(from, to)| offset > from && offset < to);
    for i in 0..count {
        let offset = -HALF + 2.0 + i as f32 * 4.0;
        if open(offset) {
            continue;
        }
        let (x, z, yaw) = if along_x {
            (offset, center.z, 0.0)
        } else {
            (center.x, offset, 90.0)
        };
        author.instance(
            "generated/prefabs/sunny/wall_long",
            &format!("Border {side} {i}"),
            Some(parent),
            vec3(x, 0.0, z),
            yaw,
        );
    }
    let ends = -HALF - WALL_THICKNESS * 0.5;
    let runs = match gap {
        Some((from, to)) => vec![(ends, from), (to, -ends)],
        None => vec![(ends, -ends)],
    };
    for (i, (from, to)) in runs.into_iter().enumerate() {
        let middle = (from + to) * 0.5;
        let (position, size) = if along_x {
            (
                vec3(middle, BORDER_HEIGHT * 0.5, center.z),
                vec3(to - from, BORDER_HEIGHT, WALL_THICKNESS),
            )
        } else {
            (
                vec3(center.x, BORDER_HEIGHT * 0.5, middle),
                vec3(WALL_THICKNESS, BORDER_HEIGHT, to - from),
            )
        };
        author.solid(parent, &format!("Border {side} solid {i}"), position, size);
    }
}

fn main() {
    let mut author = Author::with_rig();
    let assets = author.assets.clone();
    // Flat ground ending at the east wall, a paved square in the middle, and
    // the floor tanks drive on, with the water channel cut out of both.
    let level = author.object("Test Ground", None, Vec3::zeros());
    let paving = asset_id(&assets, PAVING_MATERIAL_PATH);
    let ground_area = (-60.0, EAST_EDGE, -60.0, 60.0);
    for (i, rect) in without_hole(ground_area, CHANNEL).into_iter().enumerate() {
        let (center, size) = slab_box(rect, 0.0, 1.0);
        author.slab(
            level,
            &format!("Ground {i}"),
            center,
            size,
            GROUND_MATERIAL.parse().unwrap(),
        );
    }
    author.slab(
        level,
        "Ground Square",
        vec3(0.0, -0.49, 0.0),
        vec3(16.0, 1.0, 16.0),
        paving,
    );
    let floor_area = (-HALF - 2.0, EAST_EDGE, -HALF - 2.0, HALF + 2.0);
    for (i, rect) in without_hole(floor_area, CHANNEL).into_iter().enumerate() {
        let (center, size) = slab_box(rect, 0.0, 1.0);
        let floor = author.solid(level, &format!("Floor {i}"), center, size);
        author.scene.add_component(floor, ComponentDriveSurface {});
    }

    // The water channel: a tank that falls in is knocked out.
    let (cx0, cx1, cz0, cz1) = CHANNEL;
    let water = author.object("Water Channel", Some(level), Vec3::zeros());
    let (center, size) = slab_box(CHANNEL, -0.8, 0.2);
    author.slab(
        water,
        "Water",
        center,
        size,
        WATER_MATERIAL.parse().unwrap(),
    );
    for (i, rect) in [
        (cx0, cx0 + 0.05, cz0, cz1),
        (cx1 - 0.05, cx1, cz0, cz1),
        (cx0, cx1, cz0, cz0 + 0.05),
        (cx0, cx1, cz1 - 0.05, cz1),
    ]
    .into_iter()
    .enumerate()
    {
        let (center, size) = slab_box(rect, 0.0, 0.8);
        author.slab(
            water,
            &format!("Bank {i}"),
            center,
            size,
            BANK_MATERIAL.parse().unwrap(),
        );
    }
    let zone = author.object(
        "Water Knockout Zone",
        Some(water),
        vec3((cx0 + cx1) * 0.5, -2.6, (cz0 + cz1) * 0.5),
    );
    author.scene.add_component(
        zone,
        ComponentKnockoutZone {
            half_extents: vec3((cx1 - cx0) * 0.5, 2.4, (cz1 - cz0) * 0.5),
        },
    );

    // The canyon far below the cliff: a tank falling past the kill height
    // is knocked out long before it lands.
    let (center, size) = slab_box((EAST_EDGE, 90.0, -60.0, 60.0), -16.0, 1.0);
    author.slab(
        level,
        "Canyon Floor",
        center,
        size,
        CANYON_MATERIAL.parse().unwrap(),
    );

    // The border, walled in on every side but the cliff.
    let border = author.object("Border", Some(level), Vec3::zeros());
    border_side(
        &mut author,
        border,
        "North",
        vec3(0.0, 0.0, HALF),
        true,
        None,
    );
    border_side(
        &mut author,
        border,
        "South",
        vec3(0.0, 0.0, -HALF),
        true,
        None,
    );
    border_side(
        &mut author,
        border,
        "East",
        vec3(HALF, 0.0, 0.0),
        false,
        Some(CLIFF),
    );
    border_side(
        &mut author,
        border,
        "West",
        vec3(-HALF, 0.0, 0.0),
        false,
        None,
    );

    // A few walls and obstacles to throw tanks into.
    let cover = author.object("Obstacles", Some(level), Vec3::zeros());
    for (model, name, x, z, yaw) in [
        ("wall_long", "Wall West A", -14.0, 6.0, 0.0),
        ("wall_long", "Wall West B", -10.0, 6.0, 0.0),
        ("wall_long", "Wall East A", 8.0, -16.0, 0.0),
        ("wall_long", "Wall East B", 12.0, -16.0, 0.0),
        ("wall_long", "Wall West C", -20.0, -4.0, 90.0),
        ("crate_large", "Crates A", -15.0, -12.0, 10.0),
        ("crate_framed", "Crates B", -13.2, -12.6, 35.0),
        ("crate_large", "Crates C", 15.0, 14.0, -15.0),
        ("sandbag_stack", "Sandbags A", -4.0, -15.0, 0.0),
        ("sandbag_stack", "Sandbags B", 16.0, -10.0, 90.0),
        ("barrier_hazard", "Barrier A", -19.0, 12.0, 45.0),
        ("barrier_hazard", "Barrier B", 6.0, -17.0, 0.0),
    ] {
        author.prop(cover, model, name, x, z, yaw);
    }

    // The player, facing north, and the enemy bot ahead of it.
    let player = author.instance(PLAYER_PREFAB, "Player", None, vec3(0.0, 0.0, -10.0), 0.0);
    author.enlist(player, 1);
    let enemy = author.instance(PLAYER_PREFAB, "Enemy", None, vec3(0.0, 0.0, 4.0), 180.0);
    author.crew(
        enemy,
        2,
        "game/materials/tanks/sunny/player_2",
        ComponentDummyDriver::default(),
    );
    author.save("game/scenes/poise_poc", "scene");
}
