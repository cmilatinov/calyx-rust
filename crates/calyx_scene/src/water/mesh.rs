use crate::math::catmull_rom;
use crate::water::{merge_footprints, WaterFootprint, MAX_FOOTPRINT_SIZE};
use nalgebra_glm::{vec2, vec3, vec4, Vec2, Vec3, Vec4};

/// Most rows (along the river) a [`WaterPath`] meshes.
pub const MAX_WATER_ROWS: usize = 8192;
/// Most columns (across the river) a [`WaterPath`] meshes.
pub const MAX_WATER_COLUMNS: usize = 256;
/// Smallest cell a [`WaterPath`] meshes, in local units.
pub const MIN_WATER_CELL: f32 = 0.05;

/// How far, as a share of a cell, the mesh moves each inner vertex off its
/// regular position, so the facets come out irregular rather than ruled.
const VERTEX_JITTER: f32 = 0.3;
/// Segments each stretch of the centreline is flattened into before it is
/// resampled at the cell size.
const CURVE_STEPS: usize = 48;
/// How far from a footprint, in local units, the water still knows it is
/// there: its foam ring and shallows never reach further.
pub const MAX_OBSTACLE_REACH: f32 = 4.0;
/// The distance to the nearest footprint of water out of every footprint's
/// reach.
pub const NO_OBSTACLE: f32 = 1e4;

/// The farthest a vertex lies from the shore when its own shore opens into
/// other water and no shore meeting land is nearer, in local units.
const MAX_OPEN_SHORE_DISTANCE: f32 = 50.0;

/// One control point of a river's centreline, in its owner's local XZ plane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaterPathPoint {
    /// Local X and Z of the centreline.
    pub position: Vec2,
    /// Width of the water from shore to shore here.
    pub width: f32,
}

/// Something standing in the water, which foam rings: a circle in the
/// owner's local XZ plane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaterCircle {
    pub center: Vec2,
    pub radius: f32,
}

/// The faceted surface of a river: a band along a smooth centreline through
/// `points`, as wide as their widths, on local Y = 0.
///
/// The centreline is a centripetal Catmull-Rom curve through the points, so
/// it passes through each without loops or cusps; the width eases between
/// the points' widths the same way. The band is cut into rows about
/// `cell_size` apart along the curve and as many columns across as fit the
/// widest point, each cell two irregular triangles: inner vertices are moved
/// off the regular grid by a fixed pseudo-random amount, and the cells
/// alternate their diagonal. Edge vertices stay on the shore.
///
/// Each vertex knows where it lies in river coordinates: `s`, the distance
/// along the centreline from the first point (the direction the water
/// flows), and `t`, the signed distance across it, positive on the left.
/// The shore is the band's two long edges; its ends are open water.
#[derive(Debug, Clone, PartialEq)]
pub struct WaterPath {
    pub points: Vec<WaterPathPoint>,
    /// About how long and wide each cell is, in local units.
    pub cell_size: f32,
    /// What stands in the water, as authored circles.
    pub obstacles: Vec<WaterCircle>,
    /// Where things standing in the water cut its surface: the points
    /// around each, in local X and Z, such as [`waterline`](crate::water::waterline)
    /// finds where a mesh crosses local Y = 0. With `obstacles`, these are
    /// the water's [footprints](Self::footprints).
    pub waterlines: Vec<Vec<Vec2>>,
    /// Where the river opens into other water, such as a branch that joins
    /// it: no bank is cut along a shore inside these circles, and the shore
    /// there is open water, not land: the water's distance to the shore is
    /// measured to the nearest stretch of shore outside every opening, so
    /// no shallows or foam band run across the mouth and two rivers meet
    /// without a wall or a foam line between them.
    pub openings: Vec<WaterCircle>,
    /// Land that lies in the water, each piece as a closed ring of points in
    /// local X and Z: its outline is a shore too, and no water is meshed
    /// under it. So one wide water can fill every channel between several
    /// islands.
    pub land: Vec<Vec<Vec2>>,
}

/// One cross-section of a [`WaterPath`]: where the centreline is, which way
/// it runs and how wide the water is there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaterSection {
    /// Distance along the centreline from its start.
    pub s: f32,
    pub center: Vec2,
    /// Unit direction of flow.
    pub tangent: Vec2,
    /// Unit direction across, to the left of the flow.
    pub normal: Vec2,
    /// Half the width: the distance from the centreline to either shore.
    pub half_width: f32,
}

/// The triangle mesh of a [`WaterPath`], three vertices of its own per
/// triangle, so each facet carries what the water shader needs to move it
/// and shade it.
///
/// Per vertex, in the mesh channels the water shader reads them from:
/// - `positions`: local rest position, on Y = 0;
/// - `river`: its own river coordinates (`s`, `t`) (UV0);
/// - `next` and `previous`: the local XZ rest positions of the triangle's
///   next and previous corners, in drawn order (UV1 and UV2);
/// - `next_river`: the next corner's river coordinates (UV3);
/// - `extra`: the previous corner's river coordinates, then the vertex's
///   own distance to the shore and the rounding of the facet's footprint
///   (the tangent);
/// - `facets`: the facet's pseudo-random value in `[0, 1)`, its centroid's
///   distance to the shore and to its footprint (the normal);
/// - `footprint`: the vertex in the frame of the footprint nearest the
///   facet, then that footprint's half extents (the bone weights).
///
/// Each facet knows one footprint, the one nearest its centroid, so the
/// shader measures the distance to it per pixel, exactly, from the vertex's
/// position in its frame, which is linear across the facet. A facet out of
/// every footprint's [reach](MAX_OBSTACLE_REACH) has none: a rounding of -1,
/// and [`NO_OBSTACLE`] as its centroid's distance.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WaterGeometry {
    pub positions: Vec<Vec3>,
    pub river: Vec<Vec2>,
    pub next: Vec<Vec2>,
    pub previous: Vec<Vec2>,
    pub next_river: Vec<Vec2>,
    pub extra: Vec<Vec4>,
    pub facets: Vec<Vec3>,
    pub footprint: Vec<Vec4>,
    /// Triangle list indices, `0..positions.len()` in order.
    pub indices: Vec<u32>,
}

/// The cross-section of the banks a [`WaterPath`] cuts, in local units
/// relative to the water's rest surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BankProfile {
    /// Height of the bank top above the rest surface.
    pub height: f32,
    /// Depth of the wall's foot below the rest surface.
    pub depth: f32,
    /// Horizontal run of the wall from its foot to the top.
    pub run: f32,
    /// Width of the flat lip along the top of the bank.
    pub lip: f32,
}

/// A flat-shaded triangle mesh: vertex positions and normals and triangle
/// list indices.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FlatGeometry {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub indices: Vec<u32>,
}

impl WaterPath {
    /// Whether the path meshes a surface: two or more finite points with a
    /// positive width, and a cell size of at least [`MIN_WATER_CELL`].
    pub fn is_valid(&self) -> bool {
        self.points.len() >= 2
            && self.cell_size.is_finite()
            && self.cell_size >= MIN_WATER_CELL
            && self.points.iter().all(|point| {
                point.position.x.is_finite()
                    && point.position.y.is_finite()
                    && point.width.is_finite()
                    && point.width > 0.0
            })
            && self
                .points
                .windows(2)
                .all(|pair| (pair[1].position - pair[0].position).norm() > 1e-4)
    }

    /// The centreline flattened into short straight pieces: each point's
    /// local XZ and width, from the first control point to the last.
    fn flattened(&self) -> Vec<(Vec2, f32)> {
        let n = self.points.len();
        let point = |i: isize| -> (Vec3, f32) {
            // The ends are extended by reflecting their neighbour, so the curve
            // starts and ends at the end points heading straight at them.
            let at = |i: usize| {
                let p = self.points[i];
                (vec3(p.position.x, 0.0, p.position.y), p.width)
            };
            if i < 0 {
                let (a, wa) = at(0);
                let (b, wb) = at(1);
                (a * 2.0 - b, wa * 2.0 - wb)
            } else if i as usize >= n {
                let (a, wa) = at(n - 1);
                let (b, wb) = at(n - 2);
                (a * 2.0 - b, wa * 2.0 - wb)
            } else {
                at(i as usize)
            }
        };
        let mut out = Vec::with_capacity((n - 1) * CURVE_STEPS + 1);
        for i in 0..n as isize - 1 {
            let (p0, w0) = point(i - 1);
            let (p1, w1) = point(i);
            let (p2, w2) = point(i + 1);
            let (p3, w3) = point(i + 2);
            for step in 0..CURVE_STEPS {
                let u = step as f32 / CURVE_STEPS as f32;
                let p = centripetal(p0, p1, p2, p3, u);
                let w = catmull_rom(
                    Vec3::repeat(w0),
                    Vec3::repeat(w1),
                    Vec3::repeat(w2),
                    Vec3::repeat(w3),
                    u,
                )
                .x
                .max(w1.min(w2) * 0.25);
                out.push((vec2(p.x, p.z), w));
            }
        }
        let last = self.points[n - 1];
        out.push((last.position, last.width));
        out
    }

    /// The cross-sections at each row of the mesh, about `cell_size` apart
    /// along the centreline, from its start to its end. `None` when the path
    /// is not valid or would need more rows than [`MAX_WATER_ROWS`].
    pub fn sections(&self) -> Option<Vec<WaterSection>> {
        if !self.is_valid() {
            return None;
        }
        let line = self.flattened();
        let mut lengths = Vec::with_capacity(line.len());
        let mut length = 0.0;
        lengths.push(0.0);
        for pair in line.windows(2) {
            length += (pair[1].0 - pair[0].0).norm();
            lengths.push(length);
        }
        let rows = (length / self.cell_size).round().max(1.0) as usize;
        if rows + 1 > MAX_WATER_ROWS {
            return None;
        }
        let at = |s: f32| {
            let i = lengths
                .partition_point(|&l| l <= s)
                .clamp(1, line.len() - 1);
            let (l0, l1) = (lengths[i - 1], lengths[i]);
            let f = if l1 > l0 { (s - l0) / (l1 - l0) } else { 0.0 };
            let (p0, w0) = line[i - 1];
            let (p1, w1) = line[i];
            (p0 + (p1 - p0) * f, w0 + (w1 - w0) * f)
        };
        let step = length / rows as f32;
        let positions: Vec<_> = (0..=rows).map(|row| at(row as f32 * step)).collect();
        Some(
            (0..=rows)
                .map(|row| {
                    let previous = positions[row.saturating_sub(1)].0;
                    let next = positions[(row + 1).min(rows)].0;
                    let tangent = (next - previous).normalize();
                    let (center, width) = positions[row];
                    WaterSection {
                        s: row as f32 * step,
                        center,
                        tangent,
                        normal: vec2(-tangent.y, tangent.x),
                        half_width: width * 0.5,
                    }
                })
                .collect(),
        )
    }

    /// Columns across the river: as many cells as fit the widest point.
    fn columns(&self, sections: &[WaterSection]) -> usize {
        let widest = sections
            .iter()
            .map(|section| section.half_width * 2.0)
            .fold(0.0, f32::max);
        ((widest / self.cell_size).round() as usize).clamp(1, MAX_WATER_COLUMNS)
    }

    /// What stands in the water, as its foam and shallows ring it: a
    /// footprint around each of `obstacles` and of `waterlines`, those that
    /// overlap merged into one. A waterline counts only where some of it
    /// lies over the water, and only when it is at most
    /// [`MAX_FOOTPRINT_SIZE`] across: a wider one is ground or a shore.
    /// `None` when the path is not valid.
    pub fn footprints(&self) -> Option<Vec<WaterFootprint>> {
        let sections = self.sections()?;
        Some(self.footprints_over(&sections))
    }

    fn footprints_over(&self, sections: &[WaterSection]) -> Vec<WaterFootprint> {
        let mut outlines: Vec<Vec<Vec2>> = self
            .obstacles
            .iter()
            .map(|circle| WaterFootprint::circle(circle.center, circle.radius).outline())
            .collect();
        outlines.extend(
            self.waterlines
                .iter()
                .filter(|points| {
                    WaterFootprint::fit(points)
                        .is_some_and(|footprint| footprint.half.max() * 2.0 <= MAX_FOOTPRINT_SIZE)
                        && points.iter().any(|&p| beyond(sections, p) < 0.0)
                })
                .cloned(),
        );
        merge_footprints(outlines)
    }

    /// The footprint of `footprints` nearest local `point` and the signed
    /// distance to its edge, or `None` when none lies within
    /// [`MAX_OBSTACLE_REACH`].
    pub fn nearest_footprint(
        footprints: &[WaterFootprint],
        point: Vec2,
    ) -> Option<(&WaterFootprint, f32)> {
        footprints
            .iter()
            .map(|footprint| (footprint, footprint.distance(point)))
            .filter(|(_, distance)| *distance < MAX_OBSTACLE_REACH)
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// How far inside the nearest opening local `point` lies, 0 outside
    /// every opening.
    pub fn opening_depth(&self, point: Vec2) -> f32 {
        self.openings
            .iter()
            .map(|circle| circle.radius - (point - circle.center).norm())
            .fold(0.0, f32::max)
    }

    /// How far local `point` lies off the nearest piece of [`Self::land`],
    /// negative on it; `f32::MAX` without any land.
    pub fn beyond_land(&self, point: Vec2) -> f32 {
        let mut nearest = f32::MAX;
        let mut inside = false;
        for ring in &self.land {
            for (i, &a) in ring.iter().enumerate() {
                let b = ring[(i + 1) % ring.len()];
                let along = b - a;
                if (a.y > point.y) != (b.y > point.y)
                    && point.x < a.x + (point.y - a.y) / along.y * along.x
                {
                    inside = !inside;
                }
                let share = (point - a).dot(&along) / along.norm_squared().max(1e-12);
                let foot = a + along * share.clamp(0.0, 1.0);
                nearest = nearest.min((point - foot).norm_squared());
            }
        }
        match nearest {
            f32::MAX => f32::MAX,
            squared if inside => -squared.sqrt(),
            squared => squared.sqrt(),
        }
    }

    /// The river's triangle mesh, or `None` when the path is not valid.
    ///
    /// Each triangle runs counter-clockwise seen from above, as a
    /// heightfield's do, so the upper side faces outward.
    pub fn geometry(&self) -> Option<WaterGeometry> {
        let sections = self.sections()?;
        let footprints = self.footprints_over(&sections);
        let columns = self.columns(&sections);
        let rows = sections.len() - 1;
        // Where the shore meets land: the shore at each section, on both
        // sides, outside every opening.
        let closed: Vec<Vec2> = if self.openings.is_empty() {
            Vec::new()
        } else {
            sections
                .iter()
                .flat_map(|section| {
                    [1.0, -1.0]
                        .map(|side| section.center + section.normal * section.half_width * side)
                })
                .filter(|&shore| self.opening_depth(shore) <= 0.0)
                .collect()
        };
        // A grid vertex: local XZ, river coordinates and distance to shore.
        let vertex = |column: usize, row: usize| -> (Vec2, Vec2, f32) {
            let section = sections[row];
            let across = column as f32 / columns as f32 * 2.0 - 1.0;
            let mut t = across * section.half_width;
            let mut along = 0.0;
            if column != 0 && column != columns {
                t += (hash01(column as u32, row as u32, 0x85eb) - 0.5)
                    * 2.0
                    * VERTEX_JITTER
                    * section.half_width
                    * 2.0
                    / columns as f32;
            }
            if row != 0 && row != rows {
                along = (hash01(column as u32, row as u32, 0x9e37) - 0.5)
                    * 2.0
                    * VERTEX_JITTER
                    * self.cell_size;
            }
            let position = section.center + section.tangent * along + section.normal * t;
            // Where the nearest shore opens into other water, the shore
            // that counts is the nearest stretch that meets land.
            let side = if t < 0.0 { -1.0 } else { 1.0 };
            let nearest = section.center + section.normal * section.half_width * side;
            let shore = if self.opening_depth(nearest) > 0.0 {
                closed
                    .iter()
                    .map(|&land| (land - position).norm())
                    .fold(MAX_OPEN_SHORE_DISTANCE, f32::min)
            } else {
                (section.half_width - t.abs()).max(0.0)
            };
            let shore = shore.min(self.beyond_land(position));
            (position, vec2(section.s + along, t), shore)
        };
        let vertices: Vec<_> = (0..=rows)
            .flat_map(|row| (0..=columns).map(move |column| (column, row)))
            .map(|(column, row)| vertex(column, row))
            .collect();
        let vertex = |column: usize, row: usize| vertices[row * (columns + 1) + column];
        let count = columns * rows * 6;
        let mut geometry = WaterGeometry {
            positions: Vec::with_capacity(count),
            river: Vec::with_capacity(count),
            next: Vec::with_capacity(count),
            previous: Vec::with_capacity(count),
            next_river: Vec::with_capacity(count),
            extra: Vec::with_capacity(count),
            facets: Vec::with_capacity(count),
            footprint: Vec::with_capacity(count),
            indices: Vec::with_capacity(count),
        };
        let mut index = 0u32;
        for row in 0..rows {
            for column in 0..columns {
                // a at (column, row), b one column to the left, c one row
                // downstream, d both.
                let a = vertex(column, row);
                let b = vertex(column + 1, row);
                let c = vertex(column, row + 1);
                let d = vertex(column + 1, row + 1);
                let split = if (column + row) % 2 == 0 {
                    [[a, b, c], [b, d, c]]
                } else {
                    [[a, d, c], [a, b, d]]
                };
                for corners in split {
                    let corners = upward(corners);
                    let centroid_shore = (corners[0].2 + corners[1].2 + corners[2].2) / 3.0;
                    if centroid_shore < -2.0 * self.cell_size {
                        // Wholly under the land.
                        continue;
                    }
                    let centroid = (corners[0].0 + corners[1].0 + corners[2].0) / 3.0;
                    let nearest = Self::nearest_footprint(&footprints, centroid);
                    let random = hash01(index, 0, 0x2c1b);
                    for i in 0..3 {
                        let (position, river, shore) = corners[i];
                        let next = corners[(i + 1) % 3];
                        let previous = corners[(i + 2) % 3];
                        let (footprint, rounding, centroid_obstacle) = match nearest {
                            Some((footprint, distance)) => {
                                let local = footprint.local(position);
                                (
                                    vec4(local.x, local.y, footprint.half.x, footprint.half.y),
                                    footprint.rounding,
                                    distance,
                                )
                            }
                            None => (Vec4::zeros(), -1.0, NO_OBSTACLE),
                        };
                        geometry.indices.push(geometry.positions.len() as u32);
                        geometry.positions.push(vec3(position.x, 0.0, position.y));
                        geometry.river.push(river);
                        geometry.next.push(next.0);
                        geometry.previous.push(previous.0);
                        geometry.next_river.push(next.1);
                        geometry
                            .extra
                            .push(Vec4::new(previous.1.x, previous.1.y, shore, rounding));
                        geometry
                            .facets
                            .push(vec3(random, centroid_shore, centroid_obstacle));
                        geometry.footprint.push(footprint);
                    }
                    index += 1;
                }
            }
        }
        Some(geometry)
    }

    /// The flat-shaded banks along both shores under `profile`: from each
    /// wall's foot below the water, up and away from the river to the bank
    /// top, then along a flat lip. The wall crosses the rest surface at the
    /// shore. `None` when the path is not valid or the profile has no wall.
    pub fn banks(&self, profile: &BankProfile) -> Option<FlatGeometry> {
        let finite = [profile.height, profile.depth, profile.run, profile.lip]
            .iter()
            .all(|value| value.is_finite() && *value >= 0.0);
        if !finite || profile.height + profile.depth <= 0.0 {
            return None;
        }
        let sections = self.sections()?;
        // The wall crosses the rest surface at the shore.
        let foot = profile.run * profile.depth / (profile.depth + profile.height);
        // Distance beyond the shore and height above the rest surface of
        // each point of the cross-section, from the river outward.
        let profile_points = [
            (-foot, -profile.depth),
            (profile.run - foot, profile.height),
            (profile.run - foot + profile.lip, profile.height),
        ];
        let mut geometry = FlatGeometry::default();
        for side in [1.0f32, -1.0] {
            for pair in sections.windows(2) {
                let point = |section: &WaterSection, (out, y): (f32, f32)| {
                    let at = section.center + section.normal * side * (section.half_width + out);
                    vec3(at.x, y, at.y)
                };
                // No bank where the shore opens into other water.
                let shore = (point(&pair[0], (0.0, 0.0)) + point(&pair[1], (0.0, 0.0))).xz() * 0.5;
                if self.opening_depth(shore) > 0.0 {
                    continue;
                }
                for strip in profile_points.windows(2) {
                    let quad = [
                        point(&pair[0], strip[0]),
                        point(&pair[1], strip[0]),
                        point(&pair[1], strip[1]),
                        point(&pair[0], strip[1]),
                    ];
                    let toward = -pair[0].normal * side;
                    push_quad(&mut geometry, quad, vec3(toward.x, 1.0, toward.y));
                }
            }
        }
        Some(geometry)
    }
}

/// How far local `p` lies beyond the shore of the water through
/// `sections`: negative over the water.
fn beyond(sections: &[WaterSection], p: Vec2) -> f32 {
    let mut beyond = f32::MAX;
    for pair in sections.windows(2) {
        let (a, b) = (pair[0].center, pair[1].center);
        let ab = b - a;
        let length = ab.norm_squared();
        let f = if length > 0.0 {
            ((p - a).dot(&ab) / length).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let half = pair[0].half_width + (pair[1].half_width - pair[0].half_width) * f;
        beyond = beyond.min((p - (a + ab * f)).norm() - half);
    }
    beyond
}

/// The local X and Z box around the water through `sections`, from shore to
/// shore: least corner, then greatest.
pub fn water_region(sections: &[WaterSection]) -> (Vec2, Vec2) {
    let mut least = Vec2::repeat(f32::MAX);
    let mut greatest = Vec2::repeat(f32::MIN);
    for section in sections {
        for side in [-1.0, 1.0] {
            let shore = section.center + section.normal * section.half_width * side;
            least = least.inf(&shore);
            greatest = greatest.sup(&shore);
        }
    }
    (least, greatest)
}

/// Adds the flat-shaded quad `corners` (two triangles), turned to face
/// `toward`: up and towards the river.
fn push_quad(geometry: &mut FlatGeometry, corners: [Vec3; 4], toward: Vec3) {
    for triangle in [[0, 1, 2], [0, 2, 3]] {
        let [a, mut b, mut c] = triangle.map(|i| corners[i]);
        // A triangle faces along (c - a) x (b - a), as the terrain's do.
        let mut facing = (c - a).cross(&(b - a));
        if facing.norm_squared() < 1e-12 {
            continue;
        }
        if facing.dot(&toward) < 0.0 {
            std::mem::swap(&mut b, &mut c);
            facing = -facing;
        }
        let facing = facing.normalize();
        for corner in [a, b, c] {
            geometry.indices.push(geometry.positions.len() as u32);
            geometry.positions.push(corner);
            geometry.normals.push(facing);
        }
    }
}

/// `corners` reordered, if needed, to run counter-clockwise seen from above,
/// as a heightfield's triangles do.
fn upward<T: Copy>(corners: [(Vec2, Vec2, T); 3]) -> [(Vec2, Vec2, T); 3] {
    let (a, b, c) = (corners[0].0, corners[1].0, corners[2].0);
    let (u, v) = (b - a, c - a);
    if u.x * v.y - u.y * v.x > 0.0 {
        corners
    } else {
        [corners[0], corners[2], corners[1]]
    }
}

/// The point a fraction `u` along the centripetal Catmull-Rom segment from
/// `p1` to `p2`, whose neighbours are `p0` and `p3`: it never loops or forms
/// a cusp, however unevenly the points are spaced.
fn centripetal(p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3, u: f32) -> Vec3 {
    let knot = |a: Vec3, b: Vec3| (b - a).norm().sqrt().max(1e-4);
    let t0 = 0.0;
    let t1 = t0 + knot(p0, p1);
    let t2 = t1 + knot(p1, p2);
    let t3 = t2 + knot(p2, p3);
    let t = t1 + (t2 - t1) * u;
    let lerp = |a: Vec3, b: Vec3, ta: f32, tb: f32| {
        a * ((tb - t) / (tb - ta)) + b * ((t - ta) / (tb - ta))
    };
    let a1 = lerp(p0, p1, t0, t1);
    let a2 = lerp(p1, p2, t1, t2);
    let a3 = lerp(p2, p3, t2, t3);
    let b1 = lerp(a1, a2, t0, t2);
    let b2 = lerp(a2, a3, t1, t3);
    lerp(b1, b2, t1, t2)
}

/// A pseudo-random value in `[0, 1)` for the integers `a`, `b` and `salt`,
/// the same on every run.
fn hash01(a: u32, b: u32, salt: u32) -> f32 {
    let mut h = a
        .wrapping_mul(0x8da6_b343)
        .wrapping_add(b.wrapping_mul(0xd816_3841))
        .wrapping_add(salt.wrapping_mul(0xcb1a_b31f));
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^= h >> 16;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

#[cfg(test)]
mod tests;
