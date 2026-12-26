//! Finding a [`Path`]: A* over the polygons, then a funnel through the edges
//! it crosses.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use nalgebra_glm::Vec3;

use crate::mesh::{flat_cross, nearest_on_segment, MeshPoint};
use crate::NavMesh;

/// The way from one point of a [`NavMesh`] to another.
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    /// Where it starts, turns and ends. Seen from above, the way between two
    /// points is straight and stays on the mesh. On uneven ground it runs
    /// above or below the line between them.
    pub points: Vec<Vec3>,
    /// Whether it ends short of the target, at the reachable point nearest to
    /// it.
    pub is_partial: bool,
}

impl NavMesh {
    /// A path from `start` to `target`, or `None` when the mesh is empty.
    /// Both move to the nearest point of the mesh first. The target should be on
    /// the ground: one further above it than a step cannot be reached.
    ///
    /// The path is as short as the edges it crosses allow. Another choice of
    /// edges can be slightly shorter.
    pub fn find_path(&self, start: Vec3, target: Vec3) -> Option<Path> {
        let all = || 0..self.polygons.len();
        let start = self.nearest(start, all())?;
        let mut end = self.nearest(target, all())?;
        let connected = self.connected_to(start.polygon);
        let is_connected = connected[end.polygon];
        if !is_connected {
            end = self.nearest(target, all().filter(|&polygon| connected[polygon]))?;
        }
        let away = end.position - target;
        let is_near =
            away.x.hypot(away.z) <= self.reach.flat && away.y.abs() <= self.reach.vertical;
        Some(Path {
            points: funnel(start.position, end.position, &self.search(start, end)),
            is_partial: !(is_connected && is_near),
        })
    }

    /// Which polygons can be reached from `polygon`.
    fn connected_to(&self, polygon: usize) -> Vec<bool> {
        let mut connected = vec![false; self.polygons.len()];
        connected[polygon] = true;
        let mut open = vec![polygon];
        while let Some(polygon) = open.pop() {
            for neighbor in self.polygons[polygon].neighbors.iter().flatten() {
                let neighbor = usize::from(*neighbor);
                if !std::mem::replace(&mut connected[neighbor], true) {
                    open.push(neighbor);
                }
            }
        }
        connected
    }

    /// The edges to cross from `start` to `end`, which must be connected,
    /// each as its right and left end.
    ///
    /// The search goes from edge to edge. It tries three points on each: both
    /// ends, where a path turns around a corner, and where the straight line
    /// to the end crosses it.
    fn search(&self, start: MeshPoint, end: MeshPoint) -> Vec<(Vec3, Vec3)> {
        // A step is one of the three points on an edge that leaves a polygon.
        // The start and the end come after all of those.
        let mut first_step = Vec::with_capacity(self.polygons.len());
        let mut start_step = 0;
        for polygon in &self.polygons {
            first_step.push(start_step);
            start_step += polygon.corners.len() * 3;
        }
        let end_step = start_step + 1;
        let mut visits: Vec<Option<Visit>> = vec![None; end_step + 1];
        let mut open = BinaryHeap::new();
        visits[start_step] = Some(Visit {
            from: start_step,
            crossed: None,
            polygon: start.polygon,
            position: start.position,
            length: 0.0,
        });
        open.push(Open {
            estimate: 0.0,
            length: 0.0,
            step: start_step,
        });
        while let Some(Open { step, length, .. }) = open.pop() {
            if step == end_step {
                break;
            }
            let visit = visits[step].expect("an open step has a visit");
            if length > visit.length {
                // A shorter way to it was found after this one was queued.
                continue;
            }
            let from = step;
            let mut go_to = |step: usize, crossed, polygon, position: Vec3| {
                let length = visit.length + (position - visit.position).norm();
                if visits[step].is_none_or(|known| length < known.length) {
                    visits[step] = Some(Visit {
                        from,
                        crossed,
                        polygon,
                        position,
                        length,
                    });
                    open.push(Open {
                        estimate: length + (end.position - position).norm(),
                        length,
                        step,
                    });
                }
            };
            if visit.polygon == end.polygon {
                go_to(end_step, None, end.polygon, end.position);
            }
            for (edge, neighbor) in self.polygons[visit.polygon].neighbors.iter().enumerate() {
                let Some(neighbor) = neighbor.map(usize::from) else {
                    continue;
                };
                let (right, left) = self.edge(visit.polygon, edge);
                let middle = crossing(visit.position, end.position, right, left);
                for (index, position) in [right, left, middle].into_iter().enumerate() {
                    go_to(
                        first_step[visit.polygon] + edge * 3 + index,
                        Some((right, left)),
                        neighbor,
                        position,
                    );
                }
            }
        }

        let mut steps = Vec::new();
        let mut step = end_step;
        while step != start_step {
            let visit = visits[step].expect("the end is connected to the start");
            steps.push(visit);
            step = visit.from;
        }
        // The search can go around a corner that polygons share and come back
        // to one of them without adding length. A polygon is convex, so the
        // way is as short without such a loop, and the funnel needs it gone.
        let mut crossed: Vec<(usize, (Vec3, Vec3))> = Vec::new();
        for visit in steps.iter().rev() {
            let Some(edge) = visit.crossed else {
                continue;
            };
            if visit.polygon == start.polygon {
                crossed.clear();
            } else if let Some(index) = crossed
                .iter()
                .position(|(polygon, _)| *polygon == visit.polygon)
            {
                crossed.truncate(index + 1);
            } else {
                crossed.push((visit.polygon, edge));
            }
        }
        crossed.into_iter().map(|(_, edge)| edge).collect()
    }

    /// The two ends of an edge. Someone who leaves the polygon across it has
    /// the first on their right and the second on their left.
    fn edge(&self, polygon: usize, edge: usize) -> (Vec3, Vec3) {
        let corners = &self.polygons[polygon].corners;
        (
            self.vertex(corners[edge]),
            self.vertex(corners[(edge + 1) % corners.len()]),
        )
    }
}

/// How the search got to a step.
#[derive(Clone, Copy)]
struct Visit {
    /// The step before it.
    from: usize,
    /// The right and left end of the edge it is on, except at the start and
    /// the end.
    crossed: Option<(Vec3, Vec3)>,
    /// The polygon it leads into.
    polygon: usize,
    position: Vec3,
    /// The length of the way there.
    length: f32,
}

/// A step to go on from. The heap gives the lowest estimate first, and the
/// lowest index among equals.
struct Open {
    /// The length of the way there and on to the end in a straight line.
    estimate: f32,
    length: f32,
    step: usize,
}

impl Ord for Open {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .estimate
            .total_cmp(&self.estimate)
            .then_with(|| other.length.total_cmp(&self.length))
            .then_with(|| other.step.cmp(&self.step))
    }
}

impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Open {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Open {}

/// Where the line from `from` to `to` crosses the edge, seen from above, or the
/// end of the edge nearest to that line.
fn crossing(from: Vec3, to: Vec3, right: Vec3, left: Vec3) -> Vec3 {
    let right_side = flat_cross(from, to, right);
    let left_side = flat_cross(from, to, left);
    let total = left_side - right_side;
    if total.abs() <= f32::EPSILON {
        // The line runs along the edge.
        return nearest_on_segment(right, left, from);
    }
    right + (left - right) * (-right_side / total).clamp(0.0, 1.0)
}

/// The shortest way from `start` to `end` through `portals`, each the right
/// and left end of an edge to cross.
///
/// The funnel is the space between the lines from the last turn, `apex`, to
/// one point on each side. Each portal narrows it. When one side would pass
/// the other, the way turns at the other side's point.
fn funnel(start: Vec3, end: Vec3, portals: &[(Vec3, Vec3)]) -> Vec<Vec3> {
    let portal = |index: usize| portals.get(index).copied().unwrap_or((end, end));
    let mut points = vec![start];
    let mut apex = start;
    let (mut right, mut left) = (start, start);
    let (mut right_index, mut left_index) = (0, 0);
    let mut index = 0;
    // The end is a last portal without width.
    while index <= portals.len() {
        let (next_right, next_left) = portal(index);
        if flat_cross(apex, right, next_right) >= 0.0 {
            if is_same(apex, right) || flat_cross(apex, left, next_right) < 0.0 {
                right = next_right;
                right_index = index;
            } else {
                turn(&mut points, left);
                apex = left;
                right = apex;
                index = left_index + 1;
                right_index = left_index;
                continue;
            }
        }
        if flat_cross(apex, left, next_left) <= 0.0 {
            if is_same(apex, left) || flat_cross(apex, right, next_left) > 0.0 {
                left = next_left;
                left_index = index;
            } else {
                turn(&mut points, right);
                apex = right;
                left = apex;
                index = right_index + 1;
                left_index = right_index;
                continue;
            }
        }
        index += 1;
    }
    turn(&mut points, end);
    points
}

fn turn(points: &mut Vec<Vec3>, point: Vec3) {
    if points.last().is_none_or(|last| !is_same(*last, point)) {
        points.push(point);
    }
}

fn is_same(a: Vec3, b: Vec3) -> bool {
    (a - b).norm_squared() < 1e-8
}

#[cfg(test)]
mod tests;
