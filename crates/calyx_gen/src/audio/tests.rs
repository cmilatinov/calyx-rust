use super::*;
use std::f32::consts::TAU;

/// Numbers from -1 to 1 that look random and are the same on every run.
fn noise(seed: u32) -> impl FnMut() -> f32 {
    let mut state = seed;
    move || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 8) as f32 / (1 << 23) as f32 - 1.0
    }
}

fn tone(hertz: f32, seconds: f32) -> Vec<f32> {
    (0..(seconds * RATE as f32) as usize)
        .map(|at| (at as f32 * hertz * TAU / RATE as f32).sin())
        .collect()
}

/// Wind: noise without its high tones, whose loudness rises and falls.
fn wind(seconds: f32) -> Clip {
    let mut noise = noise(7);
    let mut held = 0.0;
    let samples = (0..(seconds * RATE as f32) as usize).map(|at| {
        held += (noise() - held) * 0.05;
        let gust = 1.0 + 0.4 * (at as f32 / RATE as f32 * TAU / 7.3).sin();
        held * gust
    });
    Clip::new(vec![samples.collect()])
}

/// A melody of eight notes, 4.4 s long, that repeats from 1.3 s on after a
/// quiet start, a little different on each side.
fn melody(seconds: f32) -> Clip {
    const NOTES: [f32; 8] = [220.0, 261.6, 329.6, 293.7, 440.0, 392.0, 246.9, 196.0];
    const LENGTH: f32 = 0.55;
    let side = |delay: f32| {
        (0..(seconds * RATE as f32) as usize)
            .map(|at| {
                let time = at as f32 / RATE as f32 - 1.3 - delay;
                if time < 0.0 {
                    return 0.0;
                }
                let note = (time / LENGTH) as usize;
                let within = time - note as f32 * LENGTH;
                let ring = (-within * 5.0).exp() * (within * 200.0).min(1.0);
                0.5 * ring * (within * NOTES[note % 8] * TAU).sin()
            })
            .collect()
    };
    Clip::new(vec![side(0.0), side(0.001)])
}

fn assert_near(value: f32, wanted: f32, by: f32) {
    assert!(
        (value - wanted).abs() <= by,
        "{value} is not {wanted} +- {by}"
    );
}

#[test]
fn a_wav_file_keeps_its_samples() {
    let clip = Clip::new(vec![vec![0.0, 0.5, -1.0], vec![0.25, -0.25, 0.125]]);
    assert_eq!(Clip::from_wav(&clip.to_wav()), Ok(clip.clone()));
    // Other chunks may come before the samples.
    let mut bytes = clip.to_wav();
    bytes.splice(12..12, *b"LIST\x03\0\0\0abc\0");
    assert_eq!(Clip::from_wav(&bytes), Ok(clip.clone()));

    let mut slow = clip.to_wav();
    slow[24..28].copy_from_slice(&44_100u32.to_le_bytes());
    for bad in [&clip.to_wav()[..50], &slow, b"no sound here"] {
        assert!(Clip::from_wav(bad).is_err());
    }
}

#[test]
fn loudness_follows_the_standard() {
    // The standard gives a full 997 Hz tone in one of two channels -3.01.
    let mut one_side = Clip::new(vec![tone(997.0, 3.0), vec![0.0; 3 * RATE]]);
    assert_near(one_side.loudness(), -3.01, 0.05);
    assert_near(one_side.loudest_moment(), -3.01, 0.05);
    one_side.amplify(factor(-20.0));
    assert_near(one_side.loudness(), -23.01, 0.05);
    // Low tones are heard less.
    let low = Clip::new(vec![tone(40.0, 3.0)]);
    assert!(low.loudness() < -4.0);
    // Pauses do not count.
    let mut with_pause = tone(997.0, 3.0);
    with_pause.extend(vec![0.0; 6 * RATE]);
    assert_near(Clip::new(vec![with_pause]).loudness(), 0.0, 0.3);
    // Both speakers play a mono sound.
    let mono = Clip::new(vec![tone(997.0, 1.0)]);
    let stereo = Clip::new(vec![tone(997.0, 1.0); 2]);
    assert_near(mono.loudness(), stereo.loudness(), 0.01);
}

#[test]
fn silence_around_a_sound_is_cut_off() {
    let mut noise = noise(3);
    let mut samples: Vec<f32> = (0..3 * RATE).map(|_| noise() * 0.0005).collect();
    for (sample, tone) in samples[RATE..].iter_mut().zip(tone(300.0, 0.5)) {
        *sample += tone * 0.5;
    }
    let clip = Clip::new(vec![samples]).trimmed().unwrap();
    assert_near(clip.seconds(), 0.5, 0.03);
    let samples = &clip.channels()[0];
    assert_eq!((samples[0], samples[samples.len() - 1]), (0.0, 0.0));
    assert_near(clip.peak(), 0.5, 0.01);
    assert_eq!(Clip::new(vec![vec![0.0; RATE]]).trimmed(), None);
}

#[test]
fn only_cut_off_waves_are_clipped() {
    let clip = |gain: f32| {
        let cut = tone(200.0, 0.1)
            .into_iter()
            .map(|s| (s * gain).clamp(-1.0, 1.0));
        Clip::new(vec![cut.collect()])
    };
    assert!(clip(1.2).is_clipped());
    assert!(!clip(0.99).is_clipped());
    // A peak that touches full volume is no damage.
    let mut touched = clip(0.5);
    touched.channels[0][100] = 1.0;
    assert!(!touched.is_clipped());
}

#[test]
fn a_loop_of_noise_has_no_click_or_jump() {
    let looped = wind(20.0).best_loop(10.0).unwrap();
    assert_near(looped.clip.seconds(), 10.0, 1.6);
    let seam = looped.clip.seam();
    assert!(seam.step <= 1.0, "{seam:?}");
    assert!(seam.level_change_db.abs() < 1.5, "{seam:?}");
    // The fade from one noise to another is as loud as the noise.
    let level = |from: f32| decibels(looped.clip.level((from * RATE as f32) as usize, RATE / 2));
    assert_near(level(0.5), (level(0.0) + level(1.5)) / 2.0, 1.5);

    // Only cutting the same part would click or jump.
    let mut cut = wind(20.0);
    cut.channels[0].truncate(10 * RATE);
    for (at, sample) in cut.channels[0].iter_mut().enumerate() {
        *sample += at as f32 / (10 * RATE) as f32;
    }
    assert!(cut.seam().step > 3.0);
}

#[test]
fn a_loop_of_music_keeps_its_melody_and_beat() {
    let track = melody(40.0);
    let looped = track.best_loop(20.0).unwrap();
    // It repeats after a whole number of melodies, which 20 s are not.
    let melodies = looped.clip.seconds() / 4.4;
    assert_near(melodies, melodies.round(), 0.001);
    assert!(looped.start > 1.0, "it starts in the silence");
    assert!(looped.difference < 0.01, "{}", looped.difference);
    assert!(looped.clip.seam().step <= 1.0);
    // The fade does not change notes that are the same on both sides.
    let start = (looped.start * RATE as f32).round() as usize;
    for at in (0..RATE).step_by(101) {
        assert_near(
            looped.clip.channels()[0][at],
            track.channels()[0][start + at],
            0.02,
        );
    }
}

#[test]
fn a_sound_without_a_steady_part_makes_no_loop() {
    assert!(wind(12.0).best_loop(10.0).is_none());
    let mut fades = wind(20.0);
    for (at, sample) in fades.channels[0].iter_mut().enumerate() {
        *sample *= (-(at as f32) / RATE as f32).exp();
    }
    assert!(fades.best_loop(10.0).is_none());
}

#[test]
fn separate_sounds_are_cut_apart() {
    let mut samples = Vec::new();
    // The first and the last touch the ends, so they may be cut off.
    for (hertz, seconds) in [(200.0, 0.1), (300.0, 0.2), (400.0, 0.3), (500.0, 0.1)] {
        samples.extend(tone(hertz, seconds));
        samples.extend(vec![0.0; RATE / 5]);
    }
    samples.truncate(samples.len() - RATE / 5);
    // A rest of 20 ms is part of the sound.
    samples[2 * RATE / 5..][..RATE / 50].fill(0.0);
    // A noise 30 dB quieter between the second and the third is no sound.
    for (at, sample) in tone(300.0, 0.05).iter().enumerate() {
        samples[RATE / 2 + RATE * 3 / 40 + at] = sample * 0.03;
    }
    let events = Clip::new(vec![samples]).events();
    let seconds: Vec<f32> = events.iter().map(Clip::seconds).collect();
    assert_eq!(seconds.len(), 2, "{seconds:?}");
    assert_near(seconds[0], 0.2, 0.02);
    assert_near(seconds[1], 0.3, 0.02);
}

#[test]
fn a_short_loop_holds_the_whole_fade() {
    let sound = wind(12.0);
    for tenths in 5..30 {
        let looped = sound.best_loop(tenths as f32 / 10.0);
        assert!(looped.is_none_or(|looped| looped.clip.seconds() >= 1.5));
    }
}
