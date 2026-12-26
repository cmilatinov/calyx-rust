use super::{EvenSteps, Time};

/// `gaps` in milliseconds as seconds, over and over, `frames` in all.
fn repeated(gaps: &[f64], frames: usize) -> impl Iterator<Item = f64> + '_ {
    gaps.iter().map(|gap| gap / 1000.0).cycle().take(frames)
}

#[test]
fn new_starts_at_zero() {
    let t = Time::new(60.0);
    assert_eq!(t.time(), 0.0);
    assert_eq!(t.delta_time(), 0.0);
    assert_eq!(t.time_scale(), 1.0);
}

#[test]
fn current_tick_increases_with_time() {
    let t = Time::new(100.0);
    assert_eq!(t.tick_rate(), 100.0);
    assert_eq!(t.current_tick(), 0);
}

#[test]
fn time_to_tick_formula() {
    let t = Time::new(10.0);
    assert_eq!(t.time_to_tick(0.0), 0);
    assert_eq!(t.time_to_tick(0.25), 2);
    assert_eq!(t.time_to_tick(1.0), 10);
}

#[test]
fn tenth_second_steps_and_exact_seconds_reach_their_tick() {
    // Ten 0.1 s steps sum to just under 1.0 in f64; counted in ticks
    // they reach tick 10 exactly, as does an exact second.
    let mut t = Time::new(10.0);
    t.advance_by(1.0);
    assert_eq!(t.current_tick(), 10);

    let mut t = Time::new(10.0);
    for _ in 0..10 {
        t.advance_by(0.1);
    }
    assert_eq!(t.current_tick(), 10);
}

#[test]
fn exact_times_do_not_drift_ahead_over_long_sessions() {
    // Converting seconds to ticks has no period rounding to run ahead of.
    let t = Time::new(100.0);
    assert_eq!(t.time_to_tick(864_000.0), 86_400_000);
    assert_eq!(t.time_to_tick(864_000.0 - 0.005), 86_399_999);
}

#[test]
fn full_fixed_steps_reach_their_tick_when_the_period_is_inexact() {
    // 0.01 is inexact in f32 and f64, but each step adds one whole tick.
    let mut t = Time::new(100.0);
    t.advance_by(0.01);
    assert_eq!(t.current_tick(), 1);
    for _ in 1..1_000 {
        t.advance_by(0.01);
    }
    assert_eq!(t.current_tick(), 1_000);
}

#[test]
fn hours_of_fixed_steps_stay_on_their_tick() {
    // Summing 0.01 in f64 drifts past a fixed epsilon by this point.
    let mut t = Time::new(100.0);
    let steps = 1_839_063;
    for _ in 0..steps {
        t.advance_by(0.01);
    }
    assert_eq!(t.current_tick(), steps);
    assert_eq!(t.time_to_tick(t.time()), steps);
}

#[test]
fn periods_that_are_not_whole_nanoseconds_stay_on_their_tick() {
    // One 120 Hz period is 8_333_333.33 ns, which whole nanoseconds or
    // binary fractions cannot hold exactly.
    let mut t = Time::new(120.0);
    t.advance_by(1.0 / 120.0);
    assert_eq!(t.current_tick(), 1);
    for _ in 1..1_000_000 {
        t.advance_by(1.0 / 120.0);
    }
    assert_eq!(t.current_tick(), 1_000_000);
    assert_eq!(t.time_to_tick(t.time()), 1_000_000);
}

#[test]
fn tick_indices_saturate_instead_of_wrapping() {
    let mut t = Time::new(120.0);
    let beyond_u32 = (f64::from(u32::MAX) + 10.0) / 120.0;
    t.set_time(beyond_u32);
    assert_eq!(t.current_tick(), u32::MAX);
    assert_eq!(t.time_to_tick(beyond_u32), u32::MAX);
}

#[test]
fn tick_indices_stay_exact_after_more_than_a_day() {
    // 128 Hz and 0.25 s steps are exactly representable, so any drift
    // comes from the accumulator precision alone.
    let mut t = Time::new(128.0);
    let steps = 400_000u32; // 100_000 s, longer than a day
    for _ in 0..steps {
        t.advance_by(0.25);
    }
    assert!(t.time() > 86_400.0);
    assert_eq!(t.time(), 100_000.0);
    assert_eq!(t.static_time(), 100_000.0);
    assert_eq!(t.current_tick(), 100_000 * 128);
    assert_eq!(t.time_to_tick(t.time() + 1.0 / 128.0), 100_000 * 128 + 1);
    assert_eq!(t.time_to_tick(t.time() - 1.0 / 128.0), 100_000 * 128 - 1);
}

#[test]
fn time_scale_affects_delta() {
    let mut t = Time::new(60.0);
    t.time_scale = 2.0;
    t.update_time();
    assert!((t.delta_time() - t.static_delta_time() * 2.0).abs() < 1e-4);
}

#[test]
fn uneven_gaps_at_a_steady_rate_give_even_steps() {
    // What a program measures while the display shows an even 100 Hz.
    let patterns: [&[f64]; 4] = [
        &[10.0],
        &[5.0, 15.0],
        &[5.0, 5.0, 20.0],
        &[30.0, 2.0, 2.0, 7.0, 9.0],
    ];
    for pattern in patterns {
        let mut steps = EvenSteps::default();
        for (frame, gap) in repeated(pattern, 300).enumerate() {
            let step = steps.next(gap);
            assert!(
                frame < 60 || (step - 0.01).abs() < 0.0001,
                "{pattern:?}: step {step} in frame {frame}"
            );
        }
    }
}

#[test]
fn the_steps_never_drift_from_the_real_time() {
    // Jitter, hitches, other frame rates and frames with no time at all.
    let mut gaps = vec![2.0];
    for (pattern, frames) in [
        (&[5.0, 5.0, 20.0][..], 100),
        (&[16.7], 100),
        (&[100.0, 4.0, 4.0], 50),
        (&[0.0], 40),
        (&[33.0, 34.0, 30.0], 100),
        (&[1.0, 3.0, 0.5, 0.1], 200),
        (&[250.0], 5),
        (&[4.0, 11.0, 7.0, 13.0, 5.0, 9.0, 30.0], 5_000),
    ] {
        gaps.extend(repeated(pattern, frames));
    }
    let mut steps = EvenSteps::default();
    let (mut real, mut stepped) = (0.0, 0.0);
    for (frame, gap) in gaps.iter().enumerate() {
        real += gap;
        stepped += steps.next(*gap);
        let behind = real - stepped;
        let recent = &gaps[frame.saturating_sub(29)..=frame];
        let longest = recent.iter().copied().fold(0.001, f64::max);
        assert!(
            behind > -1e-9 && behind <= longest,
            "{behind} s behind in frame {frame}, where the longest gap is {longest} s"
        );
    }
    // With even gaps the steps are the real time.
    for gap in repeated(&[10.0], 60) {
        real += gap;
        stepped += steps.next(gap);
    }
    assert!((real - stepped).abs() < 1e-9, "{real} s, not {stepped} s");
}

#[test]
fn one_long_frame_counts_in_full_and_leaves_the_next_steps_alone() {
    for pattern in [&[10.0][..], &[5.0, 5.0, 20.0]] {
        let mut steps = EvenSteps::default();
        for gap in repeated(pattern, 300) {
            steps.next(gap);
        }
        let owed = steps.owed;
        let step = steps.next(0.1);
        assert_eq!(step, 0.1 + owed, "{pattern:?}");
        for gap in repeated(pattern, 60) {
            let step = steps.next(gap);
            assert!(step < 0.012, "{pattern:?}: step {step} after the hitch");
        }
    }
    // One missed refresh is a long frame too.
    let mut steps = EvenSteps::default();
    for gap in repeated(&[10.0, 10.4, 9.6], 90) {
        steps.next(gap);
    }
    assert!(steps.next(0.02) >= 0.02);
}

#[test]
fn a_new_frame_rate_shows_in_the_steps_within_a_few_frames() {
    for interval in [5.0, 16.7, 33.3] {
        let mut steps = EvenSteps::default();
        for gap in repeated(&[10.0], 60) {
            steps.next(gap);
        }
        for (frame, gap) in repeated(&[interval], 100).enumerate() {
            let step = steps.next(gap) * 1000.0;
            assert!(
                frame < 5 || (step / interval - 1.0).abs() < 0.03,
                "{interval} ms: step {step} ms in frame {frame}"
            );
        }
    }
}

#[test]
fn fixed_steps_pass_as_they_are_between_uneven_updates() {
    let mut t = Time::new(100.0);
    t.update_time();
    let start = t.time();
    for (index, delta) in [0.01, 0.05, 0.001, 0.5].into_iter().enumerate() {
        t.advance_by(delta);
        assert_eq!(t.delta_time(), delta as f32, "step {index}");
    }
    assert!((t.time() - start - 0.561).abs() < 1e-9);
}

#[test]
fn a_held_clock_neither_advances_nor_catches_up() {
    let mut t = Time::new(60.0);
    t.advance_by(0.5);
    std::thread::sleep(std::time::Duration::from_millis(50));

    t.hold();
    assert_eq!((t.delta_time(), t.static_delta_time()), (0.0, 0.0));
    assert_eq!((t.time(), t.static_time()), (0.5, 0.5));

    t.update_time();
    assert!(t.delta_time() < 0.05, "caught up {} s", t.delta_time());
}

#[test]
fn an_excluded_duration_is_left_out_of_the_next_update() {
    let mut t = Time::new(60.0);
    t.update_time();
    let started = std::time::Instant::now();
    std::thread::sleep(std::time::Duration::from_millis(200));
    t.exclude(started.elapsed());

    t.update_time();
    assert!(t.delta_time() < 0.2, "counted {} s", t.delta_time());
}
