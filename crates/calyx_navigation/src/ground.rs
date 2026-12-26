//! The height of the ground inside a polygon, whose corners alone say nothing
//! about a hill between them.

use nalgebra_glm::{vec3, Vec3};
use rerecast::{CompactHeightfield, RegionId};

use crate::mesh::height_in_triangle;

/// How far apart, in cells, a triangle is compared with the ground.
const SAMPLE_CELLS: f32 = 3.0;
/// How far, in cells, a triangle may be above or below the ground. On the
/// steepest slopes the grid itself is off by about this much.
const MAX_ERROR: f32 = 2.0;
/// The longest edge, in cells, of a triangle that is not split further.
const MIN_EDGE_CELLS: f32 = 6.0;

/// Triangles that cover a convex polygon and follow the ground of its region.
/// The corners and the triangles go counter-clockwise.
pub(crate) fn triangles(
    corners: &[Vec3],
    field: &CompactHeightfield,
    region: RegionId,
) -> Vec<[Vec3; 3]> {
    let ground = Ground { field, region };
    let mut open: Vec<_> = corners[1..]
        .windows(2)
        .map(|pair| [corners[0], pair[0], pair[1]])
        .collect();
    let mut done = Vec::with_capacity(open.len());
    while let Some(triangle) = open.pop() {
        // The corners from the start of the longest edge on.
        let [a, b, c] = (0..3)
            .map(|first| [0, 1, 2].map(|corner| triangle[(first + corner) % 3]))
            .max_by(|one, other| flat_length(one).total_cmp(&flat_length(other)))
            .unwrap_or(triangle);
        let min_edge = MIN_EDGE_CELLS * field.cell_size;
        if flat_length(&[a, b, c]) <= min_edge || ground.is_followed_by(triangle) {
            done.push(triangle);
            continue;
        }
        let mut middle = (a + b) * 0.5;
        if let Some(height) = ground.height(middle.x, middle.z) {
            middle.y = height;
        }
        open.extend([[a, middle, c], [middle, b, c]]);
    }
    done
}

/// The length of the first edge, seen from above.
fn flat_length([a, b, _]: &[Vec3; 3]) -> f32 {
    (b.x - a.x).hypot(b.z - a.z)
}

/// The ground of one region, which has at most one height at any place.
struct Ground<'a> {
    field: &'a CompactHeightfield,
    region: RegionId,
}

impl Ground<'_> {
    fn is_followed_by(&self, triangle: [Vec3; 3]) -> bool {
        let spacing = SAMPLE_CELLS * self.field.cell_size;
        let max_error = MAX_ERROR * self.field.cell_height;
        let [a, b, c] = triangle;
        let min = nalgebra_glm::min2(&nalgebra_glm::min2(&a, &b), &c);
        let max = nalgebra_glm::max2(&nalgebra_glm::max2(&a, &b), &c);
        let steps = |length: f32| 0..=(length / spacing) as u32;
        steps(max.x - min.x).all(|x| {
            steps(max.z - min.z).all(|z| {
                let x = min.x + x as f32 * spacing;
                let z = min.z + z as f32 * spacing;
                let Some(height) = height_in_triangle(triangle, vec3(x, 0.0, z)) else {
                    return true;
                };
                self.height(x, z)
                    .is_none_or(|ground| (ground - height).abs() <= max_error)
            })
        })
    }

    /// `None` outside the region. A polygon's edge can be a little outside.
    fn height(&self, x: f32, z: f32) -> Option<f32> {
        let min = self.field.aabb.min;
        let cell = |distance: f32, count: u16| {
            let cell = (distance / self.field.cell_size) as u16;
            (distance >= 0.0 && cell < count).then_some(cell)
        };
        let cell = self.field.cell_at(
            cell(x - min.x, self.field.width)?,
            cell(z - min.z, self.field.height)?,
        );
        self.field.spans[cell.index_range()]
            .iter()
            .find(|span| span.region == self.region)
            .map(|span| min.y + f32::from(span.y) * self.field.cell_height)
    }
}
