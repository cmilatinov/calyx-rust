use super::*;

const FRAME: f64 = 1.0 / 144.0;
const TICK: f64 = 1.0 / 30.0;
const DELAY: f64 = 3.0 * TICK;

/// Shows a peer that moves at 1 m/s and sends its place every frame, in a
/// packet per tick that takes `latency` at that time and up to `jitter` seconds longer.
/// Its clock is `ahead` of this one. Returns what each frame after the
/// first second shows, less what the peer's place is then.
fn shown(latency: impl Fn(f64) -> f64, jitter: f64, ahead: f64) -> Vec<f64> {
    let mut playback = Playback::default();
    let mut packets = Vec::new();
    for tick in 0..300 {
        let sent = f64::from(tick) * TICK;
        let late = jitter * f64::from(tick * 7 % 10) / 10.0;
        let places = (0..5).map(|frame| sent - f64::from(frame) * FRAME);
        packets.push((sent + latency(sent) + late, places.collect::<Vec<_>>()));
    }
    let mut packets = packets.into_iter().peekable();
    let mut behind = Vec::new();
    for frame in 0..1200 {
        // This peer reads its packets once a tick too.
        let now = f64::from(frame) * FRAME;
        let read = (now / TICK).floor() * TICK;
        while let Some((_, places)) = packets.next_if(|(arrives, _)| *arrives <= read) {
            for place in places {
                playback.receive(place + ahead, now, place as f32);
            }
        }
        let place = playback.value(now, DELAY, true);
        if frame >= 144 {
            behind.push(now - f64::from(place.unwrap()));
        }
    }
    behind
}

/// The most that two frames after each other are apart from how far the peer went
/// between them, as a share of that.
fn unevenness(behind: &[f64]) -> f64 {
    let uneven = behind
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs() / FRAME);
    uneven.fold(0.0, f64::max)
}

#[test]
fn it_shows_an_even_motion_at_any_latency() {
    for (latency, jitter, ahead) in [(0.0, 0.0, 0.0), (0.04, 0.02, 300.0), (0.15, 0.03, -300.0)] {
        let behind = shown(|_| latency, jitter, ahead);
        let uneven = unevenness(&behind);
        assert!(uneven < 0.11, "{uneven} of a frame at {latency} s");
        let most = behind.iter().copied().fold(0.0, f64::max);
        let limit = latency + jitter + DELAY + TICK;
        assert!(most < limit, "{most} s behind at {latency} s");
    }
}

#[test]
fn the_motion_is_even_again_soon_after_the_latency_changed() {
    for (before, after) in [(0.04, 0.16), (0.16, 0.04)] {
        let latency = |sent: f64| if sent < 3.0 { before } else { after };
        let behind = shown(latency, 0.01, 0.0);
        // Two windows and the catching up later. The first second is left out.
        let settled = &behind[(5.5 / FRAME) as usize..];
        let uneven = unevenness(settled);
        assert!(
            uneven < 0.11,
            "{uneven} of a frame from {before} to {after}"
        );
        let most = settled.iter().copied().fold(0.0, f64::max);
        let limit = after + 0.01 + DELAY + TICK;
        assert!(most < limit, "{most} s behind from {before} to {after}");
    }
}

#[test]
fn a_seed_shows_until_the_first_sample() {
    let mut playback = Playback::default();
    assert_eq!(playback.value(9.0, DELAY, true), None);
    playback.seed(1.0f32);
    assert_eq!(playback.value(9.0, DELAY, true), Some(1.0));
    playback.receive(700.0, 9.0, 2.0);
    playback.seed(1.0);
    assert_eq!(playback.value(9.0, DELAY, true), Some(2.0));
}

#[test]
fn samples_play_in_the_order_they_were_sent() {
    let mut playback = Playback::default();
    for (sent, value) in [(0.0, 0.0f32), (0.2, 2.0), (0.1, 1.0), (0.2, 2.0)] {
        playback.receive(sent, 0.2, value);
    }
    // The fastest of them took no time.
    playback.shown = Some((0.0, 0.0));
    let mut at = |now| playback.value(now, 0.0, true).unwrap();
    for (now, value) in [(0.05, 0.5), (0.15, 1.5), (0.2, 2.0), (0.5, 2.0)] {
        assert!((at(now) - value).abs() < 0.02, "{} at {now}", at(now));
    }
}

#[test]
fn it_knows_how_far_behind_it_is() {
    let mut playback = Playback::default();
    playback.seed(0.0f32);
    playback.value(9.0, DELAY, true);
    assert_eq!(playback.behind(), None, "nothing came yet");
    // Nobody knows the 0.2 seconds that each sample takes.
    let sent = |tick: u32| f64::from(tick) * TICK;
    for tick in 0..=30 {
        playback.receive(sent(tick), sent(tick) + 0.2, 0.0);
        playback.value(sent(tick) + 0.2, DELAY, true);
    }
    let behind = |playback: &Playback<f32>| playback.behind().unwrap();
    assert!((behind(&playback) - DELAY).abs() < 0.001);
    // It may rest there for as long as it takes to the next reminder.
    let mut at = |now: f64| {
        playback.value(now + 0.2, DELAY, true);
        behind(&playback)
    };
    assert!((at(sent(30) + 0.5) - DELAY).abs() < 0.001);
    // After that its samples are lost.
    assert!((at(sent(30) + 1.5) - 1.5).abs() < 0.001);
}

/// Shows a peer that moves at 1 m/s and sends its place in every tick, which takes
/// `takes` seconds there. Returns when each frame is and what it shows.
fn shown_by_ticks(ticks: u32, takes: impl Fn(u32) -> f64) -> Vec<(f64, f64)> {
    let mut playback = Playback::default();
    let mut samples: Vec<_> = (0..ticks)
        .map(|tick| (f64::from(tick) * TICK, takes(tick)))
        .map(|(sent, takes)| (sent + takes, sent))
        .collect();
    samples.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut samples = samples.into_iter().peekable();
    let mut shown = Vec::new();
    for frame in 0..(f64::from(ticks) * TICK / FRAME) as u32 {
        let now = f64::from(frame) * FRAME;
        while let Some((_, sent)) = samples.next_if(|(arrives, _)| *arrives <= now) {
            playback.receive(sent, now, sent as f32);
        }
        if let Some(place) = playback.value(now, DELAY, true) {
            shown.push((now, f64::from(place)));
        }
    }
    shown
}

/// The furthest that it goes back and on from one frame to the next.
fn jumps(shown: &[(f64, f64)]) -> (f64, f64) {
    let steps = shown.windows(2).map(|pair| pair[1].1 - pair[0].1);
    steps.fold((0.0, 0.0), |(back, on), step| {
        (f64::max(back, -step), f64::max(on, step))
    })
}

#[test]
fn a_single_late_sample_changes_nothing() {
    let late = |tick| if tick % 20 == 10 { 0.45 } else { 0.05 };
    let (back, on) = jumps(&shown_by_ticks(120, late));
    assert_eq!(back, 0.0);
    assert!(on < 0.02, "it jumps {on} m ahead");
}

#[test]
fn samples_that_overtake_each_other_play_in_order() {
    let swapped = |tick| if tick % 2 == 0 { 0.09 } else { 0.05 };
    let (back, on) = jumps(&shown_by_ticks(120, swapped));
    assert_eq!(back, 0.0);
    assert!(on < 0.02, "it jumps {on} m ahead");
}

#[test]
fn it_follows_a_route_that_takes_longer_for_good() {
    let shown = shown_by_ticks(240, |tick| if tick < 100 { 0.05 } else { 0.55 });
    let (back, _) = jumps(&shown);
    assert_eq!(back, 0.0);
    let (now, place) = shown[shown.len() - 1];
    let behind = now - place;
    assert!((0.6..0.7).contains(&behind), "{behind} s behind");
}

#[test]
fn it_catches_up_after_nothing_came_for_a_while() {
    // What was sent meanwhile is lost.
    let cut = |tick| {
        if (90..150).contains(&tick) {
            99.0
        } else {
            0.05
        }
    };
    let shown = shown_by_ticks(240, cut);
    assert_eq!(jumps(&shown).0, 0.0);
    let (now, place) = shown[shown.len() - 1];
    assert!(now - place < 0.2, "{} s behind", now - place);
}

#[test]
fn a_clock_that_was_set_back_is_followed() {
    let mut playback = Playback::default();
    for tick in 0..30 {
        let sent = 700.0 + f64::from(tick) * TICK;
        playback.receive(sent, f64::from(tick) * TICK, 0.0f32);
    }
    assert_eq!(playback.restarts(), 0);
    for tick in 0..10 {
        let sent = f64::from(tick) * TICK;
        playback.receive(sent, 1.0 + sent, 5.0);
    }
    assert_eq!(playback.restarts(), 1);
    assert_eq!(playback.value(1.3, DELAY, true), Some(5.0));
}

#[test]
fn it_finds_the_peer_again_after_a_pause() {
    let mut playback = Playback::default();
    playback.receive(5.0, 5.0, 0.0f32);
    // The peer's clock stood still for ten seconds, then went on.
    for frame in 1..60 {
        let time = 5.0 + f64::from(frame) * FRAME;
        playback.receive(time, time + 10.0, frame as f32);
    }
    let now = 15.0 + 59.0 * FRAME;
    let shown = playback.value(now, 10.0 * FRAME, true).unwrap();
    assert!((shown - 49.0).abs() < 0.5, "{shown}");
}
