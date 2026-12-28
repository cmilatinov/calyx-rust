//! PROTOTYPE (#610): where the bots can drive. A grid over the scene's drive
//! surfaces, sampled when the match starts and again round a prop that breaks,
//! and the shortest way across it, so a bot on one side of the water finds the
//! bridge to the other.

use super::gadgets::ComponentRaisedWall;
use crate::collision::HULL;
use crate::drive_surface::{drive_surfaces, surface_height_below};
use crate::hull::hull_obstacles;
use calyx_engine::component::ColliderShape;
use calyx_engine::physics::PhysicsQuery;
use calyx_engine::scene::{GameObject, Scene};
use nalgebra::UnitQuaternion;
use nalgebra_glm::{vec3, Vec3};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};
use std::ops::Range;

/// The side of a cell, in metres.
const CELL: f32 = 0.75;
/// The ground must reach this far round a tank's middle, in metres.
const FOOTING: f32 = 1.2;
/// Half the box that must be clear of obstacles round it, in metres.
const CLEARANCE: f32 = 1.1;
/// The most the ground may rise or fall from a cell to the next, in metres.
const STEP: f32 = 0.35;
/// What driving through a cell beside an edge or a wall costs on top, as a
/// share of the way.
const TIGHT_COST: u32 = 8;
/// The highest ground looked for, in metres.
const TOP: f32 = 12.0;

/// The cells a tank can stand on and the height of each.
#[derive(Clone)]
pub(crate) struct NavGrid {
    min: Vec3,
    columns: usize,
    rows: usize,
    heights: Vec<Option<f32>>,
    /// Whether a neighbour of the cell cannot be stood on.
    tight: Vec<bool>,
}

/// The height of the ground at `at`, if a tank can stand there: with ground all
/// round its middle and clear of `obstacles`.
fn standing_height(
    scene: &Scene,
    surfaces: &HashSet<GameObject>,
    obstacles: &HashSet<GameObject>,
    at: Vec3,
) -> Option<f32> {
    let is_obstacle = |object| obstacles.contains(&object);
    let height = |at: Vec3| {
        let above = vec3(at.x, TOP, at.z);
        surface_height_below(scene, surfaces, above, TOP * 2.0)
    };
    let y = height(at)?;
    let footed = [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)]
        .into_iter()
        .all(|(x, z)| {
            height(at + vec3(x, 0.0, z) * FOOTING).is_some_and(|other| (other - y).abs() < STEP)
        });
    let blocked = || {
        scene
            .physics()
            .intersect_shape(
                ColliderShape::Cuboid {
                    half_extents: vec3(CLEARANCE, 0.5, CLEARANCE),
                },
                vec3(at.x, y + 0.7, at.z),
                UnitQuaternion::identity(),
                PhysicsQuery::in_groups(HULL).filtered(&is_obstacle),
            )
            .is_some()
    };
    (footed && !blocked()).then_some(y)
}

impl NavGrid {
    /// Samples `scene`'s ground, or `None` without any.
    pub fn build(scene: &Scene) -> Option<Self> {
        let surfaces = drive_surfaces(scene);
        let (least, most) = surfaces
            .iter()
            .filter_map(|&surface| scene.physics().collider_bounds(surface))
            .reduce(|all, one| (all.0.inf(&one.0), all.1.sup(&one.1)))?;
        let min = vec3(least.x, 0.0, least.z);
        let columns = ((most.x - min.x) / CELL).ceil() as usize + 1;
        let rows = ((most.z - min.z) / CELL).ceil() as usize + 1;
        let mut grid = Self {
            min,
            columns,
            rows,
            heights: vec![None; columns * rows],
            tight: vec![false; columns * rows],
        };
        grid.sample(scene, 0..columns, 0..rows);
        Some(grid)
    }

    /// The grid with the ground round the box from `least` to `most` sampled
    /// anew.
    pub fn resampled(&self, scene: &Scene, least: Vec3, most: Vec3) -> Self {
        // As far as something in the box can be in a tank's way.
        let margin = CLEARANCE + CELL;
        let cells = |from: f32, to: f32, min: f32, count: usize| {
            let index = |at: f32| ((at - min) / CELL).max(0.0) as usize;
            index(from - margin).min(count)..(index(to + margin) + 2).min(count)
        };
        let mut grid = self.clone();
        grid.sample(
            scene,
            cells(least.x, most.x, self.min.x, self.columns),
            cells(least.z, most.z, self.min.z, self.rows),
        );
        grid
    }

    /// Samples the cells in `columns` and `rows`.
    fn sample(&mut self, scene: &Scene, columns: Range<usize>, rows: Range<usize>) {
        let surfaces = drive_surfaces(scene);
        // A raised wall is gone again before the ground is next sampled.
        let mut obstacles = hull_obstacles(scene);
        obstacles.retain(|&obstacle| !scene.has::<ComponentRaisedWall>(obstacle));
        for row in rows.clone() {
            for column in columns.clone() {
                let at = self.min + vec3(column as f32, 0.0, row as f32) * CELL;
                self.heights[row * self.columns + column] =
                    standing_height(scene, &surfaces, &obstacles, at);
            }
        }
        // A cell beside the sampled ones may have gained or lost a neighbour.
        for row in rows.start.saturating_sub(1)..(rows.end + 1).min(self.rows) {
            for column in columns.start.saturating_sub(1)..(columns.end + 1).min(self.columns) {
                let cell = row * self.columns + column;
                self.tight[cell] = self.neighbours(cell).count() < 8;
            }
        }
    }

    fn center(&self, cell: usize) -> Vec3 {
        let (column, row) = (cell % self.columns, cell / self.columns);
        self.min
            + vec3(column as f32, 0.0, row as f32) * CELL
            + Vec3::y() * self.heights[cell].unwrap_or(0.0)
    }

    fn cell(&self, at: Vec3) -> Option<usize> {
        let offset = (at - self.min) / CELL;
        let (column, row) = (offset.x.round(), offset.z.round());
        (column >= 0.0
            && row >= 0.0
            && (column as usize) < self.columns
            && (row as usize) < self.rows)
            .then(|| row as usize * self.columns + column as usize)
    }

    /// Whether a tank can stand at `at`.
    #[cfg(test)]
    pub fn is_open(&self, at: Vec3) -> bool {
        self.cell(at)
            .is_some_and(|cell| self.heights[cell].is_some())
    }

    /// The cells next to `cell` a tank can drive on to from it, and whether
    /// each lies across a corner.
    fn neighbours(&self, cell: usize) -> impl Iterator<Item = (usize, bool)> + '_ {
        let (column, row) = ((cell % self.columns) as i64, (cell / self.columns) as i64);
        let open = move |x: i64, z: i64| -> Option<usize> {
            let (x, z) = (column + x, row + z);
            let inside = x >= 0 && z >= 0 && x < self.columns as i64 && z < self.rows as i64;
            let next = inside.then(|| z as usize * self.columns + x as usize)?;
            let rise = self.heights[next]? - self.heights[cell]?;
            (rise.abs() < STEP).then_some(next)
        };
        (-1..=1)
            .flat_map(|z| (-1..=1).map(move |x| (x, z)))
            .filter(|&offset| offset != (0, 0))
            .filter_map(move |(x, z)| {
                let next = open(x, z)?;
                let corner = x != 0 && z != 0;
                // Not between two cells that only touch at a corner.
                (!corner || open(x, 0).is_some() && open(0, z).is_some()).then_some((next, corner))
            })
    }

    /// The nearest cell to `at` a tank can stand on.
    fn nearest(&self, at: Vec3) -> Option<usize> {
        if let Some(cell) = self.cell(at).filter(|&cell| self.heights[cell].is_some()) {
            return Some(cell);
        }
        (0..self.heights.len())
            .filter(|&cell| self.heights[cell].is_some())
            .map(|cell| (cell, (self.center(cell) - at).xz().magnitude_squared()))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(cell, _)| cell)
    }

    /// The nearest place to `at` a tank can stand.
    pub fn nearest_ground(&self, at: Vec3) -> Option<Vec3> {
        self.nearest(at).map(|cell| self.center(cell))
    }

    /// The shortest way from `from` to `to`, keeping off edges and walls
    /// where there is room, or `None` without one.
    pub fn path(&self, from: Vec3, to: Vec3) -> Option<Vec<Vec3>> {
        const STRAIGHT: u32 = 10;
        const DIAGONAL: u32 = 14;
        let (start, goal) = (self.nearest(from)?, self.nearest(to)?);
        let estimate = |cell: usize| {
            let x = (cell % self.columns).abs_diff(goal % self.columns) as u32;
            let z = (cell / self.columns).abs_diff(goal / self.columns) as u32;
            STRAIGHT * x.max(z) + (DIAGONAL - STRAIGHT) * x.min(z)
        };
        let mut cost = vec![u32::MAX; self.heights.len()];
        let mut before = vec![usize::MAX; self.heights.len()];
        let mut open = BinaryHeap::from([(Reverse(estimate(start)), start)]);
        cost[start] = 0;
        while let Some((Reverse(rank), cell)) = open.pop() {
            if cell == goal {
                let mut path = vec![self.center(goal)];
                let mut at = goal;
                while at != start {
                    at = before[at];
                    path.push(self.center(at));
                }
                path.reverse();
                return Some(path);
            }
            if rank > cost[cell] + estimate(cell) {
                continue;
            }
            for (next, corner) in self.neighbours(cell) {
                let way = if corner { DIAGONAL } else { STRAIGHT };
                let tight = if self.tight[next] { TIGHT_COST } else { 0 };
                let total = cost[cell] + way + tight;
                if total < cost[next] {
                    cost[next] = total;
                    before[next] = cell;
                    open.push((Reverse(total + estimate(next)), next));
                }
            }
        }
        None
    }

    /// Whether a tank can drive straight from `from` to `to`.
    fn straight(&self, from: Vec3, to: Vec3) -> bool {
        let steps = ((to - from).xz().magnitude() / (CELL * 0.5))
            .ceil()
            .max(1.0) as usize;
        let mut last: Option<f32> = None;
        (0..=steps).all(|i| {
            let at = from.lerp(&to, i as f32 / steps as f32);
            let Some(height) = self.cell(at).and_then(|cell| self.heights[cell]) else {
                // It may set out from a spot too tight to stand on.
                return i < 3;
            };
            let level = last.is_none_or(|last| (height - last).abs() < STEP);
            last = Some(height);
            level
        })
    }

    /// Where to head now to get from `from` to `to`: the furthest point of
    /// the way, within `reach` metres, that lies straight ahead.
    pub fn waypoint(&self, from: Vec3, to: Vec3, reach: f32) -> Option<Vec3> {
        let path = self.path(from, to)?;
        let ahead = path
            .iter()
            .take_while(|at| (**at - from).xz().magnitude() <= reach)
            .filter(|at| self.straight(from, **at))
            .last();
        ahead.or(path.get(1)).or(path.last()).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::NavGrid;
    use nalgebra_glm::vec3;

    /// Two banks, x under 4 and over 6, joined by a bridge at z = 10.
    fn banks() -> NavGrid {
        let (columns, rows) = (12, 16);
        let mut grid = NavGrid {
            min: vec3(0.0, 0.0, 0.0),
            columns,
            rows,
            heights: (0..columns * rows)
                .map(|i| {
                    let (x, z) = (i % columns, i / columns);
                    (!(5..=7).contains(&x) || z == 13).then_some(0.0)
                })
                .collect(),
            tight: vec![false; columns * rows],
        };
        grid.tight = (0..columns * rows)
            .map(|cell| grid.neighbours(cell).count() < 8)
            .collect();
        grid
    }

    #[test]
    fn the_way_across_the_water_goes_over_the_bridge() {
        let grid = banks();
        let (from, to) = (vec3(1.5, 0.0, 1.5), vec3(7.5, 0.0, 1.5));
        let path = grid.path(from, to).unwrap();
        assert!(path.iter().all(|&at| grid.is_open(at)));
        assert!(path.iter().any(|at| (at.z - 9.75).abs() < 0.01));
        // It heads for the bridge, not for the far bank.
        let next = grid.waypoint(from, to, 8.0).unwrap();
        assert!(next.x < 3.8 && next.z > 5.0, "{next:?}");
        // From the water, the way back is to the nearer bank.
        assert!(grid.nearest_ground(vec3(4.0, -1.0, 3.0)).unwrap().x < 4.0);
    }
}
