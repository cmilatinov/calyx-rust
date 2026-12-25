use super::*;
use calyx_engine::scene::SceneHud;
use calyx_engine::ui::{UiFrame, UiInput, UiPoint, UiSize};
fn setup() -> (Scene, GameObject) {
    let mut scene = calyx_engine::test_support::test_scene();
    let tank = scene.create(None, None);
    scene.add_component(
        tank,
        ComponentTankController {
            ammo: 2,
            max_ammo: 6,
            reload_remaining: 0.8,
            ..Default::default()
        },
    );
    scene.add_component(
        tank,
        ComponentHealth {
            current_health: 42.0,
            max_health: 90.0,
            ..Default::default()
        },
    );
    scene.add_component(tank, ComponentTankHud::default());
    (scene, tank)
}

/// Every text of `commands` but the frame rate, which changes.
fn texts(commands: &[PaintCommand]) -> Vec<&str> {
    let text = commands.iter().filter_map(|command| match command {
        PaintCommand::Text(label) if !label.text.ends_with(" FPS") => Some(label.text.as_str()),
        _ => None,
    });
    text.collect()
}

fn commands(scene: &Scene, width: f32, height: f32) -> Vec<PaintCommand> {
    SceneHud::default()
        .frame(
            scene,
            UiRect::from_min_size(UiPoint::new(30.0, 50.0), UiSize::new(width, height)),
            UiInput::default(),
        )
        .unwrap()
        .paint_commands
}

#[test]
fn a_match_shows_its_time_and_both_scores_and_no_other_words() {
    let (scene, _) = setup();
    for (width, height) in [(1672.0, 941.0), (960.0, 540.0)] {
        let commands = commands(&scene, width, height);
        assert_eq!(texts(&commands), ["0", "5:00", "0"]);
    }
}

#[test]
fn a_card_over_a_tank_is_centred_and_clears_it() {
    let bounds = |left, right, top| ScreenBounds {
        left,
        right,
        top,
        bottom: top + 50.0,
    };
    let (x, y) = over(bounds(100.0, 180.0, 200.0), 1.0);
    assert_eq!(x, 140.0);
    assert!(y < 200.0);
    assert_eq!(over(bounds(100.0, 260.0, 200.0), 1.0), (180.0, y));
}

/// The outer frame of every health card in a HUD frame painted at `u`: an
/// ink fill directly followed by its paper.
fn health_cards(commands: &[PaintCommand], u: f32) -> Vec<UiRect> {
    let height = (HEALTH_CARD.1 + 2.0) * u;
    commands
        .windows(2)
        .filter_map(|window| match window {
            [PaintCommand::FillRect {
                rect, color: INK, ..
            }, PaintCommand::FillRect { color: PAPER, .. }]
                if (rect.height() - height).abs() < 1e-3 =>
            {
                Some(*rect)
            }
            _ => None,
        })
        .collect()
}

/// The ammo pips of a HUD frame painted at `u`, left to right, each with
/// whether its round is loaded.
fn ammo_pips(commands: &[PaintCommand], u: f32) -> Vec<(UiRect, bool)> {
    commands
        .iter()
        .filter_map(|command| match command {
            PaintCommand::FillRect { rect, color, .. }
                if (rect.height() - 8.0 * u).abs() < 1e-3
                    && [PAPER, GREY].contains(color)
                    // Not the back of a health bar, which is as high.
                    && (rect.width() - (HEALTH_CARD.0 - 6.0) * u).abs() > 1e-3 =>
            {
                Some((*rect, *color == PAPER))
            }
            _ => None,
        })
        .collect()
}

/// The ammo strip alone, under a card at a fixed place.
fn ammo_strip(loaded: u32, magazine: u32, reload: Option<f32>) -> Vec<PaintCommand> {
    let mut p = Painter::at(UiPoint::ZERO);
    ammo(&mut p, 200.0, 100.0, loaded, magazine, reload, 1.0);
    p.commands
}

#[test]
fn the_ammo_strip_has_a_pip_per_round_and_lights_the_loaded_ones() {
    for (loaded, magazine) in [(6, 6), (2, 6), (0, 6), (1, 1), (11, 12)] {
        let lit: Vec<_> = ammo_pips(&ammo_strip(loaded, magazine, None), 1.0)
            .into_iter()
            .map(|(_, lit)| lit)
            .collect();
        let expected: Vec<_> = (0..magazine).map(|round| round < loaded).collect();
        assert_eq!(lit, expected, "{loaded} of {magazine}");
    }
    assert!(ammo_strip(0, 0, None).is_empty(), "a tank with no cannon");
}

#[test]
fn the_ammo_strip_keeps_its_width_for_every_magazine() {
    let ends = |magazine| {
        let pips = ammo_pips(&ammo_strip(magazine, magazine, None), 1.0);
        (pips.len(), pips[0].0.min.x, pips[pips.len() - 1].0.max.x)
    };
    let (_, left, right) = ends(1);
    for magazine in [4, 8, 12, 60] {
        let (pips, first, last) = ends(magazine);
        assert!((first - left).abs() < 1e-3 && (last - right).abs() < 1e-3);
        assert!(pips <= 15, "{magazine} rounds have {pips} pips");
    }
    // One round of a large magazine still shows.
    assert!(ammo_pips(&ammo_strip(1, 60, None), 1.0)[0].1);
}

#[test]
fn a_reload_fills_the_ammo_strip() {
    let filled = |commands: &[PaintCommand]| {
        commands.iter().find_map(|command| match command {
            PaintCommand::FillRect {
                rect, color: AMBER, ..
            } => Some(rect.width()),
            _ => None,
        })
    };
    let mut tank = ComponentTankController {
        ammo: 0,
        max_ammo: 6,
        reload_duration: 2.0,
        ..Default::default()
    };
    for (remaining, progress) in [(2.0, 0.0), (1.5, 0.25), (0.5, 0.75)] {
        tank.reload_remaining = remaining;
        assert_eq!(tank.reload_progress(), Some(progress));
        let strip = ammo_strip(0, 6, tank.reload_progress());
        let whole = ammo_strip(0, 6, Some(1.0));
        let share = filled(&strip).unwrap() / filled(&whole).unwrap();
        assert!((share - progress).abs() < 1e-3);
    }
    tank.ammo = 2;
    assert_eq!(tank.reload_progress(), None);
    assert!(filled(&ammo_strip(2, 6, None)).is_none());
}

#[test]
fn turning_a_tank_in_place_keeps_its_bar_sizes_and_only_the_player_shows_ammo() {
    use calyx_engine::assets::{mesh::Mesh, AssetRef};
    use calyx_engine::component::{ComponentCamera, ComponentMesh};
    use calyx_engine::math::Transform;
    use nalgebra::UnitQuaternion;
    use nalgebra_glm::vec3;

    let assets = calyx_engine::test_support::test_registries_with_assets(Vec::new());
    let mut hull = Mesh::new();
    // A tank-shaped hull: longer than it is wide, so its projected width
    // changes as it turns.
    hull.vertices = vec![vec3(-1.1, 0.0, -1.7), vec3(1.1, 1.3, 1.7)];
    let hull = assets
        .assets()
        .create("hud-tank-hull".into(), hull)
        .unwrap();
    let mut scene = assets.scene();
    let tank = scene.create(None, None);
    scene.add_component(tank, ComponentTankController::default());
    scene.add_component(
        tank,
        ComponentHealth {
            current_health: 60.0,
            max_health: 100.0,
            ..Default::default()
        },
    );
    scene.add_component(tank, ComponentTankHud::default());
    scene.add_component(
        tank,
        ComponentMesh {
            mesh: AssetRef::from_id(hull.id()),
            ..Default::default()
        },
    );
    // Another tank in view, with ammo and a bar of its own.
    let other = scene.create(None, None);
    scene.add_component(other, ComponentTankController::default());
    scene.add_component(other, ComponentHealth::default());
    scene.add_component(
        other,
        ComponentCombatStats {
            team: 2,
            ..Default::default()
        },
    );
    scene.add_component(
        other,
        ComponentMesh {
            mesh: AssetRef::from_id(hull.id()),
            ..Default::default()
        },
    );
    scene.set_transform(other, &Transform::from_xyz(5.0, 0.0, 0.0).matrix());
    // The arena's chase camera, relative to the tank.
    let camera = scene.create(None, None);
    scene.add_component(
        camera,
        ComponentCamera {
            fov: 1.117,
            ..Default::default()
        },
    );
    scene.set_transform(
        camera,
        &Transform::from_components(
            vec3(0.0, 34.0, -13.7),
            UnitQuaternion::from_euler_angles(68.05f32.to_radians(), 0.0, 0.0),
            Vec3::repeat(1.0),
        )
        .matrix(),
    );
    let (width, height) = (1326.0, 746.0);
    let u = unit(width, height);
    let projection = Projection::scene(&scene, width, height).unwrap();
    let mut bounds = Vec::new();
    let mut frames = Vec::new();
    for degrees in [0.0f32, 40.0, 90.0, 135.0] {
        scene.set_transform(
            tank,
            &Transform::from_components(
                Vec3::zeros(),
                UnitQuaternion::from_euler_angles(0.0, degrees.to_radians(), 0.0),
                Vec3::repeat(1.0),
            )
            .matrix(),
        );
        let projected = projection.visual_bounds(&scene, tank).unwrap();
        bounds.push(projected.right - projected.left);
        let commands = commands(&scene, width, height);
        let cards = health_cards(&commands, u);
        assert_eq!(cards.len(), 2, "both tanks' cards are in view");
        let center = (projected.left + projected.right) * 0.5 + 30.0;
        let own = cards
            .iter()
            .find(|card| ((card.min.x + card.max.x) * 0.5 - center).abs() < 1e-2)
            .expect("the player's card is over its tank");
        let pips = ammo_pips(&commands, u);
        assert_eq!(pips.len(), 6, "only the player's six rounds");
        // Under the card.
        assert!(pips[0].0.min.x > own.min.x - 4.0 && pips[5].0.max.x < own.max.x + 4.0);
        assert!(pips[0].0.min.y > own.max.y);
        frames.push(*own);
    }
    // The projected bounds really do change as the tank turns ...
    let (narrow, wide) = bounds.iter().fold((f32::INFINITY, 0.0f32), |(lo, hi), w| {
        (lo.min(*w), hi.max(*w))
    });
    assert!(wide > narrow * 1.2, "bounds widths {bounds:?}");
    // ... but the card keeps one width and thickness.
    for frame in &frames {
        assert!(
            (frame.width() - frames[0].width()).abs() < 1e-3
                && (frame.height() - frames[0].height()).abs() < 1e-3,
            "{frames:?}"
        );
    }
}

#[test]
fn timer_uses_simulation_delta_resets_with_scene_and_reads_match_state() {
    let (scene, _) = setup();
    let mut hud = ComponentTankHud::default();
    hud.advance(1.2);
    assert_eq!(pieces::clock(hud.time(&scene)), "4:59");
    hud.advance(0.0);
    assert!((hud.time(&scene) - 298.8).abs() < 0.001);
    hud.advance(-1.0);
    hud.advance(f32::NAN);
    assert!((hud.time(&scene) - 298.8).abs() < 0.001);
    let restored: ComponentTankHud =
        serde_json::from_value(serde_json::to_value(&hud).unwrap()).unwrap();
    assert_eq!(restored.elapsed, 0.0);
    hud.timer_duration = 0.0;
    assert_eq!(pieces::clock(hud.time(&scene)), "0:01");
    let mut scene = scene;
    let state = scene.create(None, None);
    scene.add_component(
        state,
        ComponentGameState {
            match_time_remaining: 123.0,
            ..Default::default()
        },
    );
    assert_eq!(pieces::clock(hud.time(&scene)), "2:03");
    scene.write_component::<ComponentGameState, _>(state, |state| {
        state.match_duration = 0.0;
        state.phase_elapsed = 42.0;
    });
    assert_eq!(pieces::clock(hud.time(&scene)), "0:42");
}

#[test]
fn damage_tiers_are_removed_health_ratios() {
    assert_eq!(damage_tier(10.0, 100.0, 0.15, 0.5), DamageTier::Low);
    assert_eq!(damage_tier(35.0, 100.0, 0.15, 0.5), DamageTier::Normal);
    assert_eq!(damage_tier(60.0, 100.0, 0.15, 0.5), DamageTier::High);
}

#[test]
fn scoreboard_is_held_and_bounded_with_many_real_rows() {
    let (mut scene, tank) = setup();
    for i in 0..80 {
        let actor = scene.create(None, None);
        scene.add_component(actor, ComponentTankController::default());
        scene.add_component(
            actor,
            ComponentCombatStats {
                team: i % 2,
                ..Default::default()
            },
        );
    }
    assert!(!commands(&scene, 960.0, 540.0)
        .iter()
        .any(|c| matches!(c,PaintCommand::Text(label)if label.text=="Scoreboard")));
    scene.write_component::<ComponentTankHud, _>(tank, |hud| hud.scoreboard_open = true);
    let commands = commands(&scene, 960.0, 540.0);
    assert!(commands
        .iter()
        .any(|c| matches!(c,PaintCommand::Text(label)if label.text=="Scoreboard")));
    assert!(commands
        .iter()
        .any(|c| matches!(c,PaintCommand::Text(label)if label.text.starts_with("Page 1 of "))));
    for command in commands {
        if let PaintCommand::Text(label) = command {
            assert!(label.position.y <= 590.0, "text overflow {label:?}");
        }
    }
}

#[test]
fn a_finished_free_for_all_shows_one_ranked_list_and_the_result() {
    use crate::match_rules::{update_match_rules, ComponentMatchRules, MATCH_MODE_FREE_FOR_ALL};
    let (mut scene, tank) = setup();
    scene.add_component(
        tank,
        ComponentCombatStats {
            kills: 4,
            ..Default::default()
        },
    );
    // Every tank is unassigned, the same team, yet each plays for itself.
    for kills in 0..14 {
        let actor = scene.create(
            Some(ComponentID {
                name: format!("Bot {kills}"),
                ..Default::default()
            }),
            None,
        );
        scene.add_component(actor, ComponentTankController::default());
        scene.add_component(
            actor,
            ComponentCombatStats {
                kills: kills % 4,
                ..Default::default()
            },
        );
    }
    let rules = scene.create(None, None);
    scene.add_component(
        rules,
        ComponentMatchRules {
            mode: MATCH_MODE_FREE_FOR_ALL,
            time_limit: 60.0,
            ..Default::default()
        },
    );
    let playing = commands(&scene, 960.0, 540.0);
    assert!(playing
        .iter()
        .any(|c| matches!(c, PaintCommand::Text(label) if label.text == "1:00")));
    assert!(update_match_rules(&mut scene, rules, 60.0).is_some());

    // No key is held: the final scoreboard opens by itself.
    let commands = commands(&scene, 960.0, 540.0);
    let labels = commands
        .iter()
        .filter_map(|c| match c {
            PaintCommand::Text(label) => Some(label),
            _ => None,
        })
        .collect::<Vec<_>>();
    let text = labels.iter().map(|l| l.text.as_str()).collect::<Vec<_>>();
    for expected in ["Victory", "Time limit reached", "Page 1 of 2", "You"] {
        assert!(text.contains(&expected), "{expected} in {text:?}");
    }
    assert!(!text.contains(&"1:00"), "gameplay overlays hide");
    // One list ranks the twelve leaders.
    let bots = text.iter().filter(|text| text.starts_with("Bot "));
    assert_eq!(bots.count(), 11);
    for label in labels {
        assert!(label.position.y <= 590.0, "text overflow {label:?}");
    }
}

#[test]
fn scoreboard_blur_is_local_reused_and_removed_without_touching_world_effects() {
    let (mut scene, owner) = setup();
    let camera = scene.create(None, None);
    scene.add_component(camera, calyx_engine::component::ComponentCamera::default());
    let world = scene.create(None, None);
    scene.add_component(
        world,
        calyx_engine::component::ComponentGlobalPostProcessVolume::default(),
    );
    let authored = ComponentOutline {
        styles: vec![calyx_engine::component::OutlineStyle {
            opacity: 0.85,
            ..Default::default()
        }],
        ..Default::default()
    };
    scene.add_component(world, authored.clone());
    let mut settings;
    let before = scene.objects().count();
    let blur = update_scoreboard_blur(&mut scene, owner, true, Default::default());
    let object = blur.game_object(&scene).unwrap();
    assert_eq!(scene.parent(object), Some(owner));
    assert_eq!(scene.objects().count(), before + 1);
    assert_eq!(
        scene.read_component::<ComponentLocalPostProcessVolume, _, _>(object, |volume| volume
            .weight),
        Some(1.0)
    );
    settings = calyx_engine::component::PostProcessSettings::resolve(&scene, &Vec3::zeros());
    assert_eq!(
        settings.get::<ComponentOutline>().unwrap().styles[0].opacity,
        0.0
    );
    assert_eq!(
        settings.get::<ComponentDepthOfField>().unwrap().max_blur,
        30.0
    );
    let reused = update_scoreboard_blur(&mut scene, owner, true, blur);
    assert_eq!(reused.game_object(&scene), Some(object));
    update_scoreboard_blur(&mut scene, owner, false, blur);
    scene.flush_deletes();
    assert_eq!(scene.objects().count(), before);
    settings = calyx_engine::component::PostProcessSettings::resolve(&scene, &Vec3::zeros());
    assert_eq!(settings.get::<ComponentOutline>(), Some(&authored));
    assert!(settings.get::<ComponentDepthOfField>().is_none());
    let blur = update_scoreboard_blur(&mut scene, owner, true, Default::default());
    scene.delete(owner);
    scene.flush_deletes();
    assert!(blur.game_object(&scene).is_none());
}

#[test]
fn the_menus_sliders_set_the_volumes_and_the_next_start_has_them() {
    let file = player_volumes::tests::TestFile::new("menu-sliders");
    let project = Volumes {
        music: 0.4,
        ..Volumes::default()
    };
    let (mut scene, _) = setup();
    let state = scene.create(None, None);
    scene.add_component(state, ComponentGameState::default());
    let update = |scene: &mut Scene, volumes: &mut Volumes, frame: Option<&UiFrame>| {
        let tank = scene.objects_with::<ComponentTankHud>().next().unwrap();
        let mut hud = scene
            .read_component::<ComponentTankHud, _, _>(tank, Clone::clone)
            .unwrap();
        let moved = |slider: &str| frame.and_then(|frame| frame.slider(slider));
        hud.update_volumes(volumes, moved, Some(file.path()));
        let _ = scene.write_component::<ComponentTankHud, _>(tank, |shown| *shown = hud);
    };
    let mut volumes = project;
    update(&mut scene, &mut volumes, None);
    assert_eq!(volumes, project, "nothing is saved yet");

    let size = UiSize::new(1280.0, 720.0);
    let viewport = UiRect::from_min_size(UiPoint::ZERO, size);
    let mut host = SceneHud::default();
    let mut expected = project;
    for (slider, volume) in VolumeSlider::ALL.into_iter().zip([0.5, 0.0, 1.0, 0.5]) {
        let frame = host.frame(&scene, viewport, UiInput::default()).unwrap();
        let node = frame.layout.find(&slider.element_id().into()).unwrap();
        assert_eq!(node.style.text_color, INK);
        let rect = node.rect;
        for pressed in [false, true, false] {
            let x = rect.min.x + 1.0 + volume * (rect.width() - 2.0);
            let input = UiInput {
                pointer_position: Some(UiPoint::new(x, rect.min.y + rect.height() * 0.5)),
                pointer_down: pressed,
                ..Default::default()
            };
            let frame = host.frame(&scene, viewport, input).unwrap();
            update(&mut scene, &mut volumes, Some(&frame));
            let lit = &frame
                .layout
                .find(&slider.element_id().into())
                .unwrap()
                .style;
            assert_eq!(lit.text_color, BLUE, "{slider:?} under the pointer");
        }
        *slider.volume(&mut expected) = volume;
        assert_eq!(volumes, expected, "{slider:?}");
    }

    let (mut scene, _) = setup();
    let mut next = project;
    update(&mut scene, &mut next, None);
    assert_eq!(next, expected, "the next start");
}
