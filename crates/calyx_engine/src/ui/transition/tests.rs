use super::*;

const EASINGS: [Easing; 4] = [
    Easing::Linear,
    Easing::EaseIn,
    Easing::EaseOut,
    Easing::EaseInOut,
];

#[test]
fn every_easing_starts_at_zero_ends_at_one_and_never_goes_back() {
    for easing in EASINGS {
        assert_eq!(easing.apply(0.0), 0.0, "{easing:?}");
        assert_eq!(easing.apply(1.0), 1.0, "{easing:?}");
        assert_eq!(easing.apply(-1.0), 0.0, "{easing:?}");
        assert_eq!(easing.apply(2.0), 1.0, "{easing:?}");
        let steps = (0..=20).map(|step| easing.apply(step as f32 / 20.0));
        assert!(steps.is_sorted(), "{easing:?}");
    }
}

#[test]
fn each_easing_has_its_own_middle() {
    let middles = EASINGS.map(|easing| easing.apply(0.5));
    assert_eq!(middles, [0.5, 0.125, 0.875, 0.5]);
    assert!(Easing::EaseInOut.apply(0.25) < 0.25);
}

#[test]
fn a_change_without_a_positive_duration_is_over_at_once() {
    for duration in [0.0, -1.0, f32::NAN] {
        let transition = Transition::new(duration, Easing::Linear);
        assert_eq!(transition.progress(0.0), None, "{duration}");
    }
    let transition = Transition::new(2.0, Easing::Linear);
    assert_eq!(transition.progress(0.0), Some(0.0));
    assert_eq!(transition.progress(1.0), Some(0.5));
    assert_eq!(transition.progress(2.0), None);
}
