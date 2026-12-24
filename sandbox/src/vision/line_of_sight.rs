//! Lines of sight over the ground: what blocks one, and how far it reaches.
//!
//! The one implementation of the rules: what a side sees in the game
//! ([`TeamVision`](super::TeamVision)), the fog of war drawn over what it
//! does not ([`FogOfWarSight`](super::fog_of_war::FogOfWarSight)) and the
//! minimap's light all trace their lines here. The fog of war shader repeats
//! [`clear_line`] on the GPU. Ground positions are `(x, z)`.

use super::ground;
use calyx_engine::math::Transform;
use nalgebra_glm::{vec3, Vec2, Vec3};

/// How far apart two blockers along a line of sight may be, in world
/// units, and still count as touching, so sight carries on from one
/// into the next.
pub const TOUCHING: f32 = 0.05;

/// How far past the side of a blocker a line of sight leaves by, in
/// world units, a point may lie and still count as on the blocker. The
/// pass rebuilds every pixel of a wall's face to a point on the edge of
/// the wall's footprint, give or take the depth's rounding, so without
/// it whether the face of a wall in sight turned from the viewer is lit
/// or in shadow falls either way from pixel to pixel and frame to frame.
pub const EDGE: f32 = 0.005;

/// Whether sight reaches from `from` to `to` over the ground: the line
/// between them leaves none of `blockers` into open ground more than
/// [`EDGE`] before `to`. Sight carries on through blockers that
/// overlap or touch, within [`TOUCHING`], so a point on or within
/// the run of touching blocks the line meets first is seen, and only the
/// ground past the run's far side is in shadow. The border stops sight
/// as [`SightBorder::blocks`] says.
pub fn clear_line(blockers: &[GroundRect], border: &SightBorder, from: Vec2, to: Vec2) -> bool {
    if border.blocks(from, to) {
        return false;
    }
    let offset = to - from;
    let distance = offset.norm();
    if distance < 1e-6 {
        return true;
    }
    let direction = offset / distance;
    let limit = distance + TOUCHING;
    let spans = blockers
        .iter()
        .filter_map(|blocker| blocker.span(from, direction, limit))
        .collect::<Vec<_>>();
    !spans.iter().any(|&(_, exit)| {
        exit < distance - EDGE
            && !spans
                .iter()
                .any(|&(near, far)| near <= exit + TOUCHING && far > exit)
    })
}

/// How far a line of sight from `start` along the unit `direction` reaches
/// when it may be `range` long: past the run of touching `blockers` it meets
/// first, to that run's far side, which may lie past `range`, and no further
/// than the border lets it.
pub fn reach(
    blockers: &[GroundRect],
    border: &SightBorder,
    start: Vec2,
    direction: Vec2,
    range: f32,
) -> f32 {
    // Look a little past the range so a block straddling the edge of sight
    // is still carried through.
    let limit = range + 4.0;
    let spans = blockers
        .iter()
        .filter_map(|blocker| blocker.span(start, direction, limit))
        .collect::<Vec<_>>();
    let bounded = |reach: f32| reach.min(border.reach(start, direction, range));
    let Some(&(_, mut exit)) = spans
        .iter()
        .filter(|(near, _)| *near < range)
        .min_by(|a, b| a.0.total_cmp(&b.0))
    else {
        return bounded(range);
    };
    // Blocks of one prop touch or overlap; walk through all of them.
    loop {
        let further = spans
            .iter()
            .filter(|(near, far)| *near <= exit + TOUCHING && *far > exit)
            .map(|(_, far)| *far)
            .fold(exit, f32::max);
        if further <= exit {
            break;
        }
        exit = further;
    }
    bounded(exit)
}

/// A rectangle on the ground: its centre and the two half-axes from the
/// centre to the middle of two adjacent sides. Ground positions are `(x, z)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundRect {
    pub center: Vec2,
    pub half_axes: [Vec2; 2],
}

impl GroundRect {
    /// A rectangle of `size` along X and Z, centred on `center`.
    #[cfg(test)]
    pub fn axis_aligned(center: Vec2, size: Vec2) -> Self {
        Self {
            center,
            half_axes: [Vec2::new(size.x * 0.5, 0.0), Vec2::new(0.0, size.y * 0.5)],
        }
    }

    /// The ground under a rectangle of `size` along its local X and Z,
    /// centred on `center` in the local space of `transform`.
    pub fn placed(transform: &Transform, center: Vec3, size: Vec2) -> Self {
        let half_axis = |local: Vec3| ground(transform.transform_direction(&local));
        Self {
            center: ground(transform.transform_position(&center)),
            half_axes: [
                half_axis(vec3(size.x * 0.5, 0.0, 0.0)),
                half_axis(vec3(0.0, 0.0, size.y * 0.5)),
            ],
        }
    }

    /// The corners, in order round the rectangle.
    pub fn corners(&self) -> [Vec2; 4] {
        let [a, b] = self.half_axes;
        [
            self.center - a - b,
            self.center + a - b,
            self.center + a + b,
            self.center - a + b,
        ]
    }

    /// The rows of the matrix that takes a ground offset from the centre to
    /// the rectangle's local space, where it spans -1 to 1 on both axes, or
    /// `None` when it is flat and covers nothing.
    pub fn to_local(&self) -> Option<[Vec2; 2]> {
        let [a, b] = self.half_axes;
        let det = a.x * b.y - a.y * b.x;
        if det.abs() < 1e-6 {
            return None;
        }
        Some([
            Vec2::new(b.y / det, -b.x / det),
            Vec2::new(-a.y / det, a.x / det),
        ])
    }

    /// Distance from the centre to the farthest corner.
    pub fn radius(&self) -> f32 {
        self.half_axes[0].norm() + self.half_axes[1].norm()
    }

    /// Where the line from `start` along the unit `direction` is inside the
    /// rectangle within `limit` of `start`: the distances along it where it
    /// enters, no closer than `start`, and leaves, no further than `limit`.
    pub fn span(&self, start: Vec2, direction: Vec2, limit: f32) -> Option<(f32, f32)> {
        let [x, y] = self.to_local()?;
        let relative = start - self.center;
        let origin = [x.dot(&relative), y.dot(&relative)];
        let step = [x.dot(&direction), y.dot(&direction)];
        let mut near = f32::NEG_INFINITY;
        let mut far = f32::INFINITY;
        for axis in 0..2 {
            if step[axis].abs() < 1e-6 {
                if origin[axis].abs() > 1.0 {
                    return None;
                }
            } else {
                let a = (-1.0 - origin[axis]) / step[axis];
                let b = (1.0 - origin[axis]) / step[axis];
                near = near.max(a.min(b));
                far = far.min(a.max(b));
            }
        }
        (near <= far && far >= 0.0 && near <= limit).then(|| (near.max(0.0), far.min(limit)))
    }

    /// Whether `point` lies on the rectangle, its sides included.
    pub fn contains(&self, point: Vec2) -> bool {
        let offset = point - self.center;
        self.to_local()
            .is_some_and(|rows| rows.iter().all(|row| row.dot(&offset).abs() <= 1.0))
    }
}

/// The playable area's border, as sight meets it: the wall round it,
/// between two closed rings on the ground, the wall's inner face and its
/// outer face, vertices `(x, z)` in order either way round.
///
/// The wall blocks sight as a blocker does: a line of sight that leaves
/// the area into the wall sees the wall, its top and faces, but nothing
/// past it, whether it comes back into the area through the wall's other
/// side, as past a cove's point, or carries on out past the outer face.
/// Ground outside the outer face is never seen, and a viewer outside the
/// inner face sees nothing. Being one wall rather than a run of blocks,
/// it has no joints at its bends for sight to slip through, and it closes
/// any gap in the wall it is drawn across, as where water leaves the area.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SightBorder {
    /// The wall's inner face, round the playable area.
    pub inner: Vec<Vec2>,
    /// The wall's outer face, round the inner one.
    pub outer: Vec<Vec2>,
}

impl SightBorder {
    /// How far apart along a line of sight two crossings of the inner face
    /// must be, in world units, for the line to count as having left the
    /// area and come back into it. Two edges meeting at a vertex the line
    /// passes through cross it at one point.
    pub const REENTRY: f32 = 1e-3;

    /// Whether there is no border: a face with fewer than three vertices.
    pub fn is_empty(&self) -> bool {
        self.inner.len() < 3 || self.outer.len() < 3
    }

    /// Whether the border stops sight from `from` reaching `to`: `from` is
    /// outside the inner face, or the line between them crosses the outer
    /// face, or crosses the inner face twice, before `to`. A crossing of an
    /// edge that `to` lies within [`EDGE`] of does not
    /// count, so a point on either face is on the wall, give or take the
    /// depth's rounding, as a point on a blocker's edge is.
    pub fn blocks(&self, from: Vec2, to: Vec2) -> bool {
        if self.is_empty() {
            return false;
        }
        if !ring_contains(&self.inner, from) {
            return true;
        }
        let offset = to - from;
        let distance = offset.norm();
        if distance < 1e-6 {
            return false;
        }
        let direction = offset / distance;
        // Where the line crosses the edges of `ring` further than the edge
        // margin from `to`.
        fn crossings(
            ring: &[Vec2],
            from: Vec2,
            to: Vec2,
            direction: Vec2,
            distance: f32,
        ) -> impl Iterator<Item = f32> + '_ {
            ring_edges(ring).filter_map(move |(a, b)| {
                edge_crossing(from, direction, distance, a, b)
                    .filter(|_| segment_distance(to, a, b) > EDGE)
            })
        }
        if crossings(&self.outer, from, to, direction, distance)
            .next()
            .is_some()
        {
            return true;
        }
        let (first, last) = crossings(&self.inner, from, to, direction, distance)
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), t| {
                (low.min(t), high.max(t))
            });
        last - first > Self::REENTRY
    }

    /// How far a line of sight from `from` along the unit `direction` sees
    /// past the border, up to `limit`: to where it first crosses the outer
    /// face or crosses the inner face the second time. 0 from outside the
    /// inner face.
    pub fn reach(&self, from: Vec2, direction: Vec2, limit: f32) -> f32 {
        if self.is_empty() {
            return limit;
        }
        if !ring_contains(&self.inner, from) {
            return 0.0;
        }
        let mut reach = ring_edges(&self.outer)
            .filter_map(|(a, b)| edge_crossing(from, direction, limit, a, b))
            .fold(limit, f32::min);
        let mut inner = ring_edges(&self.inner)
            .filter_map(|(a, b)| edge_crossing(from, direction, limit, a, b))
            .collect::<Vec<_>>();
        inner.sort_by(f32::total_cmp);
        if let Some(&first) = inner.first() {
            if let Some(&again) = inner.iter().find(|&&t| t - first > Self::REENTRY) {
                reach = reach.min(again);
            }
        }
        reach
    }
}

/// The edges of the closed ring `ring`, each as its two ends.
pub fn ring_edges(ring: &[Vec2]) -> impl Iterator<Item = (Vec2, Vec2)> + '_ {
    (0..ring.len()).map(move |i| (ring[i], ring[(i + 1) % ring.len()]))
}

/// Whether `point` lies inside the closed ring `ring`, by the even-odd rule.
pub fn ring_contains(ring: &[Vec2], point: Vec2) -> bool {
    let mut inside = false;
    for (a, b) in ring_edges(ring) {
        if (a.y > point.y) != (b.y > point.y)
            && point.x < a.x + (point.y - a.y) / (b.y - a.y) * (b.x - a.x)
        {
            inside = !inside;
        }
    }
    inside
}

/// Where the line from `start` along the unit `direction` crosses the edge
/// from `a` to `b` within `limit` of `start`, as the distance along it; a
/// line along the edge crosses it nowhere.
pub fn edge_crossing(start: Vec2, direction: Vec2, limit: f32, a: Vec2, b: Vec2) -> Option<f32> {
    let edge = b - a;
    let denom = direction.x * edge.y - direction.y * edge.x;
    if denom.abs() < 1e-9 {
        return None;
    }
    let w = a - start;
    let t = (w.x * edge.y - w.y * edge.x) / denom;
    let u = (w.x * direction.y - w.y * direction.x) / denom;
    (t >= 0.0 && t <= limit && (0.0..=1.0).contains(&u)).then_some(t)
}

/// How far `point` lies from the segment from `a` to `b`.
pub fn segment_distance(point: Vec2, a: Vec2, b: Vec2) -> f32 {
    let edge = b - a;
    let length = edge.norm_squared();
    let f = if length > 0.0 {
        ((point - a).dot(&edge) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (point - (a + edge * f)).norm()
}
