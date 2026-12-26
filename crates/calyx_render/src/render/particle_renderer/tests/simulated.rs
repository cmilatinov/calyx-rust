//! What a view draws of the particles a [`ParticleSimulation`] simulates.

use super::*;
use crate::component::{EmitterState, Particle, ParticleRng, SimulationSpace};
use crate::math::{CurveInterpolation, CurveKey};
use crate::test_support::HeadlessSceneRunner;

/// CPU reference of one simulation step for one system: the update kernel
/// over the slots, then the ledger's step, then the scatter of its spawns.
fn reference_step(
    emitter: &mut EmitterState,
    particles: &mut [Particle],
    system: &ComponentParticleSystem,
    delta_time: f32,
    transform: &Transform,
) {
    if delta_time > 0.0 {
        for particle in particles.iter_mut().filter(|particle| particle.is_alive()) {
            particle.age += delta_time;
            for axis in 0..3 {
                particle.velocity[axis] += particle.acceleration[axis] * delta_time;
                particle.position[axis] += particle.velocity[axis] * delta_time;
            }
        }
    }
    emitter.step(system, delta_time, transform);
    for spawn in emitter.spawns() {
        particles[spawn.slot as usize] = spawn.particle;
    }
    emitter.finish_frame();
}

/// CPU reference of the evaluate kernel: each slot's instance, or `None` for a dead slot.
fn reference_instances(
    particles: &[Particle],
    system: &ComponentParticleSystem,
    transform: &Transform,
) -> Vec<Option<ParticleRenderInstance>> {
    let space = SimulationSpace {
        emitter: transform,
        local: system.local_space,
    };
    let instance = |particle: &Particle| {
        let t = particle.normalized_age();
        let position = space.to_world(Vec3::from(particle.position));
        ParticleRenderInstance {
            position_size: [
                position.x,
                position.y,
                position.z,
                system.size.evaluate(particle, t),
            ],
            color: system.color.evaluate(t),
            direction_min_size: [0.0, 0.0, 0.0, system.rendering.min_screen_size],
        }
    };
    particles
        .iter()
        .map(|particle| particle.is_alive().then(|| instance(particle)))
        .collect()
}

/// How far `instance` is from `camera`, squared.
fn distance(instance: &ParticleRenderInstance, camera: Vec3) -> f32 {
    let position = Vec3::from_row_slice(&instance.position_size[..3]);
    (position - camera).norm_squared()
}

fn is_close(a: &ParticleRenderInstance, b: &ParticleRenderInstance) -> bool {
    (0..4).all(|i| (a.position_size[i] - b.position_size[i]).abs() <= 1e-3)
        && (0..4).all(|i| (a.color[i] - b.color[i]).abs() <= 1e-4)
        && (0..4).all(|i| (a.direction_min_size[i] - b.direction_min_size[i]).abs() <= 1e-4)
}

/// Matches each GPU instance to a reference instance near the same sorted
/// position, so particles at nearly equal distances may swap, and checks
/// that the GPU order is back to front.
fn assert_instances_match(
    label: &str,
    actual: &[ParticleRenderInstance],
    expected: &[ParticleRenderInstance],
    camera: Vec3,
) {
    assert_eq!(actual.len(), expected.len(), "{label}: instance count");
    let mut matched = vec![false; expected.len()];
    for (index, instance) in actual.iter().enumerate() {
        let window = index.saturating_sub(8)..(index + 9).min(expected.len());
        let found = window
            .clone()
            .find(|&candidate| !matched[candidate] && is_close(instance, &expected[candidate]));
        let Some(candidate) = found else {
            panic!(
                "{label}: GPU instance {index} {instance:?} matches no reference instance near it: {:?}",
                &expected[window]
            );
        };
        matched[candidate] = true;
    }
    for (index, pair) in actual.windows(2).enumerate() {
        assert!(
            distance(&pair[0], camera) + 1e-3 >= distance(&pair[1], camera),
            "{label}: instances {index} and {} are not back to front",
            index + 1
        );
    }
}

/// Over 120 seeded steps of varied length, some queued several to a frame,
/// with bursts, acceleration, a world-space and a local-space system whose
/// emitters move, and slots dying and refilling, the instances a view draws
/// match a CPU reference simulation and evaluation: alpha-blended ones back to
/// front, additive ones slot by slot.
#[test]
fn gpu_instances_match_a_cpu_reference_over_120_seeded_steps() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let render_context = context.render_context().clone();
    let world = || {
        let mut system = ComponentParticleSystem::default();
        system.emission = ParticleEmission {
            rate: ScalarValue::Constant(40.0),
            burst_count: 6,
            max_particles: 48,
            duration: 0.35,
            looping: true,
        };
        system.lifetime = ScalarValue::RandomBetween {
            min: 0.15,
            max: 0.45,
        };
        system.shape = ParticleSpawnShape::Sphere { radius: 0.6 };
        system.velocity = ParticleVelocity {
            initial: vec3(0.5, 4.0, -0.25),
            randomness: vec3(1.0, 0.75, 1.0),
        };
        system.forces = ParticleForces {
            acceleration: vec3(0.0, -6.0, 1.5),
        };
        // A random size, whose shader offset holds the drawn part.
        system.size = ParticleSizeOverLifetime {
            size: ScalarValue::RandomBetween {
                min: 0.05,
                max: 0.5,
            },
            randomness: 0.1,
        };
        // A non-linear color: four keys at uneven times, yellow to orange
        // to a dim red, holding opaque before fading out.
        system.color = ParticleColorOverLifetime {
            gradient: Gradient::new(vec![
                GradientKey::rgba(0.0, [1.0, 0.85, 0.2, 1.0]),
                GradientKey::rgba(0.2, [1.0, 0.45, 0.05, 1.0]),
                GradientKey::rgba(0.55, [0.8, 0.1, 0.05, 0.9]),
                GradientKey::rgba(1.0, [0.2, 0.05, 0.1, 0.0]),
            ]),
        };
        system
    };
    let local = || {
        let mut system = ComponentParticleSystem::default();
        system.local_space = true;
        system.emission = ParticleEmission {
            rate: ScalarValue::Constant(25.0),
            burst_count: 4,
            max_particles: 24,
            duration: 0.5,
            looping: true,
        };
        system.lifetime = ScalarValue::RandomBetween { min: 0.3, max: 0.6 };
        system.shape = ParticleSpawnShape::Box {
            extents: vec3(0.4, 0.2, 0.8),
        };
        system.velocity = ParticleVelocity {
            initial: vec3(1.0, 0.5, 0.0),
            randomness: vec3(0.3, 0.3, 0.3),
        };
        system.forces = ParticleForces {
            acceleration: vec3(1.0, 2.0, 0.0),
        };
        // Non-linear size: swells smoothly, then shrinks to nothing, with
        // offsets that push the ends below zero.
        system.size = ParticleSizeOverLifetime {
            size: ScalarValue::Curve(Curve::new(vec![
                CurveKey::new(0.0, 0.05).with_interpolation(CurveInterpolation::Smooth),
                CurveKey::new(0.35, 0.8).with_interpolation(CurveInterpolation::Smooth),
                CurveKey::new(1.0, 0.0),
            ])),
            randomness: 0.1,
        };
        system
    };
    let emitter_transform = |frame: usize, offset: f32| {
        let angle = frame as f32 * 0.07 + offset;
        Transform::from_components(
            vec3(angle.cos() * 2.0, 0.5 + offset, angle.sin() * 2.0 - 1.0),
            UnitQuaternion::from_euler_angles(0.2 * angle, angle, -0.3),
            vec3(1.0, 1.5, 0.75),
        )
    };
    let mut scene = context.scene();
    let blended = |mut system: ComponentParticleSystem, blend_mode| {
        system.rendering.blend_mode = blend_mode;
        system
    };
    let systems = || {
        [
            blended(world(), ParticleBlendMode::Alpha),
            blended(local(), ParticleBlendMode::Additive),
            blended(local(), ParticleBlendMode::Alpha),
            blended(world(), ParticleBlendMode::Additive),
        ]
    };
    let ids = [0x5eed_0001, 0x5eed_0002, 0x5eed_0003, 0x5eed_0004].map(Uuid::from_u128);
    let game_objects: Vec<GameObject> = systems()
        .into_iter()
        .enumerate()
        .map(|(index, system)| {
            let transform = emitter_transform(0, index as f32);
            spawn_particle_system(&mut scene, ids[index], &transform, system)
        })
        .collect();
    let systems = systems();
    let mut references: Vec<(EmitterState, Vec<Particle>)> = (0..systems.len())
        .map(|index| {
            let capacity = systems[index].emission.max_particles;
            (
                EmitterState::new(ids[index], capacity),
                vec![Particle::DEAD; capacity as usize],
            )
        })
        .collect();
    let camera_position = vec3(0.5, 1.0, 9.0);
    let (camera, camera_transform) = camera_at(camera_position);
    let mut renderer = renderer(&context);
    let mut simulation = ParticleSimulation::new();
    let mut rng = ParticleRng::seeded(0x00c0_ffee);
    let mut step = 0;
    let mut frame = 0;
    let mut queued_frames = 0;
    while step < 120 {
        let count = (1 + frame % 3).min(120 - step);
        queued_frames += usize::from(count > 1);
        let steps: Vec<f32> = (0..count).map(|_| 0.004 + rng.scalar() * 0.05).collect();
        for (index, game_object) in game_objects.iter().enumerate() {
            scene.set_transform(
                *game_object,
                &emitter_transform(frame, index as f32).matrix(),
            );
        }
        simulation.simulate_steps(&scene, &render_context, &steps);
        renderer.render_scene_base(
            &SceneView::new(&camera, &camera_transform),
            &scene,
            Some(&simulation),
            None,
        );

        for (index, game_object) in game_objects.iter().enumerate() {
            let label = format!("system {index}, frame {frame}");
            let system = &systems[index];
            let transform = scene.world_transform(*game_object);
            let (emitter, particles) = &mut references[index];
            for delta_time in &steps {
                reference_step(emitter, particles, system, *delta_time, &transform);
            }
            let live = simulation.live_count(*game_object).unwrap_or_default();
            assert_eq!(live, emitter.live_count(), "{label}: live count");
            if live == 0 {
                continue;
            }
            let blend_mode = system.rendering.blend_mode;
            let instances = renderer.particle_renderer().read_instances(
                &render_context,
                *game_object,
                blend_mode,
            );
            let slots = reference_instances(particles, system, &transform);
            if blend_mode == ParticleBlendMode::Additive {
                for (slot, expected) in slots.iter().enumerate().take(emitter.used_slots() as usize)
                {
                    let actual = &instances[slot];
                    let expected = expected.unwrap_or(bytemuck::Zeroable::zeroed());
                    assert!(
                        is_close(actual, &expected),
                        "{label}: slot {slot} is {actual:?} instead of {expected:?}"
                    );
                }
                continue;
            }
            let mut expected: Vec<_> = slots.into_iter().flatten().collect();
            expected.sort_by(|left, right| {
                let [left, right] = [left, right].map(|it| distance(it, camera_position));
                right.total_cmp(&left)
            });
            assert_instances_match(
                &label,
                &instances[..live as usize],
                &expected,
                camera_position,
            );
        }
        step += count;
        frame += 1;
    }
    assert!(queued_frames > 0, "some frames should queue several steps");
    for (index, (emitter, _)) in references.iter().enumerate() {
        let spawned = emitter
            .slots()
            .iter()
            .map(|slot| slot.spawn_index)
            .max()
            .unwrap_or_default();
        assert!(
            spawned >= u64::from(emitter.capacity()),
            "system {index} should refill freed slots, spawned {spawned}"
        );
    }
}

/// A gradient edited while play is paused reaches the particles once the
/// frame prepares the simulation scene, with no simulation step.
#[test]
fn a_color_edit_while_paused_shows_after_prepare_scene() {
    let assets = TestAssets::engine();
    let mut game = game_with_particles(&assets);
    let context = game.registries.clone();
    let render_context = context.render_context().clone();
    let mut renderer = renderer(&context);
    let (camera, transform) = camera_at(vec3(0.0, 0.0, 5.0));
    game.scenes.start_simulation();
    update_simulation(&mut game);
    game.scenes.pause_simulation();
    let game_object = game.particles.systems().next().expect("a system runs");
    let blend_mode = ParticleBlendMode::default();
    let mut red = |game: &GameContext| {
        renderer.render_scene_base(
            &SceneView::new(&camera, &transform),
            game.scenes.simulation_scene(),
            Some(&game.particles),
            None,
        );
        renderer
            .particle_renderer()
            .read_instances(&render_context, game_object, blend_mode)
            .iter()
            .map(|instance| instance.color[0])
            .collect::<Vec<f32>>()
    };
    assert!(red(&game).iter().all(|&red| red > 0.99));

    game.scenes
        .simulation_scene_mut()
        .write_component::<ComponentParticleSystem, _>(game_object, |system| {
            system.color.gradient =
                Gradient::new(vec![GradientKey::rgba(0.0, [0.25, 1.0, 1.0, 1.0])]);
        });
    assert!(
        red(&game).iter().all(|&red| red > 0.99),
        "views read the keys prepare uploaded, not the component"
    );
    let frames = game.particles.frames();
    game.prepare_scene(UpdatedScene::Simulation);
    update_simulation(&mut game);
    assert_eq!(
        game.particles.frames(),
        frames,
        "a paused simulation does not step"
    );
    assert_eq!(red(&game), vec![0.25; 3]);
}

#[test]
fn a_destroyed_system_is_released_and_an_undrawn_one_is_kept() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let render_context = context.render_context().clone();
    let mut scene = context.scene();
    let kept = spawn_particle_system(
        &mut scene,
        Uuid::new_v4(),
        &Transform::default(),
        still_particle_burst(2),
    );
    let removed = spawn_particle_system(
        &mut scene,
        Uuid::new_v4(),
        &Transform::default(),
        still_particle_burst(2),
    );
    let mut short = still_particle_burst(1);
    short.lifetime = ScalarValue::RandomBetween { min: 0.1, max: 0.1 };
    let expired = spawn_particle_system(&mut scene, Uuid::new_v4(), &Transform::default(), short);
    let (camera, transform) = camera_at(vec3(0.0, 0.0, 5.0));
    let mut renderer = renderer(&context);
    let mut simulation = ParticleSimulation::new();

    simulation.simulate(&scene, &render_context, 0.0);
    renderer.render_scene_base(
        &SceneView::new(&camera, &transform),
        &scene,
        Some(&simulation),
        None,
    );
    let all = HashSet::from([kept, removed, expired]);
    assert_eq!(simulation.systems().collect::<HashSet<_>>(), all);
    assert_eq!(renderer.particle_renderer().tracked_systems(), all);

    scene.delete(removed);
    scene.flush_deletes();
    simulation.simulate(&scene, &render_context, 0.2);
    assert_eq!(simulation.live_count(removed), None);
    assert_eq!(simulation.live_count(expired), Some(0));
    renderer.render_scene_base(
        &SceneView::new(&camera, &transform),
        &scene,
        Some(&simulation),
        None,
    );
    // `expired` draws nothing but is still simulated, so its view state stays.
    assert_eq!(
        renderer.particle_renderer().tracked_systems(),
        HashSet::from([kept, expired])
    );
}

/// A disabled system neither simulates nor draws, which drops its
/// particles; enabled again, it starts over from its seed, as a newly added
/// system does.
#[test]
fn a_disabled_system_is_cleared_and_starts_over_once_re_enabled() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let render_context = context.render_context().clone();
    let mut scene = context.scene();
    let kept = spawn_particle_system(
        &mut scene,
        Uuid::new_v4(),
        &Transform::default(),
        still_particle_burst(2),
    );
    let switched = spawn_particle_system(
        &mut scene,
        Uuid::new_v4(),
        &Transform::default(),
        still_particle_burst(2),
    );
    let (camera, transform) = camera_at(vec3(0.0, 0.0, 5.0));
    let mut renderer = renderer(&context);
    let mut simulation = ParticleSimulation::new();
    let both = HashSet::from([kept, switched]);

    simulation.simulate(&scene, &render_context, 0.0);
    renderer.render_scene_base(
        &SceneView::new(&camera, &transform),
        &scene,
        Some(&simulation),
        None,
    );
    assert_eq!(simulation.live_count(switched), Some(2));
    assert_eq!(renderer.particle_renderer().tracked_systems(), both);

    assert!(scene.set_component_enabled::<ComponentParticleSystem>(switched, false));
    simulation.prepare(&scene, &render_context);
    assert_eq!(
        simulation.live_count(switched),
        None,
        "a paused frame drops a disabled system too"
    );
    simulation.simulate(&scene, &render_context, 0.2);
    renderer.render_scene_base(
        &SceneView::new(&camera, &transform),
        &scene,
        Some(&simulation),
        None,
    );
    assert_eq!(simulation.live_count(switched), None);
    assert_eq!(simulation.live_count(kept), Some(2));
    assert_eq!(
        renderer.particle_renderer().tracked_systems(),
        HashSet::from([kept])
    );

    assert!(scene.set_component_enabled::<ComponentParticleSystem>(switched, true));
    simulation.simulate(&scene, &render_context, 0.0);
    renderer.render_scene_base(
        &SceneView::new(&camera, &transform),
        &scene,
        Some(&simulation),
        None,
    );
    assert_eq!(
        simulation.live_count(switched),
        Some(2),
        "re-enabled, the system bursts again from a fresh start"
    );
    assert_eq!(renderer.particle_renderer().tracked_systems(), both);
}

/// A game context over the engine assets whose authoring scene holds one
/// particle system.
fn game_with_particles(assets: &TestAssets) -> GameContext {
    let mut game = GameContext::new(assets.registries());
    let scene = game.scenes.current_scene_mut();
    spawn_particle_system(
        scene,
        Uuid::new_v4(),
        &Transform::default(),
        still_particle_burst(3),
    );
    game
}

fn update_simulation(game: &mut GameContext) {
    let context = egui::Context::default();
    let input = Input::from_ctx(&context, None, &mut game.resources.input, false);
    let commands = game.update_scene(UpdatedScene::Simulation, &input);
    assert!(commands.is_empty());
}

#[test]
fn swapping_the_simulated_scene_releases_its_systems_and_rebinds() {
    let assets = TestAssets::engine();
    let mut game = game_with_particles(&assets);
    let context = game.registries.clone();
    let mut renderer = renderer(&context);
    let (camera, transform) = camera_at(vec3(0.0, 0.0, 5.0));
    let draw = |game: &GameContext, renderer: &mut SceneRenderer| {
        renderer.render_scene_base(
            &SceneView::new(&camera, &transform),
            game.scenes.simulation_scene(),
            Some(&game.particles),
            None,
        );
    };

    // Play start binds the play copy.
    game.scenes.start_simulation();
    update_simulation(&mut game);
    let first = game.scenes.simulation_scene().id();
    assert_eq!(game.particles.scene_id(), Some(first));
    assert_eq!(game.particles.frames(), 1);
    let first_systems: HashSet<GameObject> = game.particles.systems().collect();
    assert_eq!(first_systems.len(), 1);
    draw(&game, &mut renderer);
    assert_eq!(
        renderer.particle_renderer().tracked_systems(),
        first_systems
    );

    // A paused simulation does not step.
    game.scenes.pause_simulation();
    update_simulation(&mut game);
    assert_eq!(game.particles.frames(), 1);
    game.scenes.start_simulation();
    update_simulation(&mut game);
    assert_eq!(game.particles.frames(), 2);

    // Stop: the authoring scene draws no particles from the old copy's
    // simulation, which keeps its systems until it binds another scene.
    game.scenes.stop_simulation();
    update_simulation(&mut game);
    assert_eq!(game.particles.scene_id(), Some(first));
    draw(&game, &mut renderer);
    assert_eq!(
        renderer.particle_renderer().tracked_systems(),
        first_systems
    );

    // Play again: a new copy, so every system is released and rebuilt.
    game.scenes.start_simulation();
    update_simulation(&mut game);
    let second = game.scenes.simulation_scene().id();
    assert_ne!(second, first);
    assert_eq!(game.particles.scene_id(), Some(second));
    assert_eq!(game.particles.frames(), 1);
    let second_systems: HashSet<GameObject> = game.particles.systems().collect();
    assert_eq!(second_systems.len(), 1);
    assert!(first_systems.is_disjoint(&second_systems));
    draw(&game, &mut renderer);
    assert_eq!(
        renderer.particle_renderer().tracked_systems(),
        second_systems
    );

    // Loading a scene stops the simulation; the next play binds its copy.
    let loaded = AssetHandle::new(game.scenes.current_scene().clone());
    game.scenes.load_scene(loaded.readonly());
    game.scenes.start_simulation();
    update_simulation(&mut game);
    let third = game.scenes.simulation_scene().id();
    assert!(third != first && third != second);
    assert_eq!(game.particles.scene_id(), Some(third));
    assert_eq!(game.particles.frames(), 1);
    let third_systems: HashSet<GameObject> = game.particles.systems().collect();
    assert_eq!(third_systems.len(), 1);
    draw(&game, &mut renderer);
    assert_eq!(
        renderer.particle_renderer().tracked_systems(),
        third_systems
    );
}

#[test]
fn two_views_of_one_scene_share_one_simulation_step_per_frame() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let render_context = context.render_context().clone();
    let mut scene = context.scene();
    let mut system = still_particle_burst(1);
    system.shape = ParticleSpawnShape::Sphere { radius: 0.0 };
    system.size = ParticleSizeOverLifetime::linear(1.0, 1.0, 0.0);
    system.color = ParticleColorOverLifetime::linear(Color::RED, Color::RED);
    let game_object =
        spawn_particle_system(&mut scene, Uuid::new_v4(), &Transform::default(), system);
    let mut runner = HeadlessSceneRunner::from_scene(scene).with_particles();
    let (camera, transform) = camera_at(vec3(0.0, 0.0, 5.0));
    let camera = camera.with_clear_color(Color::BLACK);
    let mut viewport = renderer(&context);
    let mut game_view = renderer(&context);

    const FRAMES: usize = 3;
    let mut expected_age = 0.0f32;
    for frame in 0..FRAMES {
        runner.step();
        // The burst spawns after the first frame's update, so it ages from
        // the second frame on.
        if frame > 0 {
            expected_age += runner.resources().time.delta_time();
        }
        let particles = runner.particles();
        for view in [&mut viewport, &mut game_view] {
            view.render_scene_base(
                &SceneView::new(&camera, &transform),
                runner.scene(),
                particles,
                None,
            );
            view.finalize_scene();
        }
    }

    let particles = runner.particles().expect("the runner simulates particles");
    assert_eq!(particles.frames(), FRAMES as u64);
    let slots = particles
        .system(game_object)
        .expect("the system is simulated")
        .emitter()
        .slots();
    assert_eq!(slots[0].age, expected_age);
    let gpu = particles.read_particles(&render_context, game_object);
    assert_eq!(gpu[0].age, expected_age);
    for view in [&viewport, &game_view] {
        let image = read_scene_texture(view, &render_context);
        let pixel = image.get_pixel(16, 16);
        assert!(
            pixel[0] > 200 && pixel[1] < 50,
            "each view should draw the particle, got {pixel:?}"
        );
    }
}

/// All systems draw in one pass, each over the ones before it in the scene, whatever their blend
/// modes and distances are.
#[test]
fn systems_draw_over_each_other_in_the_order_of_the_scene() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let render_context = context.render_context().clone();
    let (camera, transform) = camera_at(vec3(0.0, 0.0, 5.0));
    let camera = camera.with_clear_color(Color::BLACK);
    let center = |systems: &[(ParticleBlendMode, Color, f32)]| {
        let mut scene = context.scene();
        for &(blend_mode, color, z) in systems {
            let mut system = still_particle_burst(1);
            system.shape = ParticleSpawnShape::Sphere { radius: 0.0 };
            system.size = ParticleSizeOverLifetime::linear(1.0, 1.0, 0.0);
            system.color = ParticleColorOverLifetime::linear(color, color);
            system.rendering.blend_mode = blend_mode;
            let emitter = Transform::from_xyz(0.0, 0.0, z);
            spawn_particle_system(&mut scene, Uuid::new_v4(), &emitter, system);
        }
        let mut simulation = ParticleSimulation::new();
        simulation.simulate(&scene, &render_context, 0.0);
        let mut view = renderer(&context);
        view.render_scene_base(
            &SceneView::new(&camera, &transform),
            &scene,
            Some(&simulation),
            None,
        );
        view.finalize_scene();
        read_scene_texture(&view, &render_context)
            .get_pixel(16, 16)
            .0
    };
    let red = (ParticleBlendMode::Alpha, Color::RED, 1.0);
    let green = (ParticleBlendMode::Alpha, Color::GREEN, -1.0);
    let blue = (ParticleBlendMode::Additive, Color::BLUE, 0.0);
    let [only_red, only_green] = [red, green].map(|system| center(&[system]));
    assert_ne!(only_red, only_green);
    assert_eq!(center(&[red, blue, green]), only_green);
    assert_eq!(center(&[blue, green, red]), only_red);
    let blue_over_red = center(&[green, red, blue]);
    assert_eq!(blue_over_red, center(&[red, blue]));
    assert!(blue_over_red[2] > only_red[2] + 100, "{blue_over_red:?}");
}

#[test]
fn a_view_draws_particles_only_for_the_simulated_scene() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let render_context = context.render_context().clone();
    let mut scene = context.scene();
    let mut system = still_particle_burst(1);
    system.shape = ParticleSpawnShape::Sphere { radius: 0.0 };
    system.color = ParticleColorOverLifetime::linear(Color::RED, Color::RED);
    spawn_particle_system(&mut scene, Uuid::new_v4(), &Transform::default(), system);
    // Same objects and ids, but another scene, as a thumbnail or the edit
    // scene beside the play copy.
    let copy = scene.restore_snapshot(scene.snapshot());
    let mut simulation = ParticleSimulation::new();
    simulation.simulate(&scene, &render_context, 0.0);
    let (camera, transform) = camera_at(vec3(0.0, 0.0, 5.0));
    let camera = camera.with_clear_color(Color::BLACK);
    let mut view = renderer(&context);

    let center = |view: &mut SceneRenderer, scene: &Scene, particles| {
        view.render_scene_base(&SceneView::new(&camera, &transform), scene, particles, None);
        view.finalize_scene();
        *read_scene_texture(view, &render_context).get_pixel(16, 16)
    };
    assert!(center(&mut view, &scene, Some(&simulation))[0] > 200);
    assert_eq!(center(&mut view, &copy, Some(&simulation))[0], 0);
    assert_eq!(center(&mut view, &scene, None)[0], 0);
}
