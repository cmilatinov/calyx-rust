use super::*;
use crate::*;

const RECT: UiRect = UiRect {
    min: UiPoint { x: 10.0, y: 20.0 },
    max: UiPoint { x: 110.0, y: 60.0 },
};

fn mesh(command: PaintCommand) -> (Vec<UiPoint>, Vec<UiColor>, Vec<u32>) {
    match command {
        PaintCommand::ColorMesh {
            points,
            colors,
            indices,
        } => (points, colors, indices),
        _ => panic!("not a mesh"),
    }
}

/// The area the triangles cover.
fn area(points: &[UiPoint], indices: &[u32]) -> f32 {
    let triangles = indices.chunks(3).map(|corners| {
        let [a, b, c] = [0, 1, 2].map(|corner| points[corners[corner] as usize]);
        0.5 * ((b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y)).abs()
    });
    triangles.sum()
}

#[test]
fn a_gradient_fills_the_box_up_to_its_round_corners() {
    let grey = |place: UiPoint| UiColor::rgba((place.x * 255.0) as u8, 0, 0, 255);
    for radius in [0.0, 8.0, 100.0] {
        let shape = RoundedBox::new(RECT, radius);
        let round = 0.5_f32.min(radius / 40.0) * 40.0;
        let expected = 4000.0 - (4.0 - std::f32::consts::PI) * round * round;
        for command in [shape.gradient(8, 4, grey), shape.checkerboard(7.0)] {
            let (points, colors, indices) = mesh(command);
            assert_eq!(points.len(), colors.len());
            let covered = area(&points, &indices);
            assert!(
                (covered - expected).abs() < 0.005 * expected,
                "{covered} {expected}"
            );
        }
    }
}

#[test]
fn a_gradient_has_its_colors_at_the_ends() {
    let shape = RoundedBox::new(RECT, 0.0);
    let (points, colors, _) = mesh(shape.gradient(4, 1, |place| {
        UiColor::rgba((place.x * 200.0) as u8, 0, 0, 255)
    }));
    for (point, color) in points.iter().zip(colors) {
        assert!((f32::from(color.r) - (point.x - 10.0) * 2.0).abs() <= 1.0);
    }
}
