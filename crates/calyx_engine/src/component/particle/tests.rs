use super::*;
use crate::math::{
    Color, Curve, CurveInterpolation, CurveKey, GradientKey, ScalarValue, Transform,
};
use crate::render::ParticleSimulation;
use crate::scene::Scene;
use crate::test_support::{spawn_particle_system, still_particle_burst, TestAssets};
use nalgebra::UnitQuaternion;
use nalgebra_glm::vec3;
use std::ops::Range;
use uuid::Uuid;

/// Id of the object the golden scenarios were recorded with, which seeds
/// their random generator.
const GOLDEN_SEED: Uuid = Uuid::from_u128(0x1234_5678_9abc_def0_0fed_cba9_8765_4321);

#[test]
fn serialized_shape_groups_fields_by_module() {
    let system = ComponentParticleSystem::default();
    let value = serde_json::to_value(&system).unwrap();
    let mut keys: Vec<&str> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "active",
            "color",
            "emission",
            "forces",
            "lifetime",
            "local_space",
            "rendering",
            "shape",
            "size",
            "velocity",
        ]
    );
    assert_eq!(value["emission"]["rate"], 256.0);
    assert_eq!(value["rendering"]["blend_mode"], "Additive");
}

#[test]
fn a_partial_module_keeps_the_defaults_of_its_missing_fields() {
    let system: ComponentParticleSystem = serde_json::from_value(serde_json::json!({
        "emission": { "rate": 12.0 },
        "velocity": { "initial": [0.0, 1.0, 0.0] },
    }))
    .unwrap();
    let defaults = ComponentParticleSystem::default();
    assert_eq!(
        system.emission,
        ParticleEmission {
            rate: ScalarValue::Constant(12.0),
            ..defaults.emission
        }
    );
    assert_eq!(system.velocity.initial, vec3(0.0, 1.0, 0.0));
    assert_eq!(system.velocity.randomness, defaults.velocity.randomness);
    assert_eq!(system.lifetime, defaults.lifetime);
    assert_eq!(system.color, defaults.color);
}

/// A system saved while the rate was a number, the lifetime a range and the
/// size a curve loads with those values and saves as the same JSON, so a
/// linked prefab instance saved then does not turn into an override.
#[test]
fn values_saved_as_plain_types_load_and_save_unchanged() {
    let size_keys = serde_json::json!({ "keys": [
        { "interpolation": "Smooth", "time": 0.0, "value": 0.5 },
        { "interpolation": "Linear", "time": 1.0, "value": 0.25 },
    ] });
    let mut saved = serde_json::to_value(ComponentParticleSystem::default()).unwrap();
    saved["emission"]["rate"] = serde_json::json!(50.0);
    saved["lifetime"] = serde_json::json!({ "max": 0.5, "min": 0.25 });
    saved["size"] = serde_json::json!({ "curve": size_keys, "randomness": 0.125 });

    let system: ComponentParticleSystem = serde_json::from_value(saved.clone()).unwrap();

    assert_eq!(system.emission.rate, ScalarValue::Constant(50.0));
    assert_eq!(
        system.lifetime,
        ScalarValue::RandomBetween {
            min: 0.25,
            max: 0.5
        }
    );
    assert_eq!(
        system.size,
        ParticleSizeOverLifetime {
            size: ScalarValue::Curve(Curve::new(vec![
                CurveKey::new(0.0, 0.5).with_interpolation(CurveInterpolation::Smooth),
                CurveKey::new(1.0, 0.25),
            ])),
            randomness: 0.125,
        }
    );
    assert_eq!(serde_json::to_value(&system).unwrap(), saved);
}

fn golden_world_looping() -> ComponentParticleSystem {
    ComponentParticleSystem {
        emission: ParticleEmission {
            rate: ScalarValue::Constant(37.0),
            burst_count: 5,
            max_particles: 64,
            duration: 0.7,
            looping: true,
        },
        lifetime: ScalarValue::RandomBetween { min: 0.3, max: 0.9 },
        shape: ParticleSpawnShape::Sphere { radius: 0.8 },
        velocity: ParticleVelocity {
            initial: vec3(0.2, 3.0, -0.5),
            randomness: vec3(1.0, 0.5, 0.75),
        },
        forces: ParticleForces {
            acceleration: vec3(0.0, -4.0, 1.0),
        },
        size: ParticleSizeOverLifetime::linear(0.7, 0.1, 0.2),
        color: ParticleColorOverLifetime::linear(
            Color::from_rgba_unmultiplied(255, 120, 10, 255),
            Color::from_rgba_unmultiplied(90, 20, 200, 40),
        ),
        ..Default::default()
    }
}

fn golden_local_one_shot() -> ComponentParticleSystem {
    ComponentParticleSystem {
        local_space: true,
        emission: ParticleEmission {
            looping: false,
            rate: ScalarValue::Constant(50.0),
            burst_count: 3,
            max_particles: 40,
            duration: 0.5,
        },
        lifetime: ScalarValue::RandomBetween { min: 0.6, max: 0.6 },
        shape: ParticleSpawnShape::Box {
            extents: vec3(0.5, 0.25, 1.0),
        },
        velocity: ParticleVelocity {
            initial: vec3(1.0, 0.0, 0.0),
            randomness: vec3(0.3, 0.3, 0.0),
        },
        forces: ParticleForces {
            acceleration: vec3(0.0, 2.0, 0.0),
        },
        size: ParticleSizeOverLifetime::linear(0.2, 0.9, 0.05),
        ..Default::default()
    }
}

/// Builds one test scenario's system.
type SystemFactory = fn() -> ComponentParticleSystem;

/// Checks the GPU slots of a golden frame against the particles the
/// pre-module CPU simulation had alive then, in spawn order: ages and
/// lifetimes bit for bit, positions and velocities within 1e-4.
fn assert_golden_frame(
    label: &str,
    particles: &[Particle],
    slots: &[LedgerSlot],
    expected: &[[f32; 8]],
) {
    for (slot, (particle, ledger)) in particles.iter().zip(slots).enumerate() {
        assert_eq!(
            particle.is_alive(),
            ledger.is_alive(),
            "{label}: slot {slot} is alive on one side only"
        );
        if ledger.is_alive() {
            assert_eq!(
                particle.age.to_bits(),
                ledger.age.to_bits(),
                "{label}: slot {slot} ledger age"
            );
        }
    }
    let mut live: Vec<usize> = (0..slots.len())
        .filter(|&slot| slots[slot].is_alive())
        .collect();
    live.sort_by_key(|&slot| slots[slot].spawn_index);
    assert_eq!(live.len(), expected.len(), "{label}: live particles");
    for (index, (&slot, row)) in live.iter().zip(expected).enumerate() {
        let particle = &particles[slot];
        let label = format!("{label}: particle {index} (slot {slot})");
        assert_eq!(particle.age.to_bits(), row[0].to_bits(), "{label}: age");
        assert_eq!(
            particle.lifetime.to_bits(),
            row[1].to_bits(),
            "{label}: lifetime"
        );
        let actual = particle.position.into_iter().chain(particle.velocity);
        for (axis, (actual, expected)) in actual.zip(&row[2..]).enumerate() {
            assert!(
                (actual - expected).abs() <= 1e-4,
                "{label}: component {axis} of position and velocity is {actual}, expected {expected}"
            );
        }
    }
}

/// The GPU simulation reproduces the particles the CPU simulation produced
/// before the module split, recorded in `pre_modules_values.json` from that
/// code: per frame the live count, and every 15th frame each live particle.
/// It runs once with one step per frame and once with each sampled frame's
/// steps queued into a single frame.
#[test]
fn modules_reproduce_the_pre_module_simulation() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let render_context = context.render_context().clone();
    let golden: serde_json::Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/particles/pre_modules_values.json"
    ))
    .unwrap();
    let transform = Transform::from_components(
        vec3(1.5, -2.0, 0.25),
        UnitQuaternion::from_euler_angles(0.3, 1.1, -0.4),
        vec3(1.0, 2.0, 0.5),
    );
    let mut steps = vec![0.0f32];
    for i in 0..90 {
        steps.push([1.0 / 60.0, 1.0 / 30.0, 0.05, 0.011][i % 4]);
    }
    let scenarios: [(&str, SystemFactory); 3] = [
        ("world_looping", golden_world_looping),
        ("local_one_shot", golden_local_one_shot),
        ("defaults", ComponentParticleSystem::default),
    ];
    for (scenario, system) in scenarios {
        let expected = &golden[scenario];
        let counts: Vec<u32> = serde_json::from_value(expected["counts"].clone()).unwrap();
        assert_eq!(counts.len(), steps.len());
        for queued in [false, true] {
            let frames: Vec<Range<usize>> = if queued {
                std::iter::once(0..1)
                    .chain((1..steps.len()).step_by(15).map(|start| start..start + 15))
                    .collect()
            } else {
                (0..steps.len()).map(|step| step..step + 1).collect()
            };
            let mut scene = context.scene();
            let game_object = spawn_particle_system(&mut scene, GOLDEN_SEED, &transform, system());
            let mut simulation = ParticleSimulation::new();
            for frame in frames {
                simulation.simulate_steps(&scene, &render_context, &steps[frame.clone()]);
                let last = frame.end - 1;
                let label = format!("{scenario} (queued: {queued}), step {last}");
                assert_eq!(
                    simulation.live_count(game_object),
                    Some(counts[last]),
                    "{label}: live count"
                );
                let Some(rows) = expected["frames"].get(last.to_string()) else {
                    continue;
                };
                let rows: Vec<[f32; 8]> = serde_json::from_value(rows.clone()).unwrap();
                let particles = simulation.read_particles(&render_context, game_object);
                let slots = simulation
                    .system(game_object)
                    .expect("the system is simulated")
                    .emitter()
                    .slots();
                assert_golden_frame(&label, &particles, slots, &rows);
            }
        }
    }
}

/// Preparing a scene the simulation is not bound to leaves the simulation
/// as it was: its scene, its systems and their keys.
#[test]
fn preparing_another_scene_changes_nothing() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let render_context = context.render_context().clone();
    let mut bound = context.scene();
    let game_object = spawn_particle_system(
        &mut bound,
        GOLDEN_SEED,
        &Transform::default(),
        still_particle_burst(4),
    );
    let mut simulation = ParticleSimulation::new();
    simulation.simulate(&bound, &render_context, 0.016);

    // Another scene, with no system of the bound scene and an edited one of
    // its own.
    let mut other = context.scene();
    let mut system = still_particle_burst(2);
    system.size.size = ScalarValue::Constant(3.0);
    spawn_particle_system(
        &mut other,
        Uuid::from_u128(7),
        &Transform::default(),
        system,
    );
    simulation.prepare(&other, &render_context);

    assert_eq!(simulation.scene_id(), Some(bound.id()));
    assert_eq!(simulation.systems().collect::<Vec<_>>(), vec![game_object]);
    assert_eq!(simulation.frames(), 1);
    let system = simulation.system(game_object).expect("the system is kept");
    assert_eq!(system.key_uploads(), 1);
    assert_eq!(system.live_count(), 4);
}

/// Through [`ParticleSimulation::prepare`], a system's size curve and color
/// gradient upload only on a frame one of them changed, and a system whose
/// component is gone is dropped.
#[test]
fn prepare_uploads_keys_only_when_they_change() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let render_context = context.render_context().clone();
    let mut scene = context.scene();
    let game_object = spawn_particle_system(
        &mut scene,
        GOLDEN_SEED,
        &Transform::default(),
        still_particle_burst(4),
    );
    let mut simulation = ParticleSimulation::new();
    simulation.simulate(&scene, &render_context, 0.016);
    let uploads = |simulation: &ParticleSimulation| {
        simulation
            .system(game_object)
            .expect("the system is simulated")
            .key_uploads()
    };

    for _ in 0..3 {
        simulation.prepare(&scene, &render_context);
    }
    assert_eq!(uploads(&simulation), 1);

    scene.write_component::<ComponentParticleSystem, _>(game_object, |system| {
        system.size.randomness = 0.5;
    });
    simulation.prepare(&scene, &render_context);
    assert_eq!(uploads(&simulation), 1, "randomness is not a curve");

    scene.write_component::<ComponentParticleSystem, _>(game_object, |system| {
        system
            .color
            .gradient
            .insert(GradientKey::rgba(0.5, [0.0, 1.0, 0.0, 0.5]));
    });
    simulation.prepare(&scene, &render_context);
    simulation.prepare(&scene, &render_context);
    assert_eq!(uploads(&simulation), 2);
    let (_, gradient) = simulation.system(game_object).unwrap().key_ranges();
    assert_eq!(gradient.count, 3, "the gradient's new key is uploaded");

    scene.write_component::<ComponentParticleSystem, _>(game_object, |system| {
        system.size.size = ScalarValue::Constant(2.0);
    });
    simulation.prepare(&scene, &render_context);
    assert_eq!(uploads(&simulation), 3);
    assert_eq!(simulation.frames(), 1, "prepare advances no time");

    scene.remove_component::<ComponentParticleSystem>(game_object);
    simulation.prepare(&scene, &render_context);
    assert!(
        simulation.system(game_object).is_none(),
        "the system is dropped"
    );
}

#[test]
fn a_system_seeds_from_its_object_id_whatever_built_the_scene() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let render_context = context.render_context().clone();
    let mut scene = context.scene();
    let mut system = still_particle_burst(4);
    system.shape = ParticleSpawnShape::Sphere { radius: 2.0 };
    let game_object = spawn_particle_system(&mut scene, GOLDEN_SEED, &Transform::default(), system);
    let copy = scene.restore_snapshot(scene.snapshot());
    assert_ne!(copy.id(), scene.id());

    let positions = |scene: &Scene| {
        let mut simulation = ParticleSimulation::new();
        simulation.simulate(scene, &render_context, 0.0);
        let game_object = scene.objects().next().expect("the scene has one object");
        simulation
            .read_particles(&render_context, game_object)
            .into_iter()
            .map(|particle| particle.position)
            .collect::<Vec<_>>()
    };
    assert_eq!(positions(&scene), positions(&copy));

    // A restart re-seeds the running system the same way.
    let mut simulation = ParticleSimulation::new();
    simulation.simulate(&scene, &render_context, 0.0);
    let first = simulation.read_particles(&render_context, game_object);
    simulation.simulate(&scene, &render_context, 0.5);
    scene.write_component::<ComponentParticleSystem, _>(game_object, |system| {
        system.restart();
    });
    simulation.simulate(&scene, &render_context, 0.0);
    assert_eq!(
        simulation.read_particles(&render_context, game_object),
        first
    );
}

#[test]
fn rendering_defaults_preserve_legacy_billboards_and_new_settings_round_trip() {
    let legacy: ParticleRendering = serde_json::from_value(serde_json::json!({
        "blend_mode": "Alpha",
    }))
    .unwrap();
    assert_eq!(legacy.blend_mode, ParticleBlendMode::Alpha);
    assert_eq!(legacy.intensity, 1.0);
    assert_eq!(legacy.min_screen_size, 6.0);
    assert_eq!(legacy.billboard, ParticleBillboard::CameraFacing);

    for billboard in [
        ParticleBillboard::VelocityAligned { length_scale: 6.0 },
        ParticleBillboard::Directional {
            direction: vec3(0.0, 0.0, 1.0),
            length_scale: 1.5625,
        },
    ] {
        let settings = ParticleRendering {
            intensity: 30.0,
            min_screen_size: 0.0,
            billboard,
            ..Default::default()
        };
        let restored: ParticleRendering =
            serde_json::from_value(serde_json::to_value(&settings).unwrap()).unwrap();
        assert_eq!(restored.intensity, settings.intensity);
        assert_eq!(restored.min_screen_size, 0.0);
        assert_eq!(restored.billboard, billboard);
    }
}
