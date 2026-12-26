use super::*;
use nalgebra_glm::{scaling, translation, vec3};

/// A view 90 degrees high from the origin, where an object of radius `r` at distance `d` covers
/// `r / d` of the height.
fn square_view() -> LodView {
    let camera = Camera::new(1.0, 90f32.to_radians(), 0.1, 1000.0);
    LodView::new(&camera, &Transform::default())
}

fn at(distance: f32) -> [[f32; 4]; 4] {
    translation(&vec3(0.0, 0.0, distance)).into()
}

const UNIT: (Vec3, f32) = (Vec3::new(0.0, 0.0, 0.0), 1.0);

#[test]
fn each_level_starts_at_half_the_height_of_the_one_before() {
    let view = square_view();
    let levels = [0.0, 3.9, 4.1, 7.9, 8.1, 15.9, 16.1, 900.0]
        .map(|distance| view.level(&at(distance), UNIT, 3));
    assert_eq!(levels, [0, 0, 1, 1, 2, 2, 3, 3]);
    assert_eq!(view.level(&at(900.0), UNIT, 1), 1, "there is no further");
}

#[test]
fn the_size_follows_the_objects_scale_and_the_place_of_its_sphere() {
    let view = square_view();
    let doubled = translation(&vec3(0.0, 0.0, 6.0)) * scaling(&vec3(0.5, 2.0, 1.0));
    assert_eq!(view.level(&at(6.0), UNIT, 3), 1);
    assert_eq!(view.level(&doubled.into(), UNIT, 3), 0);
    let nearer = (vec3(0.0, 0.0, -3.0), 1.0);
    assert_eq!(view.level(&at(6.0), nearer, 3), 0);
}

#[test]
fn an_object_behind_the_camera_has_the_level_of_one_as_far_ahead() {
    let view = square_view();
    assert_eq!(
        view.level(&at(-6.0), UNIT, 3),
        view.level(&at(6.0), UNIT, 3)
    );
}

#[test]
fn an_orthographic_view_picks_the_same_level_at_any_distance() {
    let camera = Camera {
        projection: nalgebra_glm::ortho_lh(-5.0, 5.0, -5.0, 5.0, 0.1, 1000.0),
        ..Default::default()
    };
    let view = LodView::new(&camera, &Transform::default());
    // One fifth of the height.
    assert_eq!([1.0, 500.0].map(|z| view.level(&at(z), UNIT, 3)), [1, 1]);
}
