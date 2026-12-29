use super::*;
use nalgebra::UnitQuaternion;
use nalgebra_glm::Vec3;

#[test]
fn what_physics_holds_in_place_stays_where_it_is() {
    let at = |along: f32, turned: f32| {
        let place = Vec3::new(12.3 + along, -0.0542, 97.6);
        let turned = UnitQuaternion::from_euler_angles(0.3, 1.2 + turned, -0.7);
        Transform::from_components(place, turned, Vec3::repeat(1.0))
    };
    assert!(looks_like(&at(0.0, 0.0), &at(0.000_01, 0.000_01)));
    assert!(!looks_like(&at(0.0, 0.0), &at(0.002, 0.0)));
    assert!(!looks_like(&at(0.0, 0.0), &at(0.0, 0.002)));
}
