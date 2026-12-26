use nalgebra_glm::vec3;

use crate::mesh::flat_cross;
use crate::test_shapes::*;
use crate::NavMesh;

#[test]
fn polygons_go_counter_clockwise_and_neighbors_share_an_edge() {
    let mesh = generate(&[ground(), block(vec3(0.0, 1.0, 0.0), vec3(1.0, 1.0, 5.0))]);
    let mut shared = 0;
    for (index, polygon) in mesh.polygons.iter().enumerate() {
        assert!(polygon.flat_area(&mesh.vertices) > 0.0);
        let count = polygon.corners.len();
        for edge in 0..count {
            let Some(neighbor) = polygon.neighbors[edge] else {
                continue;
            };
            shared += 1;
            let (a, b) = (polygon.corners[edge], polygon.corners[(edge + 1) % count]);
            let other = &mesh.polygons[usize::from(neighbor)];
            let count = other.corners.len();
            assert!((0..count).any(|edge| {
                other.neighbors[edge].map(usize::from) == Some(index)
                    && (other.corners[edge], other.corners[(edge + 1) % count]) == (b, a)
            }));
        }
    }
    assert!(shared > 0);
}

#[test]
fn a_reversed_polygon_keeps_its_neighbors_on_their_edges() {
    let mut polygon = super::Polygon {
        corners: vec![0, 1, 2, 3],
        neighbors: vec![Some(10), Some(11), Some(12), Some(13)],
        ground: Vec::new(),
    };
    polygon.reverse();
    assert_eq!(polygon.corners, [3, 2, 1, 0]);
    // The edges are now 3-2, 2-1, 1-0 and 0-3.
    assert_eq!(polygon.neighbors, [Some(12), Some(11), Some(10), Some(13)]);
}

#[test]
fn the_nearest_point_is_straight_below_a_point_over_a_slope() {
    let mesh = generate(&[ramp(1.0)]);
    let point = mesh.nearest_point(vec3(2.0, 1.5, 0.0)).unwrap();
    assert_eq!((point.x, point.z), (2.0, 0.0));
    assert!((point.y - 0.5).abs() < 0.25, "{point}");
}

#[test]
fn the_mesh_follows_ground_that_rises_inside_a_polygon() {
    let mesh = generate(&[mound()]);
    for x in -30..=30 {
        for z in -30..=30 {
            let (x, z) = (x as f32 * 0.3, z as f32 * 0.3);
            let ground = vec3(x, mound_height(x, z), z);
            let point = mesh.nearest_point(ground).unwrap();
            assert!((point - ground).norm() < 0.3, "{point} for {ground}");
        }
    }
}

#[test]
fn flat_cross_is_positive_to_the_left() {
    let origin = vec3(0.0, 0.0, 0.0);
    assert!(flat_cross(origin, vec3(1.0, 5.0, 0.0), vec3(0.0, -3.0, 1.0)) > 0.0);
}

#[test]
fn bytes_hold_the_whole_mesh() {
    let mesh = generate(&[mound(), block(vec3(3.0, 1.0, 0.0), vec3(1.0, 1.0, 2.0))]);
    assert!(!mesh.is_empty());
    let bytes = mesh.to_bytes();
    assert_eq!(NavMesh::from_bytes(&bytes).unwrap(), mesh);
    assert!(NavMesh::from_bytes(&bytes[..bytes.len() / 2]).is_err());
}
