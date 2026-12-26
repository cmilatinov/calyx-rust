//! Shapes and an agent for the tests.

use nalgebra_glm::{vec3, Vec3};

use crate::{Agent, NavMesh, Shape, WalkBox};

pub(crate) const AGENT: Agent = Agent {
    radius: 0.5,
    height: 1.8,
    step_height: 0.4,
    max_slope: std::f32::consts::FRAC_PI_4,
};

pub(crate) const WALK_BOX: WalkBox = WalkBox {
    min: Vec3::new(-12.0, -2.0, -12.0),
    max: Vec3::new(12.0, 10.0, 12.0),
};

pub(crate) fn generate(shapes: &[Shape]) -> NavMesh {
    NavMesh::generate(shapes, &WALK_BOX, &AGENT).unwrap()
}

/// Level ground from -10 to 10 with its top at zero.
pub(crate) fn ground() -> Shape {
    block(vec3(0.0, -0.5, 0.0), vec3(10.0, 0.5, 10.0))
}

pub(crate) fn block(center: Vec3, half_extents: Vec3) -> Shape {
    solid(std::array::from_fn(|index| {
        let side = |bit: usize| if index & bit == 0 { -1.0 } else { 1.0 };
        center + vec3(side(1), side(2), side(4)).component_mul(&half_extents)
    }))
}

/// Ground 4 wide that rises along X from 0 to 4 at an angle.
pub(crate) fn slope(degrees: f32) -> Shape {
    ramp(4.0 * degrees.to_radians().tan())
}

/// A wedge 4 wide whose top rises along X from the ground at 0 to `height` at
/// 4.
pub(crate) fn ramp(height: f32) -> Shape {
    solid(std::array::from_fn(|index| {
        let x = if index & 1 == 0 { 0.0 } else { 4.0 };
        let y = if index & 2 == 0 {
            -0.5
        } else {
            x / 4.0 * height
        };
        vec3(x, y, if index & 4 == 0 { -2.0 } else { 2.0 })
    }))
}

/// Ground from -10 to 10 with a smooth mound in the middle, 1 high and 4 in
/// radius. All of it is flat enough to walk on.
pub(crate) fn mound() -> Shape {
    uneven(10.0, mound_height)
}

/// A square of ground from `-half` to `half` with a height at each place.
pub(crate) fn uneven(half: f32, height: fn(f32, f32) -> f32) -> Shape {
    let corner = |x: i32, z: i32| {
        let (x, z) = (x as f32 * half / 40.0, z as f32 * half / 40.0);
        vec3(x, height(x, z), z)
    };
    Shape {
        triangles: (-40..40)
            .flat_map(|x| (-40..40).map(move |z| (x, z)))
            .flat_map(|(x, z)| {
                let far = corner(x + 1, z + 1);
                [
                    [corner(x, z), corner(x, z + 1), far],
                    [corner(x, z), far, corner(x + 1, z)],
                ]
            })
            .collect(),
        is_convex: false,
    }
}

pub(crate) fn mound_height(x: f32, z: f32) -> f32 {
    let distance = (x.hypot(z) / 4.0).min(1.0);
    0.5 * (1.0 + (std::f32::consts::PI * distance).cos())
}

/// The corners in order: bit 0 is X, bit 1 is Y and bit 2 is Z.
pub(crate) fn solid(corners: [Vec3; 8]) -> Shape {
    let sides = [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ];
    Shape {
        triangles: sides
            .iter()
            .flat_map(|&[a, b, c, d]| [[a, b, c], [a, c, d]])
            .map(|triangle| triangle.map(|index| corners[index]))
            .collect(),
        is_convex: true,
    }
}
