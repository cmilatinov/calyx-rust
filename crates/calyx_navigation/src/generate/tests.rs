use nalgebra_glm::{vec3, Vec3};

use super::*;
use crate::test_shapes::*;

#[test]
fn level_ground_ends_the_agents_radius_before_its_edge() {
    let mesh = generate(&[ground()]);
    let nearest = mesh.nearest_point(vec3(100.0, 0.0, 0.0)).unwrap();
    let edge = 10.0 - AGENT.radius;
    assert!((edge - 0.4..=edge + 0.2).contains(&nearest.x), "{nearest}");
    assert!(nearest.y.abs() < 0.2, "{nearest}");
}

#[test]
fn the_inside_of_a_convex_solid_is_not_ground() {
    let tall_block = block(vec3(0.0, 3.0, 0.0), vec3(3.0, 3.0, 3.0));
    let mesh = generate(&[ground(), tall_block.clone()]);
    let nearest = mesh.nearest_point(Vec3::zeros()).unwrap();
    assert!(nearest.x.abs().max(nearest.z.abs()) > 3.0, "{nearest}");

    let hollow = Shape {
        is_convex: false,
        ..tall_block
    };
    let mesh = generate(&[ground(), hollow]);
    let nearest = mesh.nearest_point(Vec3::zeros()).unwrap();
    assert!(nearest.magnitude() < 0.3, "{nearest}");
}

#[test]
fn a_solid_that_sticks_out_of_the_box_is_filled() {
    let mesh = generate(&[ground(), block(Vec3::zeros(), vec3(3.0, 50.0, 3.0))]);
    let nearest = mesh.nearest_point(Vec3::zeros()).unwrap();
    assert!(nearest.x.abs().max(nearest.z.abs()) > 3.0, "{nearest}");
}

#[test]
fn ground_high_up_in_a_tall_box_is_found() {
    let agent = Agent {
        radius: 0.1,
        ..AGENT
    };
    let cell_height = agent.radius / 6.0;
    let walk_box = |layers: f32| WalkBox {
        min: vec3(-2.0, 0.0, -2.0),
        max: vec3(2.0, layers * cell_height, 2.0),
    };
    let top = 29_000.0 * cell_height;
    let high_ground = block(vec3(0.0, top - 0.5, 0.0), vec3(1.0, 0.5, 1.0));
    let mesh = NavMesh::generate(&[high_ground], &walk_box(29_900.0), &agent).unwrap();
    let nearest = mesh.nearest_point(vec3(0.0, top, 0.0)).unwrap();
    assert!((nearest.y - top).abs() < 0.1, "{nearest}");
    let error = NavMesh::generate(&[], &walk_box(30_100.0), &agent).unwrap_err();
    assert!(
        matches!(error, GenerateError::BoxTooLarge { .. }),
        "{error}"
    );
}

#[test]
fn a_solid_far_larger_than_the_box_is_filled() {
    let mesh = generate(&[ground(), block(Vec3::zeros(), vec3(3.0, 1e5, 3.0))]);
    let nearest = mesh.nearest_point(Vec3::zeros()).unwrap();
    assert!(nearest.x.abs().max(nearest.z.abs()) > 3.0, "{nearest}");
    let deep_ground = block(vec3(0.0, -1e5, 0.0), vec3(5.0, 1e5, 5.0));
    let nearest = generate(&[deep_ground]).nearest_point(Vec3::zeros());
    assert!(nearest.unwrap().magnitude() < 0.3, "{nearest:?}");
}

#[test]
fn ground_under_a_low_ceiling_is_left_out() {
    let ground_under_ceiling = |height: f32| {
        let ceiling = block(vec3(0.0, height + 0.5, 0.0), vec3(4.0, 0.5, 4.0));
        let mesh = generate(&[ground(), ceiling]);
        let nearest = mesh.nearest_point(Vec3::zeros()).unwrap();
        nearest.magnitude() < 0.3
    };
    assert!(!ground_under_ceiling(AGENT.height - 0.4));
    assert!(ground_under_ceiling(AGENT.height + 0.5));
}

#[test]
fn a_slope_counts_up_to_the_steepest_one() {
    for (degrees, is_ground) in [(20.0, true), (30.0, true), (44.0, true), (50.0, false)] {
        let mesh = generate(&[slope(degrees)]);
        assert_eq!(!mesh.is_empty(), is_ground, "{degrees} degrees");
    }
}

#[test]
fn nothing_to_walk_on_gives_an_empty_mesh() {
    let outside = block(vec3(500.0, 0.0, 0.0), vec3(1.0, 1.0, 1.0));
    let too_small = block(Vec3::zeros(), vec3(0.3, 0.3, 0.3));
    for shapes in [
        vec![],
        vec![Shape::default()],
        vec![outside],
        vec![too_small],
    ] {
        assert!(generate(&shapes).is_empty(), "{shapes:?}");
    }
}

#[test]
fn the_order_of_the_shapes_does_not_matter() {
    let mut shapes = vec![
        ground(),
        block(vec3(2.0, 1.0, 0.0), vec3(0.5, 1.0, 4.0)),
        block(vec3(-3.0, 0.2, 1.0), vec3(1.5, 0.2, 1.5)),
        slope(20.0),
    ];
    let mesh = generate(&shapes);
    assert_eq!(mesh, generate(&shapes));
    shapes.reverse();
    assert_eq!(mesh, generate(&shapes));
}

#[test]
fn a_box_too_large_for_the_agent_is_an_error() {
    let large = WalkBox {
        min: vec3(-5000.0, -1.0, -5000.0),
        max: vec3(5000.0, 1.0, 5000.0),
    };
    let error = NavMesh::generate(&[ground()], &large, &AGENT).unwrap_err();
    assert!(
        matches!(error, GenerateError::BoxTooLarge { .. }),
        "{error}"
    );
}

#[test]
fn impossible_settings_are_errors() {
    let mut agents = [AGENT; 4];
    agents[0].radius = 0.0;
    agents[1].height = f32::NAN;
    agents[2].step_height = -1.0;
    agents[3].max_slope = std::f32::consts::FRAC_PI_2;
    for agent in agents {
        let error = NavMesh::generate(&[ground()], &WALK_BOX, &agent).unwrap_err();
        assert!(matches!(error, GenerateError::InvalidAgent), "{agent:?}");
    }
    let flat = WalkBox {
        max: vec3(10.0, WALK_BOX.min.y, 10.0),
        ..WALK_BOX
    };
    let error = NavMesh::generate(&[ground()], &flat, &AGENT).unwrap_err();
    assert!(matches!(error, GenerateError::InvalidBox), "{error}");
}

#[test]
fn a_low_step_does_not_cut_the_ground() {
    let is_crossed = |shape: Shape| {
        let mesh = generate(&[ground(), shape]);
        let path = mesh.find_path(vec3(-6.0, 0.0, 0.0), vec3(6.0, 0.0, 0.0));
        !path.unwrap().is_partial
    };
    // The grid's lines are a sixth apart, so an edge at 1 is right on one.
    for edge in [1.0, 1.05, 1.1] {
        let step = |height: f32| {
            let half = height / 2.0;
            block(vec3(0.0, half, 0.0), vec3(edge, half, 10.0))
        };
        assert!(is_crossed(step(0.1)), "{edge}");
        assert!(is_crossed(step(0.35)), "{edge}");
        assert!(!is_crossed(step(0.7)), "{edge}");
    }
    // Sides too steep to walk on, but low enough to step over.
    let bevelled = solid(std::array::from_fn(|index| {
        let side = |bit: usize| if index & bit == 0 { -1.0 } else { 1.0 };
        let (x, y) = if index & 2 == 0 {
            (1.4, -0.1)
        } else {
            (1.0, 0.3)
        };
        vec3(side(1) * x, y, side(4) * 10.0)
    }));
    assert!(is_crossed(bevelled));
}
