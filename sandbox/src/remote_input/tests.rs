use super::{ComponentRemoteTank, JITTER_ALLOWANCE, SHORTEST_STEP};
use crate::tank_input::TankInput;

const FRAME: f32 = 1.0 / 60.0;

fn frame_input() -> TankInput {
    TankInput {
        number: 0,
        duration: FRAME,
        throttle: 1.0,
        steer: 0.0,
        aim_point: None,
        fire: false,
    }
}

/// The time `remote` is given over `frames` host frames in each of which
/// `per_frame` inputs arrive.
fn admitted(remote: &mut ComponentRemoteTank, frames: usize, per_frame: usize) -> f32 {
    (0..frames)
        .flat_map(|_| remote.admit(vec![frame_input(); per_frame], FRAME))
        .map(|input| input.duration)
        .sum()
}

#[test]
fn inputs_for_more_time_than_passed_are_not_simulated() {
    let mut remote = ComponentRemoteTank::default();
    let second = admitted(&mut remote, 60, 3);
    assert!((second - 1.0).abs() < 1e-3, "{second}");

    // Waiting first gains no more than the allowance.
    assert_eq!(admitted(&mut remote, 600, 0), 0.0);
    let second = admitted(&mut remote, 60, 3);
    assert!(
        (second - 1.0 - JITTER_ALLOWANCE).abs() < FRAME + 1e-3,
        "{second}"
    );

    // One input that claims it all at once gains no more either.
    let claim = TankInput {
        duration: 1000.0,
        ..frame_input()
    };
    let given: f32 = remote
        .admit([claim, claim], FRAME)
        .iter()
        .map(|input| input.duration)
        .sum();
    assert!(given <= JITTER_ALLOWANCE + FRAME + 1e-3, "{given}");
}

#[test]
fn inputs_held_up_on_their_way_are_all_simulated() {
    let mut remote = ComponentRemoteTank::default();
    // Six frames of silence, then all seven at once.
    assert_eq!(admitted(&mut remote, 6, 0), 0.0);
    let caught_up = admitted(&mut remote, 1, 7);
    assert!((caught_up - 7.0 * FRAME).abs() < 1e-4, "{caught_up}");

    // A slow frame on the host brings all the inputs sent meanwhile.
    let mut remote = ComponentRemoteTank::default();
    let given: f32 = remote
        .admit(vec![frame_input(); 60], 1.0)
        .iter()
        .map(|input| input.duration)
        .sum();
    assert!((given - 1.0).abs() < 1e-3, "{given}");
}

#[test]
fn a_flood_of_tiny_inputs_costs_the_host_a_limited_number_of_steps() {
    let mut remote = ComponentRemoteTank::default();
    let tiny = TankInput {
        duration: 1e-30,
        ..frame_input()
    };
    let steps = remote.admit(vec![tiny; 4096], FRAME).len();
    assert!(steps <= (FRAME / SHORTEST_STEP) as usize + 1, "{steps}");
    assert!(remote.admit([frame_input()], 0.0).is_empty());
}
