//! The options the lists of several pages show.

use calyx_engine::ui::UiColor;

use crate::combobox::Choice;

const fn material(
    group: &'static str,
    name: &'static str,
    hint: &'static str,
    [red, green, blue]: [u8; 3],
) -> Choice {
    Choice {
        name,
        group,
        hint,
        color: Some(UiColor::rgba(red, green, blue, 255)),
    }
}

pub const MATERIALS: [Choice; 10] = [
    Choice::new("None"),
    material("Tanks", "player_1", "tanks/sunny", [91, 157, 214]),
    material("Tanks", "player_2", "tanks/sunny", [217, 105, 79]),
    material("Tanks", "player_3", "tanks/sunny", [227, 184, 76]),
    material("Tanks", "player_4", "tanks/sunny", [127, 175, 98]),
    material("Tanks", "tracks_and_gun", "tanks/sunny", [74, 77, 71]),
    material("Tanks", "wheels", "tanks/sunny", [107, 110, 102]),
    material("Game", "tank_dark", "game/materials", [90, 94, 88]),
    material("Game", "tank_green", "game/materials", [110, 154, 85]),
    material("Game", "tank_light", "game/materials", [217, 210, 188]),
];

pub const COMPONENTS: [Choice; 13] = [
    Choice::under("Rendering", "Camera"),
    Choice::under("Rendering", "Mesh"),
    Choice::under("Rendering", "Point Light"),
    Choice::under("Rendering", "Spot Light"),
    Choice::under("Rendering", "Directional Light"),
    Choice::under("Rendering", "Particle System"),
    Choice::under("Physics", "Collider"),
    Choice::under("Network", "Network Animator"),
    Choice::under("Network", "Network Transform"),
    Choice::under("Game", "Projectile Target"),
    Choice::under("Game", "Sentry"),
    Choice::under("Game", "Spawn Point"),
    Choice::under("Game", "Track Marks"),
];

const fn inside(name: &'static str, hint: &'static str) -> Choice {
    Choice {
        hint,
        ..Choice::new(name)
    }
}

pub const OBJECTS: [Choice; 6] = [
    Choice::new("Tank"),
    inside("Hull", "Tank"),
    inside("Turret", "Tank"),
    inside("Barrel", "Tank / Turret"),
    Choice::new("Main Camera"),
    Choice::new("Match Rules"),
];
