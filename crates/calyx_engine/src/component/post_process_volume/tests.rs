//! Global volume selection and settings resolution.

use super::*;
use crate::component::{
    ComponentAntiAliasing, ComponentBloom, ComponentGlobalPostProcessVolume, ComponentTonemap,
    ComponentVignette, TonemappingPreset,
};
use crate::test_support::{spawn_volumes, test_registries, volume};
use nalgebra_glm::Vec3;

/// [`select_volume`] over `(enabled, priority)` pairs, picking an index.
fn select(volumes: &[(bool, i32)]) -> VolumeSelection<usize> {
    select_volume(
        volumes
            .iter()
            .enumerate()
            .map(|(index, (enabled, priority))| (*enabled, *priority, index)),
    )
}

#[test]
fn the_enabled_volume_with_the_highest_priority_is_selected() {
    let selection = select(&[(true, 1), (false, 9), (true, 3), (true, 2)]);
    assert_eq!(selection.selected, Some(2));
    assert_eq!(selection.tie, None);
}

#[test]
fn a_priority_tie_selects_the_first_found_and_reports_it() {
    let selection = select(&[(true, 2), (true, 2), (true, 0)]);
    assert_eq!(selection.selected, Some(0));
    assert_eq!(selection.tie, Some(2));

    // A higher priority after a tie wins outright.
    let selection = select(&[(true, 2), (true, 2), (true, 5)]);
    assert_eq!(selection.selected, Some(2));
    assert_eq!(selection.tie, None);
}

#[test]
fn no_enabled_volume_selects_nothing_and_the_defaults_tone_map_alone() {
    assert_eq!(select(&[]).selected, None);
    let selection = select(&[(false, 5)]);
    assert_eq!(selection.selected, None);
    assert_eq!(selection.tie, None);

    let defaults = PostProcessSettings::default();
    assert_eq!(
        defaults
            .get::<ComponentTonemap>()
            .copied()
            .unwrap_or_default()
            .preset,
        TonemappingPreset::Aces
    );
    assert_eq!(
        defaults
            .get::<ComponentTonemap>()
            .copied()
            .unwrap_or_default()
            .exposure_ev,
        0.0
    );
    assert_eq!(
        defaults,
        PostProcessSettings::default().with(ComponentTonemap::default()),
        "every effect but tone mapping is off"
    );
}

#[test]
fn a_volume_without_effect_components_resolves_to_tone_mapping_alone() {
    let registries = test_registries();
    let mut scene = registries.scene();
    let game_object = scene.create(None, None);
    scene.add_component(game_object, ComponentGlobalPostProcessVolume::default());
    assert_eq!(
        PostProcessSettings::selected_volume(&scene),
        Some(game_object)
    );
    assert_eq!(
        PostProcessSettings::resolve(&scene, &Vec3::zeros()),
        PostProcessSettings::default()
    );
}

#[test]
fn effects_are_gathered_from_the_selected_volumes_game_object_only() {
    let registries = test_registries();
    let mut scene = registries.scene();
    let objects = spawn_volumes(&mut scene, &[volume(true, 1, 1.0), volume(true, 4, -1.0)]);
    let (low, high) = (objects[0], objects[1]);
    let bloom = ComponentBloom {
        intensity: 0.3,
        ..Default::default()
    };
    scene.add_component(low, bloom);
    scene.add_component(high, ComponentAntiAliasing::default());
    // An effect on an object without a volume is never gathered.
    let stray = scene.create(None, None);
    scene.add_component(stray, ComponentVignette::default());

    let settings = PostProcessSettings::resolve(&scene, &Vec3::zeros());
    assert_eq!(
        settings
            .get::<ComponentTonemap>()
            .copied()
            .unwrap_or_default()
            .exposure_ev,
        -1.0
    );
    assert_eq!(
        settings.get::<ComponentAntiAliasing>().copied(),
        Some(ComponentAntiAliasing::default())
    );
    assert_eq!(
        settings.get::<ComponentBloom>().copied(),
        None,
        "the lower volume's bloom is not used"
    );
    assert_eq!(settings.get::<ComponentVignette>().copied(), None);

    // Disabling the winning volume hands the frame to the other one.
    scene.set_component_enabled::<ComponentGlobalPostProcessVolume>(high, false);
    let settings = PostProcessSettings::resolve(&scene, &Vec3::zeros());
    assert_eq!(
        settings
            .get::<ComponentTonemap>()
            .copied()
            .unwrap_or_default()
            .exposure_ev,
        1.0
    );
    assert_eq!(settings.get::<ComponentBloom>().copied(), Some(bloom));
    assert_eq!(settings.get::<ComponentAntiAliasing>().copied(), None);
}

#[test]
fn a_disabled_tone_mapping_component_falls_back_to_the_defaults() {
    let registries = test_registries();
    let mut scene = registries.scene();
    let game_object = spawn_volumes(&mut scene, &[volume(true, 0, 2.0)])[0];
    assert_eq!(
        PostProcessSettings::resolve(&scene, &Vec3::zeros())
            .get::<ComponentTonemap>()
            .copied()
            .unwrap_or_default()
            .exposure_ev,
        2.0
    );
    assert!(scene.set_component_enabled::<ComponentTonemap>(game_object, false));
    assert_eq!(
        PostProcessSettings::resolve(&scene, &Vec3::zeros())
            .get::<ComponentTonemap>()
            .copied()
            .unwrap_or_default(),
        ComponentTonemap::default()
    );
}

mod local_volume;
