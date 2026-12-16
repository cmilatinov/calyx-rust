use super::turn_towards;

#[test]
fn turret_turns_the_short_way_at_most_its_step() {
    use std::f32::consts::PI;
    assert!((turn_towards(0.0, 1.0, 0.25) - 0.25).abs() < 1e-6);
    assert!((turn_towards(0.0, 0.1, 0.25) - 0.1).abs() < 1e-6);
    // From just short of +pi to just past -pi is a small turn through pi.
    let turned = turn_towards(PI - 0.1, -PI + 0.1, 0.05);
    assert!((turned - (PI - 0.05)).abs() < 1e-5);
}
