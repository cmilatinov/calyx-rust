use super::*;
use crate::math::Curve;

#[test]
fn a_zero_step_emits_only_the_burst() {
    let emission = ParticleEmission {
        burst_count: 3,
        rate: ScalarValue::Constant(100.0),
        ..Default::default()
    };
    let mut state = EmissionState::default();
    let mut rng = ParticleRng::default();
    assert_eq!(emission.emit(&mut state, 0.0, &mut rng), 3);
    assert_eq!(emission.emit(&mut state, 0.0, &mut rng), 0);
}

#[test]
fn rate_carries_fractions_between_steps() {
    let emission = ParticleEmission {
        rate: ScalarValue::Constant(6.0),
        ..Default::default()
    };
    let mut state = EmissionState::default();
    let mut rng = ParticleRng::default();
    let counts: Vec<u32> = (0..4)
        .map(|_| emission.emit(&mut state, 0.25, &mut rng))
        .collect();
    assert_eq!(counts, vec![1, 2, 1, 2]);
}

#[test]
fn a_looping_emission_repeats_its_burst_each_loop() {
    let emission = ParticleEmission {
        rate: ScalarValue::Constant(0.0),
        burst_count: 2,
        duration: 1.0,
        looping: true,
        ..Default::default()
    };
    let mut state = EmissionState::default();
    let mut rng = ParticleRng::default();
    assert_eq!(emission.emit(&mut state, 0.5, &mut rng), 2);
    assert_eq!(emission.emit(&mut state, 0.4, &mut rng), 0);
    assert_eq!(emission.emit(&mut state, 0.2, &mut rng), 2);
}

#[test]
fn a_one_shot_emission_stops_after_its_duration() {
    let emission = ParticleEmission {
        rate: ScalarValue::Constant(10.0),
        duration: 0.25,
        looping: false,
        ..Default::default()
    };
    let mut state = EmissionState::default();
    let mut rng = ParticleRng::default();
    assert_eq!(emission.emit(&mut state, 0.2, &mut rng), 2);
    assert_eq!(emission.emit(&mut state, 0.2, &mut rng), 0);
    assert_eq!(emission.emit(&mut state, 1.0, &mut rng), 0);
}

#[test]
fn a_rate_curve_runs_over_the_duration() {
    let emission = ParticleEmission {
        rate: ScalarValue::Curve(Curve::linear(0.0, 40.0)),
        duration: 1.0,
        looping: true,
        ..Default::default()
    };
    let mut state = EmissionState::default();
    let mut rng = ParticleRng::default();
    let counts: Vec<u32> = (0..5)
        .map(|_| emission.emit(&mut state, 0.25, &mut rng))
        .collect();
    // 10, 20 and 30 per second, then 0 and 10 in the next loop.
    assert_eq!(counts, [2, 5, 8, 0, 2]);
}

/// A random rate holds for a whole loop and changes with the next one.
#[test]
fn a_random_rate_is_drawn_once_per_loop() {
    let emission = ParticleEmission {
        rate: ScalarValue::RandomBetween {
            min: 1_000.0,
            max: 100_000.0,
        },
        duration: 1.0,
        looping: true,
        ..Default::default()
    };
    let mut state = EmissionState::default();
    let mut rng = ParticleRng::seeded(3);
    let counts: Vec<u32> = (0..7)
        .map(|_| emission.emit(&mut state, 0.25, &mut rng))
        .collect();
    // The fourth step starts the second loop. Counts of one rate differ by
    // at most the particle a fraction carries over.
    assert!(
        counts[..3].iter().all(|n| n.abs_diff(counts[0]) <= 1),
        "{counts:?}"
    );
    assert!(
        counts[3..].iter().all(|n| n.abs_diff(counts[3]) <= 1),
        "{counts:?}"
    );
    assert!(counts[0].abs_diff(counts[3]) > 1, "{counts:?}");
}
