use super::*;
use crate::arena::ComponentArena;
use crate::combat::{ComponentCombatStats, ComponentKillFeed};
use crate::game_state::ComponentGameState;
use crate::hud::ComponentTankHud;
use crate::sentry::ComponentSentry;
use crate::spawn::{ComponentRespawnState, ComponentSpawnPoint};
use crate::tank::ComponentTankController;
use crate::tank_camera::ComponentTankCamera;
use calyx_engine::component::ComponentTransform;

#[test]
fn plugin_main_exports_only_sandbox_reflection_types() {
    let mut registry = TypeRegistry {
        types: Default::default(),
        identities: Default::default(),
        plugin: Default::default(),
        post_process_passes: Vec::new(),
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
        .type_registration::<crate::poise::pickups::ComponentGunPickup>()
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
        registry.post_process_passes.len(),
        1,
        "plugin_main registers the fog of war pass"
    );
}
