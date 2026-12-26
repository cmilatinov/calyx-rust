//! Generating a [`NavMesh`]: the shapes become height spans on a grid, and
//! Recast turns those into polygons.

use glam::{Vec3 as GlamVec3, Vec3A};
use nalgebra_glm::{vec3, Vec3};
use rerecast::{
    Aabb3d, AreaType, BuildContoursFlags, CompactHeightfield, Heightfield, HeightfieldBuilder,
    PolygonNavmesh, Span,
};

use crate::NavMesh;

/// Cells along the agent's radius. Recast suggests two or three.
const CELLS_PER_RADIUS: f32 = 3.0;
/// The most grid columns a box may take, 2048 on each side when it is square.
/// Every column costs memory before any shape is looked at.
const MAX_COLUMNS: f32 = 2048.0 * 2048.0;
/// The tallest box, in cells. With [`MAX_LAYERS_OUTSIDE`] on both sides of it a
/// height still fits Recast's 16 bits.
const MAX_LAYERS: f32 = 30_000.0;
/// How far below and above the box, in cells, a shape keeps its form. What is
/// further away is moved to that distance.
const MAX_LAYERS_OUTSIDE: f32 = 17_000.0;
/// Separate areas with fewer cells than this are left out: about one square
/// of the agent's radius.
const MIN_REGION_CELLS: u16 = 9;
/// Regions smaller than this join a neighbour, which gives fewer polygons.
const MERGE_REGION_CELLS: u16 = 400;
/// How far, in cells, a polygon's edge may stray from the grid's outline.
const MAX_EDGE_ERROR: f32 = 1.3;
/// The longest polygon edge along an outline, in cells.
const MAX_EDGE_CELLS: u16 = 36;
const MAX_POLYGON_VERTICES: u16 = 6;

/// The size of what walks on a mesh, in world units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Agent {
    /// Its distance from the centre to its side. The mesh keeps this far from
    /// walls and ledges.
    pub radius: f32,
    /// The clearance it needs above the ground.
    pub height: f32,
    /// The highest step it climbs.
    ///
    /// The grid cannot tell a step from a slope within one cell, so a step as
    /// high as `max_slope` rises over a third of `radius` always counts as
    /// climbable.
    pub step_height: f32,
    /// The steepest ground it walks on, in radians from level.
    pub max_slope: f32,
}

impl Agent {
    /// The width of a cell of the grid that its mesh is generated on. The
    /// mesh's edges are about this exact.
    pub fn cell_size(&self) -> f32 {
        self.radius / CELLS_PER_RADIUS
    }
}

/// The world-space box a mesh is generated in. The mesh ends the agent's
/// radius before its sides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WalkBox {
    pub min: Vec3,
    pub max: Vec3,
}

/// Something solid to walk on or around, in world space.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    /// Its surface. The corners of a triangle go counter-clockwise when seen
    /// from outside: only a side that faces up can be walked on.
    pub triangles: Vec<[Vec3; 3]>,
    /// Whether the triangles enclose a convex solid. Its inside is then
    /// filled. The inside of any other shape counts as empty, so a mesh can
    /// have ground there.
    pub is_convex: bool,
}

/// Why no mesh was generated.
#[derive(Debug, thiserror::Error)]
pub enum GenerateError {
    #[error("the agent's radius and height must be above zero, its step height at least zero, and its slope from 0 to below 90 degrees")]
    InvalidAgent,
    #[error("the box must have a size above zero on every axis")]
    InvalidBox,
    #[error(
        "the box is too large for an agent this small: it takes {width} x {depth} x {height} \
         cells of {cell_size} units. Make the box smaller or the agent's radius larger"
    )]
    BoxTooLarge {
        width: u64,
        depth: u64,
        height: u64,
        cell_size: f32,
    },
    #[error("the generator failed: {0}")]
    Generator(String),
}

impl NavMesh {
    /// Generates the mesh that `agent` can walk on inside `walk_box`, among
    /// `shapes`. The mesh is empty when there is no such ground.
    ///
    /// The result does not depend on the order of the shapes.
    pub fn generate(
        shapes: &[Shape],
        walk_box: &WalkBox,
        agent: &Agent,
    ) -> Result<Self, GenerateError> {
        let grid = Grid::new(walk_box, agent)?;
        let mut layers = Vec::new();
        for shape in shapes {
            grid.add_layers(shape, agent, &mut layers)?;
        }
        let field = grid.heightfield(layers, grid.climb(agent))?;
        let polygons = grid.polygons(field, agent)?;
        Ok(polygons.map_or_else(
            || NavMesh::empty(agent),
            |(polygons, field)| NavMesh::from_recast(&polygons, &field, agent),
        ))
    }
}

/// A solid stretch of one grid column, in cells above the grid's floor. It can
/// end above the grid. The order of the fields sorts layers by column and then from the bottom up.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Layer {
    column: u32,
    bottom: u16,
    top: u16,
    is_walkable: bool,
}

struct Grid {
    min: Vec3,
    cell_size: f32,
    cell_height: f32,
    width: u32,
    depth: u32,
    height: u16,
}

impl Grid {
    fn new(walk_box: &WalkBox, agent: &Agent) -> Result<Self, GenerateError> {
        let is_positive = |value: f32| value.is_finite() && value > 0.0;
        if !is_positive(agent.radius)
            || !is_positive(agent.height)
            || !(agent.step_height.is_finite() && agent.step_height >= 0.0)
            || !(0.0..std::f32::consts::FRAC_PI_2).contains(&agent.max_slope)
        {
            return Err(GenerateError::InvalidAgent);
        }
        let size = walk_box.max - walk_box.min;
        if !size.iter().copied().all(is_positive) {
            return Err(GenerateError::InvalidBox);
        }
        let cell_size = agent.cell_size();
        let cell_height = cell_size * 0.5;
        let cells = vec3(
            (size.x / cell_size).ceil(),
            (size.y / cell_height).ceil(),
            (size.z / cell_size).ceil(),
        );
        if cells.x * cells.z > MAX_COLUMNS
            || cells.x.max(cells.z) > f32::from(u16::MAX)
            || cells.y > MAX_LAYERS
        {
            return Err(GenerateError::BoxTooLarge {
                width: cells.x as u64,
                depth: cells.z as u64,
                height: cells.y as u64,
                cell_size,
            });
        }
        Ok(Self {
            min: walk_box.min,
            cell_size,
            cell_height,
            width: cells.x as u32,
            depth: cells.z as u32,
            height: cells.y as u16,
        })
    }

    /// Adds the stretches of the grid's columns that `shape` fills.
    fn add_layers(
        &self,
        shape: &Shape,
        agent: &Agent,
        layers: &mut Vec<Layer>,
    ) -> Result<(), GenerateError> {
        let triangles = || {
            shape
                .triangles
                .iter()
                .filter(|triangle| triangle.iter().flatten().all(|value| value.is_finite()))
        };
        let Some((min, max)) = bounds(triangles().flatten()) else {
            return Ok(());
        };
        let first = (min - self.min) / self.cell_size;
        let last = (max - self.min) / self.cell_size;
        if last.x < 0.0
            || last.z < 0.0
            || first.x >= self.width as f32
            || first.z >= self.depth as f32
        {
            return Ok(());
        }
        let (x0, x1) = (first.x.max(0.0) as u32, (last.x as u32).min(self.width - 1));
        let (z0, z1) = (first.z.max(0.0) as u32, (last.z as u32).min(self.depth - 1));

        // A grid of its own, on the same cells. It reaches as far down and up
        // as the shape, so that a solid that sticks out of the box is filled
        // to the box's edge.
        let below = ((self.min.y - min.y) / self.cell_height)
            .ceil()
            .clamp(0.0, MAX_LAYERS_OUTSIDE);
        let above = ((max.y - self.min.y) / self.cell_height)
            .ceil()
            .clamp(1.0, f32::from(self.height) + MAX_LAYERS_OUTSIDE);
        let corner = |x: u32, y: f32, z: u32| {
            GlamVec3::new(
                self.min.x + x as f32 * self.cell_size,
                self.min.y + y * self.cell_height,
                self.min.z + z as f32 * self.cell_size,
            )
        };
        let mut field =
            self.recast_field(corner(x0, -below, z0), corner(x1 + 1, above + 1.0, z1 + 1))?;
        let (lowest, highest) = (
            self.min.y - below * self.cell_height,
            self.min.y + above * self.cell_height,
        );
        let flattest = agent.max_slope.cos();
        for triangle in triangles() {
            let normal = (triangle[1] - triangle[0]).cross(&(triangle[2] - triangle[0]));
            // The tolerance lets ground at exactly the steepest slope count.
            let is_walkable = normal.y > 0.0 && normal.y >= normal.magnitude() * (flattest - 1e-4);
            let area = area(is_walkable);
            let corners = triangle
                .map(|corner| Vec3A::new(corner.x, corner.y.clamp(lowest, highest), corner.z));
            field
                .rasterize_triangle(corners, area, 0)
                .map_err(generator)?;
        }

        for z in 0..field.height {
            for x in 0..field.width {
                let column = (z0 + z as u32) * self.width + x0 + x as u32;
                let mut spans = Vec::new();
                let mut next = field.span_key_at(x, z);
                while let Some(key) = next {
                    let span = field.span(key);
                    spans.push((span.min, span.max, span.area.is_walkable()));
                    next = span.next;
                }
                if shape.is_convex {
                    if let (Some(bottom), Some(top)) = (spans.first(), spans.last()) {
                        spans = vec![(bottom.0, top.1, top.2)];
                    }
                }
                for (bottom, top, is_walkable) in spans {
                    let bottom = i32::from(bottom) - below as i32;
                    let top = i32::from(top) - below as i32;
                    let height = i32::from(self.height);
                    if top < 0 || bottom >= height {
                        continue;
                    }
                    layers.push(Layer {
                        column,
                        bottom: bottom.max(0) as u16,
                        top: top as u16,
                        is_walkable,
                    });
                }
            }
        }
        Ok(())
    }

    /// How many cells an agent climbs, at a step or on the steepest slope, from
    /// one column to the next.
    fn climb(&self, agent: &Agent) -> u16 {
        let slope = self.layers(self.slope_rise(agent)).ceil() as u16;
        self.step(agent).max(slope)
    }

    fn step(&self, agent: &Agent) -> u16 {
        // The small addition keeps a step of exactly two cells at two.
        (self.layers(agent.step_height) + 1e-3).floor() as u16
    }

    /// How much the steepest slope rises from one column to the next.
    fn slope_rise(&self, agent: &Agent) -> f32 {
        self.cell_size * agent.max_slope.tan()
    }

    /// `length` in cells, going up.
    fn layers(&self, length: f32) -> f32 {
        (length / self.cell_height).clamp(0.0, MAX_LAYERS)
    }

    /// Recast's form of `layers`, with those that touch joined into one. The
    /// joined one is walkable when a walkable one ends at most `climb` below its
    /// top. A step's edge needs that, where a column can hold the ground and the
    /// step's steep side but nothing of its top.
    fn heightfield(
        &self,
        mut layers: Vec<Layer>,
        climb: u16,
    ) -> Result<Heightfield, GenerateError> {
        layers.sort_unstable();
        let mut joined: Vec<Layer> = Vec::new();
        // The highest walkable top in the last one of `joined`.
        let mut ground = None;
        for layer in layers {
            let walkable_top = layer.is_walkable.then_some(layer.top);
            match joined.last_mut() {
                Some(last) if last.column == layer.column && layer.bottom <= last.top => {
                    last.top = last.top.max(layer.top);
                    ground = ground.max(walkable_top);
                }
                _ => {
                    joined.push(layer);
                    ground = walkable_top;
                }
            }
            if let Some(last) = joined.last_mut() {
                last.is_walkable = ground.is_some_and(|ground| last.top - ground <= climb);
            }
        }

        let max = GlamVec3::new(
            self.min.x + self.width as f32 * self.cell_size,
            self.min.y + f32::from(self.height) * self.cell_height,
            self.min.z + self.depth as f32 * self.cell_size,
        );
        let min = GlamVec3::new(self.min.x, self.min.y, self.min.z);
        let mut field = self.recast_field(min, max)?;
        // From the top down, so each span knows the one above it.
        for layer in joined.iter().rev() {
            let column = layer.column as usize;
            let next = field.spans[column];
            let key = field.allocated_spans.insert(Span {
                min: layer.bottom,
                max: layer.top.min(self.height),
                // Above the grid nothing is known.
                area: area(layer.is_walkable && layer.top <= self.height),
                next,
            });
            field.spans[column] = Some(key);
        }
        Ok(field)
    }

    /// The polygons of the walkable ground and the grid they come from, or
    /// `None` when there is none.
    fn polygons(
        &self,
        mut field: Heightfield,
        agent: &Agent,
    ) -> Result<Option<(PolygonNavmesh, CompactHeightfield)>, GenerateError> {
        let height = self.layers(agent.height).ceil().max(3.0) as u16;
        let climb = self.climb(agent);
        // This filter compares the cells on both sides of one.
        let slope = self.layers(self.slope_rise(agent) * 2.0).ceil() as u16;
        let ledge = self.step(agent).max(slope);

        field.filter_low_hanging_walkable_obstacles(climb);
        field.filter_ledge_spans(height, ledge);
        field.filter_walkable_low_height_spans(height);
        let mut field = field.into_compact(height, climb).map_err(generator)?;
        field.erode_walkable_area(CELLS_PER_RADIUS as u16);
        if !field.areas.iter().any(AreaType::is_walkable) {
            return Ok(None);
        }
        field.build_distance_field();
        field
            .build_regions(0, MIN_REGION_CELLS, MERGE_REGION_CELLS)
            .map_err(generator)?;
        let contours = field.build_contours(
            MAX_EDGE_ERROR,
            MAX_EDGE_CELLS,
            BuildContoursFlags::default(),
        );
        if contours.contours.is_empty() {
            return Ok(None);
        }
        let polygons = contours
            .into_polygon_mesh(MAX_POLYGON_VERTICES)
            .map_err(generator)?;
        Ok(Some((polygons, field)))
    }

    fn recast_field(&self, min: GlamVec3, max: GlamVec3) -> Result<Heightfield, GenerateError> {
        HeightfieldBuilder {
            aabb: Aabb3d { min, max },
            cell_size: self.cell_size,
            cell_height: self.cell_height,
        }
        .build()
        .map_err(generator)
    }
}

fn area(is_walkable: bool) -> AreaType {
    if is_walkable {
        AreaType::DEFAULT_WALKABLE
    } else {
        AreaType::NOT_WALKABLE
    }
}

fn generator(error: impl std::fmt::Display) -> GenerateError {
    GenerateError::Generator(error.to_string())
}

fn bounds<'a>(points: impl Iterator<Item = &'a Vec3>) -> Option<(Vec3, Vec3)> {
    points.fold(None, |bounds, point| {
        let (min, max) = bounds.unwrap_or((*point, *point));
        Some((
            nalgebra_glm::min2(&min, point),
            nalgebra_glm::max2(&max, point),
        ))
    })
}

#[cfg(test)]
mod tests;
