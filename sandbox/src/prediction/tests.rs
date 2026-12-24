use super::Prediction;
use crate::match_snapshot::TankDrive;
use crate::tank_input::TankInput;
use nalgebra_glm::vec3;

fn input(number: u32) -> TankInput {
    TankInput {
        number,
        duration: 0.01,
        throttle: 1.0,
        steer: 0.0,
        aim_point: None,
        fire: false,
    }
}

fn at(x: f32) -> TankDrive {
    TankDrive {
        position: vec3(x, 0.0, 0.0),
        ..Default::default()
    }
}

/// Inputs 1 to 4, each of which drove the tank a metre along x.
fn four_metres() -> Prediction {
    let mut prediction = Prediction::default();
    assert_eq!(prediction.confirm(0, &at(0.0)), Some(Vec::new()));
    for number in 1..=4 {
        prediction.predicted(input(number), at(number as f32));
    }
    prediction
}

#[test]
fn a_right_prediction_is_left_alone() {
    let mut prediction = four_metres();
    assert_eq!(prediction.confirm(2, &at(2.0)), None);
    assert_eq!(prediction.confirm(2, &at(2.0)), None, "nothing new");
    assert_eq!(prediction.confirm(4, &at(4.0)), None);
}

#[test]
fn a_wrong_prediction_replays_the_unconfirmed_inputs_once() {
    let mut prediction = four_metres();
    let replay = prediction.confirm(2, &at(1.5)).unwrap();
    assert_eq!(replay, [input(3), input(4)]);
    for (index, input) in replay.into_iter().enumerate() {
        prediction.predicted(input, at(2.5 + index as f32));
    }
    assert_eq!(prediction.confirm(2, &at(1.5)), None);
    assert_eq!(prediction.confirm(3, &at(2.5)), None);

    // The host moved the tank without an input, as when it respawns.
    assert_eq!(prediction.confirm(3, &at(50.0)), Some(vec![input(4)]));
}

#[test]
fn a_shot_that_was_shown_is_not_shown_again() {
    let mut prediction = Prediction::default();
    prediction.shot(3);
    prediction.shot(24);
    prediction.shot(45);
    prediction.shot(66);
    // The host refused 3.
    assert_eq!(prediction.confirm_shot(24), Some(24));
    assert_eq!(prediction.confirm_shot(24), None, "once");
    // It fired this one an input later, and the next an input earlier.
    assert_eq!(prediction.confirm_shot(46), Some(45));
    assert_eq!(prediction.confirm_shot(65), Some(66));
    assert_eq!(prediction.confirm_shot(87), None, "not predicted here");
}
