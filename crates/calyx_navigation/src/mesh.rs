//! The mesh: convex polygons that know their neighbours.

use nalgebra_glm::{vec3, Vec3};
use rerecast::{CompactHeightfield, PolygonNavmesh};
use serde::{Deserialize, Serialize};

use crate::{ground, Agent};

/// The ground an agent of one size can walk on, as convex polygons.
///
/// Its points are where the agent's centre can stand, so the mesh ends the
/// agent's radius before a wall. Their heights are close to the ground's and
/// not exact.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NavMesh {
    pub(crate) vertices: Vec<Vec3>,
    pub(crate) polygons: Vec<Polygon>,
    /// How far a target can be from the mesh and still count as reached.
    pub(crate) reach: Reach,
}

/// The bytes are not a mesh's.
#[derive(Debug, thiserror::Error)]
#[error("it is not a navigation mesh: {0}")]
pub struct DecodeError(#[from] bincode::error::DecodeError);

/// Distances along the ground and up or down.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Reach {
    pub(crate) flat: f32,
    pub(crate) vertical: f32,
}

/// A convex polygon. Seen from above, with X to the right and Z up, its
/// corners go counter-clockwise.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Polygon {
    /// Indices of its corners.
    pub(crate) corners: Vec<u16>,
    /// The polygon across the edge from each corner to the next.
    pub(crate) neighbors: Vec<Option<u16>>,
    /// Triangles that cover it and follow the ground, which the corners alone
    /// do not: between them the ground can rise and fall. They go
    /// counter-clockwise too.
    pub(crate) ground: Vec<[Vec3; 3]>,
}

/// A point on the mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MeshPoint {
    pub(crate) polygon: usize,
    pub(crate) position: Vec3,
}

impl NavMesh {
    pub(crate) fn empty(agent: &Agent) -> Self {
        Self {
            vertices: Vec::new(),
            polygons: Vec::new(),
            reach: Reach {
                // At the foot of a wall the mesh is one radius away, and up
                // to another one for the grid's cells and straightened edges.
                flat: agent.radius * 2.0,
                // Higher or lower ground is a step the agent cannot take. The
                // addition is for the grid's cells.
                vertical: agent.step_height + agent.radius / 3.0,
            },
        }
    }

    pub(crate) fn from_recast(
        mesh: &PolygonNavmesh,
        field: &CompactHeightfield,
        agent: &Agent,
    ) -> Self {
        let min = mesh.aabb.min;
        let vertices: Vec<_> = mesh
            .vertices
            .iter()
            .map(|vertex| {
                vec3(
                    min.x + f32::from(vertex.x) * mesh.cell_size,
                    min.y + f32::from(vertex.y) * mesh.cell_height,
                    min.z + f32::from(vertex.z) * mesh.cell_size,
                )
            })
            .collect();
        let stride = usize::from(mesh.max_vertices_per_polygon);
        let polygons = mesh
            .polygons
            .chunks_exact(stride)
            .zip(mesh.polygon_neighbors.chunks_exact(stride))
            .zip(&mesh.regions)
            .take(mesh.polygon_count())
            .map(|((corners, neighbors), &region)| {
                let count = corners
                    .iter()
                    .position(|&corner| corner == PolygonNavmesh::NO_INDEX)
                    .unwrap_or(stride);
                let mut polygon = Polygon {
                    corners: corners[..count].to_vec(),
                    neighbors: neighbors[..count]
                        .iter()
                        .map(|&neighbor| {
                            (usize::from(neighbor) < mesh.polygon_count()).then_some(neighbor)
                        })
                        .collect(),
                    ground: Vec::new(),
                };
                if polygon.flat_area(&vertices) < 0.0 {
                    polygon.reverse();
                }
                let corners: Vec<_> = polygon
                    .corners
                    .iter()
                    .map(|&corner| vertices[usize::from(corner)])
                    .collect();
                polygon.ground = ground::triangles(&corners, field, region);
                polygon
            })
            .collect();
        Self {
            vertices,
            polygons,
            ..Self::empty(agent)
        }
    }

    /// The mesh as bytes, which [`Self::from_bytes`] reads.
    pub fn to_bytes(&self) -> Vec<u8> {
        bincode::serde::encode_to_vec(self, bincode::config::standard())
            .expect("a mesh is plain numbers")
    }

    /// The mesh that [`Self::to_bytes`] of the same engine version wrote.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, DecodeError> {
        let (mesh, _) = bincode::serde::decode_from_slice(bytes, bincode::config::standard())?;
        Ok(mesh)
    }

    /// Whether there is no ground to walk on.
    pub fn is_empty(&self) -> bool {
        self.polygons.is_empty()
    }

    /// The corners of each polygon, in order around it.
    pub fn polygons(&self) -> impl Iterator<Item = impl Iterator<Item = Vec3> + '_> + '_ {
        self.polygons
            .iter()
            .map(|polygon| polygon.corners.iter().map(|&corner| self.vertex(corner)))
    }

    /// Triangles that cover the mesh and follow the ground, which the polygons
    /// do only at their corners.
    pub fn ground(&self) -> impl Iterator<Item = [Vec3; 3]> + '_ {
        self.polygons
            .iter()
            .flat_map(|polygon| polygon.ground.iter().copied())
    }

    /// The point of the mesh nearest to `point`, or `None` when it is empty.
    pub fn nearest_point(&self, point: Vec3) -> Option<Vec3> {
        self.nearest(point, 0..self.polygons.len())
            .map(|nearest| nearest.position)
    }

    pub(crate) fn vertex(&self, index: u16) -> Vec3 {
        self.vertices[usize::from(index)]
    }

    /// The nearest point to `point` on any of `polygons`.
    pub(crate) fn nearest(
        &self,
        point: Vec3,
        polygons: impl IntoIterator<Item = usize>,
    ) -> Option<MeshPoint> {
        polygons
            .into_iter()
            .map(|polygon| MeshPoint {
                polygon,
                position: self.nearest_on(polygon, point),
            })
            .min_by(|a, b| {
                let distance = |of: &MeshPoint| (of.position - point).norm_squared();
                distance(a).total_cmp(&distance(b))
            })
    }

    /// The point of a polygon straight above or below `point`, or else the
    /// nearest one on the edges of its triangles.
    fn nearest_on(&self, polygon: usize, point: Vec3) -> Vec3 {
        let Polygon {
            corners, ground, ..
        } = &self.polygons[polygon];
        if let Some(height) = ground
            .iter()
            .find_map(|&triangle| height_in_triangle(triangle, point))
        {
            return vec3(point.x, height, point.z);
        }
        ground
            .iter()
            .flat_map(|&[a, b, c]| [(a, b), (b, c), (c, a)])
            .map(|(a, b)| nearest_on_segment(a, b, point))
            .min_by(|a, b| {
                (a - point)
                    .norm_squared()
                    .total_cmp(&(b - point).norm_squared())
            })
            .unwrap_or_else(|| self.vertex(corners[0]))
    }
}

impl Polygon {
    /// Twice the area seen from above, negative when the corners go clockwise.
    fn flat_area(&self, vertices: &[Vec3]) -> f32 {
        let vertex = |index: usize| vertices[usize::from(self.corners[index])];
        (1..self.corners.len().saturating_sub(1))
            .map(|index| flat_cross(vertex(0), vertex(index), vertex(index + 1)))
            .sum()
    }

    fn reverse(&mut self) {
        self.corners.reverse();
        // The edge from corner i to i + 1 now runs from corner n - 2 - i.
        self.neighbors.reverse();
        self.neighbors.rotate_left(1);
    }
}

/// Which side of the line from `a` to `b` the point `c` is on, seen from above
/// with X to the right and Z up: positive to the left, and twice the area of
/// the triangle.
pub(crate) fn flat_cross(a: Vec3, b: Vec3, c: Vec3) -> f32 {
    (b.x - a.x) * (c.z - a.z) - (b.z - a.z) * (c.x - a.x)
}

pub(crate) fn nearest_on_segment(a: Vec3, b: Vec3, point: Vec3) -> Vec3 {
    let along = b - a;
    let length_squared = along.norm_squared();
    if length_squared <= f32::EPSILON {
        return a;
    }
    a + along * ((point - a).dot(&along) / length_squared).clamp(0.0, 1.0)
}

/// The height of a counter-clockwise triangle at `point`, if the point is over
/// or under it.
pub(crate) fn height_in_triangle([a, b, c]: [Vec3; 3], point: Vec3) -> Option<f32> {
    let area = flat_cross(a, b, c);
    if area <= f32::EPSILON {
        return None;
    }
    let weights = [
        flat_cross(b, c, point) / area,
        flat_cross(c, a, point) / area,
        flat_cross(a, b, point) / area,
    ];
    // A point on the edge of two triangles must be inside one of them.
    weights
        .iter()
        .all(|&weight| weight >= -1e-5)
        .then(|| weights[0] * a.y + weights[1] * b.y + weights[2] * c.y)
}

#[cfg(test)]
mod tests;
