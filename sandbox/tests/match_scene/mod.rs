//! A small match for tests of the game's own code, in place of a map from
//! the assets: flat ground, one platform with two ramps, the player's tank,
//! a sentry, two targets, the spawn points, the fog of war, and the menu,
//! lobby and match rules.

use calyx_engine::registries::Registries;
use calyx_engine::scene::Scene;

pub const MATCH_SCENE: &str = include_str!("match.cxscene");

/// The match before it starts, on its main menu. `registries` must have the
/// sandbox's assets and types.
pub fn match_scene(registries: &Registries) -> Scene {
    let data = serde_json::from_str(MATCH_SCENE).expect("the match scene parses");
    let (scene, dropped) = Scene::load(registries, data);
    assert!(dropped.is_empty(), "the match scene dropped {dropped:?}");
    scene
}
