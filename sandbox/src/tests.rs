use super::*;
use crate::arena::ComponentArena;
use crate::combat::{ComponentCombatStats, ComponentKillFeed};
use crate::game_state::ComponentGameState;
use crate::hud::ComponentTankHud;
use crate::sentry::ComponentSentry;
use crate::spawn::{ComponentRespawnState, ComponentSpawnPoint};
use crate::tank::ComponentTankController;
use crate::tank_camera::ComponentTankCamera;
use calyx_engine::assets::audio_clip::AudioClip;
use calyx_engine::component::ComponentTransform;

#[test]
fn plugin_main_exports_only_sandbox_reflection_types() {
    let mut registry = TypeRegistry {
        types: Default::default(),
        identities: Default::default(),
        plugin: Default::default(),
        project_registrations: Vec::new(),
    };

    plugin_main(&mut registry);

    assert!(registry
        .type_registration::<ComponentTankController>()
        .is_some());
    assert!(registry.type_registration::<ComponentArena>().is_some());
    assert!(registry
        .type_registration::<crate::brush::ComponentBrush>()
        .is_some());
    assert!(registry
        .type_registration::<crate::brush::ComponentBrushReveal>()
        .is_some());
    assert!(registry.type_registration::<ComponentGameState>().is_some());
    assert!(registry
        .type_registration::<crate::match_rules::ComponentMatchRules>()
        .is_some());
    assert!(registry.type_registration::<ComponentTankHud>().is_some());
    assert!(registry.type_registration::<ComponentKillFeed>().is_some());
    assert!(registry
        .type_registration::<ComponentCombatStats>()
        .is_some());
    assert!(registry.type_registration::<ComponentSentry>().is_some());
    assert!(registry
        .type_registration::<ComponentSpawnPoint>()
        .is_some());
    assert!(registry
        .type_registration::<ComponentRespawnState>()
        .is_some());
    assert!(registry
        .type_registration::<ComponentTankCamera>()
        .is_some());
    assert!(registry
        .type_registration::<crate::track_marks::ComponentTrackMarks>()
        .is_some());
    assert!(registry
        .type_registration::<crate::poise::ComponentKnockout>()
        .is_some());
    assert!(registry
        .type_registration::<crate::poise::ComponentDummyDriver>()
        .is_some());
    assert!(registry
        .type_registration::<crate::poise::ComponentFlash>()
        .is_some());
    assert!(registry
        .type_registration::<crate::poise::abilities::ComponentTankAbilities>()
        .is_some());
    assert!(registry
        .type_registration::<crate::poise::guns::ComponentTankGuns>()
        .is_some());
    assert!(registry
        .type_registration::<crate::poise::guns::ComponentGunRound>()
        .is_some());
    assert!(registry
        .type_registration::<crate::poise::pickups::ComponentPickup>()
        .is_some());
    assert!(registry
        .type_registration::<crate::poise::pickups::ComponentPowerupModel>()
        .is_some());
    assert!(registry
        .type_registration::<crate::poise::powerups::ComponentTankPowerups>()
        .is_some());
    assert!(registry
        .type_registration::<crate::poise::well::ComponentGravityWell>()
        .is_some());
    assert!(registry
        .type_registration::<crate::poise::domination::ComponentCaptureZone>()
        .is_some());
    assert!(registry
        .type_registration::<crate::poise::domination::ComponentDomination>()
        .is_some());
    assert!(registry
        .type_registration::<crate::poise::hud::ComponentPoiseHud>()
        .is_some());
    assert!(registry.type_registration::<ComponentTransform>().is_none());
    assert_eq!(
        registry.post_process_passes().len(),
        1,
        "plugin_main registers the fog of war pass"
    );
}

/// Every sound of the game loads, and the loops are as long as they were made:
/// a compressed file with silence at its ends would not loop without a gap.
#[test]
fn the_games_sounds_load() {
    let copy = calyx_engine::test_support::TestAssets::game();
    let assets = copy.registries();
    let sounds = copy.sandbox_root().join("game/sounds");
    let load = |file: &str| {
        let clip = assets
            .assets()
            .load_by_path::<AudioClip>(&sounds.join(file));
        clip.unwrap_or_else(|error| panic!("{file}: {error}"))
    };
    for file in [
        "cannon_fire.wav",
        "reload.wav",
        "hit_tank.wav",
        "hit_cover.wav",
        "tank_destroyed_1.wav",
        "tank_destroyed_2.wav",
        "tank_destroyed_3.wav",
        "ui_click.wav",
        "match_start.wav",
        "match_end.wav",
    ] {
        assert!(!load(file).read().duration().is_zero(), "{file}");
    }
    for (file, frames, rate) in [
        ("engine_idle.wav", 288_000, 48_000),
        ("engine_moving.wav", 288_000, 48_000),
        ("music_menu.ogg", 2_468_571, 48_000),
        ("music_match.ogg", 2_925_714, 48_000),
    ] {
        let clip = load(file);
        let seconds = clip.read().duration().as_secs_f64();
        assert_eq!((seconds * f64::from(rate)).round() as u32, frames, "{file}");
    }
}
