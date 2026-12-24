use super::{MatchSnapshot, SnapshotHistory, TankSnapshot, SHOWN_DELAY, SNAPSHOT_PERIOD};
use nalgebra::UnitQuaternion;
use nalgebra_glm::vec3;

const PLAYER: u64 = 7;
const FRAME: f32 = 1.0 / 100.0;

/// Snapshot `index`, of a tank that drives along x at 5 m/s and loses a
/// point of health each snapshot.
fn snapshot(index: usize) -> MatchSnapshot {
    let time = 100.0 + index as f64 * f64::from(SNAPSHOT_PERIOD);
    MatchSnapshot {
        time,
        game: None,
        rules: None,
        tanks: vec![TankSnapshot {
            player: PLAYER,
            last_input: index as u32,
            position: vec3((time - 100.0) as f32 * 5.0, 0.0, 0.0),
            rotation: UnitQuaternion::identity(),
            turret: UnitQuaternion::identity(),
            speed: 5.0,
            ammo: 6,
            fire_cooldown_remaining: 0.0,
            reload_remaining: 0.0,
            health: 100.0 - index as f32,
            dead: false,
            alive: true,
            respawn_remaining: 0.0,
            invulnerability_remaining: 0.0,
            kills: 0,
            deaths: 0,
            assists: 0,
            score: 0,
        }],
    }
}

/// Where the tank is shown in each frame while `arriving(frame)` arrive.
fn shown(frames: usize, arriving: impl Fn(usize) -> Vec<usize>) -> Vec<f32> {
    let mut history = SnapshotHistory::default();
    (0..frames)
        .map(|frame| {
            for index in arriving(frame) {
                history.add(snapshot(index));
            }
            history.advance(FRAME);
            history.tank(PLAYER).unwrap().position.x
        })
        .collect()
}

/// Asserts that a tank moves on by the same distance in every frame.
fn assert_smooth(places: &[f32]) {
    for pair in places.windows(2) {
        let step = pair[1] - pair[0];
        assert!((step - 5.0 * FRAME).abs() < 0.01, "{step} in {places:?}");
    }
}

#[test]
fn a_tank_moves_smoothly_between_snapshots() {
    let places = shown(100, |frame| {
        (frame % 5 == 0).then_some(frame / 5).into_iter().collect()
    });
    assert_smooth(&places[12..]);
    let end = 5.0 * (1.0 - SHOWN_DELAY as f32);
    assert!((places[99] - end).abs() < 0.05, "{} for {end}", places[99]);
}

#[test]
fn a_lost_or_late_snapshot_is_replaced_by_the_next() {
    // Snapshot 8 never arrives, and 12 only after 13.
    let places = shown(100, |frame| {
        if frame % 5 != 0 {
            return Vec::new();
        }
        match frame / 5 {
            8 | 12 => Vec::new(),
            13 => vec![13, 12],
            index => vec![index],
        }
    });
    assert_smooth(&places[12..]);

    let mut history = SnapshotHistory::default();
    assert!(history.add(snapshot(1)));
    assert!(history.add(snapshot(3)));
    assert!(!history.add(snapshot(2)), "it came late");
    assert!(!history.add(snapshot(3)), "it came twice");
    assert_eq!(history.newest(), Some(&snapshot(3)));
}

#[test]
fn a_tank_waits_at_the_newest_snapshot_when_no_more_arrive() {
    let places = shown(100, |frame| {
        (frame % 5 == 0 && frame <= 50)
            .then_some(frame / 5)
            .into_iter()
            .collect()
    });
    assert_eq!(places[99], snapshot(10).tanks[0].position.x);
}

#[test]
fn a_respawned_tank_does_not_slide_to_its_spawn_point() {
    let mut history = SnapshotHistory::default();
    let mut moved = snapshot(1);
    moved.tanks[0].position.x = 40.0;
    history.add(snapshot(0));
    history.add(moved);
    let mut places = Vec::new();
    for _ in 0..30 {
        history.advance(FRAME);
        places.push(history.tank(PLAYER).unwrap().position.x);
    }
    assert!(places.iter().all(|x| *x == 0.0 || *x == 40.0), "{places:?}");
    assert_eq!(places.last(), Some(&40.0));
}

#[test]
fn a_tank_that_catches_up_on_late_inputs_does_not_jump() {
    // The host drove it a quarter of a second further, at 7 m/s, at once.
    let mut history = SnapshotHistory::default();
    let mut caught_up = snapshot(1);
    caught_up.tanks[0].position.x = 0.3 * 7.0;
    history.add(snapshot(0));
    history.add(caught_up);
    let mut places = Vec::new();
    for _ in 0..30 {
        history.advance(FRAME);
        places.push(history.tank(PLAYER).unwrap().position.x);
    }
    let furthest = places.windows(2).map(|pair| pair[1] - pair[0]);
    let furthest = furthest.fold(0.0, f32::max);
    assert!(furthest < 0.5, "{furthest} in {places:?}");
    assert_eq!(places.last(), Some(&(0.3 * 7.0)));
}
