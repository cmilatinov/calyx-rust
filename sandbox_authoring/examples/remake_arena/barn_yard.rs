//! The northeast corner, the barn yard (#579): a red barn against the
//! platform's south ramp, its door gable facing the feed yard at the ramp's
//! foot; a smaller stable square to it in the lobe north of the platform;
//! the tall silo in the cove by the east border; and a fenced paddock under
//! the lobe's north wall, with more paddocks and bales framing the lobe
//! outside its wall. The feed yard in front of the barn's door is left
//! open, worn dirt (`layout::FOOTPRINTS`' `Barn`), a clearing objectives
//! can use.
//!
//! The buildings stand square to each other: the barn's ridge runs north to
//! south, the stable's east to west. The barn, the stable and the silo stop
//! tanks, rounds and sight like any cover. The paddock's rail fence stops
//! tanks only, like the bridges' rails: rounds and sight cross it, so the
//! lobe keeps its long sightlines; it leaves a gate wider than a tank.
//!
//! The troughs, bales and crate are loose furniture that may become
//! physical objects: each stands alone in open ground, at least a tank's
//! width clear of everything, so pushed about it jams no lane, and no lane
//! or cover depends on it. Positions are in the Arena's frame.

use calyx_engine::component::{ColliderShape, ComponentCollider};
use calyx_engine::scene::GameObject;
use nalgebra_glm::{vec2, vec3, Vec2, Vec3};
use sandbox::collision::TANK_BLOCKER;

use super::{border, farmland::Creek, obstacles::blocking_shells, Author};

/// The barn: its centre and yaw. Its ridge runs north to south along the
/// south ramp's west kerb, which its east wall meets, its door gable (the
/// model's +X) facing south over the feed yard. Tanks pass it on the
/// creek's side.
pub const BARN: (f32, f32, f32) = (14.9, 15.3, 90.0);
/// The barn's walls, the solid: length (its X), height and depth (its Z).
pub const BARN_WALLS: Vec3 = Vec3::new(6.6, 3.2, 4.6);

/// The stable: the barn's model at this scale, its centre and yaw, square
/// to the barn, its door gable facing east along the lobe.
const STABLE_SCALE: f32 = 0.62;
const STABLE: (f32, f32, f32) = (30.4, 32.6, 0.0);

/// The silo's centre, in the cove by the east border, and the radius of its
/// solid, round its tower and footing. Its back meets the cove's wall; it
/// leaves a lane more than 6 m wide to the south ramp's kerb, the way round
/// the platform's east side to the lobe.
pub const SILO: Vec2 = Vec2::new(31.27, 15.12);
const SILO_RADIUS: f32 = 1.9;

/// The loose furniture, `(model, name, x, z, yaw)`: a trough in the
/// paddock and a bale in the open lobe east of the stable, each alone in
/// open ground.
const PROPS: [(&str, &str, f32, f32, f32); 2] = [
    ("feed_trough", "Paddock Trough", 20.2, 38.2, 0.0),
    ("hay_bale", "Lobe Hay Bale", 36.0, 27.5, 40.0),
];

/// The paddock's rail fence inside the pen, runs of straight stretches
/// through their points: a V at 43 and 38 degrees under the lobe's north
/// wall, the wall closing the paddock behind it, open at the V's foot by a
/// gate wider than a tank. Each stretch is kit modules, stretched.
const PADDOCK_FENCES: [&[(f32, f32)]; 2] =
    [&[(18.8, 33.8), (12.9, 38.6)], &[(22.4, 34.6), (25.1, 36.7)]];

/// Outside the lobe's wall, decoration only: paddock fences, runs of
/// straight stretches through their points, and a stack of bales and loose
/// bales, `(x, z, yaw)`.
const OUTSIDE_FENCES: [&[(f32, f32)]; 2] = [
    &[(13.0, 46.5), (21.5, 47.5), (28.5, 44.5), (35.0, 44.0)],
    &[(38.0, 41.5), (42.0, 36.5), (46.0, 33.0), (45.5, 28.5)],
];
const OUTSIDE_BALES: [(f32, f32, f32); 5] = [
    (23.5, 50.0, 20.0),
    (24.9, 49.6, 20.0),
    (24.2, 51.0, 20.0),
    (36.5, 47.0, 75.0),
    (44.0, 31.0, 30.0),
];

impl Author {
    /// The barn yard: the barn, the stable, the silo, their furniture, the
    /// paddock and the framing outside the lobe.
    pub fn barn_yard(&mut self, creek: &Creek) {
        let (x, z, yaw) = BARN;
        self.prop("barn", "Arena Prop Barn", x, z, yaw);
        let (x, z, yaw) = STABLE;
        let stable = self.prop("barn", "Arena Prop Stable", x, z, yaw);
        let mut pose = self.scene.transform(stable);
        pose.scale = Vec3::repeat(STABLE_SCALE);
        self.scene.set_transform(stable, &pose.matrix());
        // Physics places a collider without its object's scale, so the
        // stable's walls override the barn's solid, about the same centre.
        let walls = BARN_WALLS * STABLE_SCALE;
        let (center, size) = blocking_shells(vec3(0.0, walls.y * 0.5, 0.0), walls);
        let height = size.y + 2.0 * (center.y - walls.y * 0.5);
        let solid = self
            .scene
            .descendants_with::<ComponentCollider>(stable)
            .next()
            .unwrap();
        self.scene
            .write_component::<ComponentCollider, _>(solid, |collider| {
                collider.shape = ColliderShape::Cuboid {
                    half_extents: vec3(walls.x, height, walls.z) * 0.5,
                };
            });
        self.obstacle(
            "silo",
            "Arena Prop Silo",
            vec3(SILO.x, 0.0, SILO.y),
            0.0,
            |author| {
                let title = "Arena Prop Silo";
                let silo = author.kit("silo", title, Vec3::zeros(), 0.0);
                author.round_collider(
                    silo,
                    &format!("{title} collision 0"),
                    (0.0, 0.0),
                    SILO_RADIUS,
                    3.0,
                );
                silo
            },
        );
        for &(model, name, x, z, yaw) in &PROPS {
            self.prop(model, &format!("Arena Cover {name}"), x, z, yaw);
        }
        let mut stretch = 0;
        for (i, points) in PADDOCK_FENCES.iter().enumerate() {
            for pair in points.windows(2) {
                let (a, b) = (vec2(pair[0].0, pair[0].1), vec2(pair[1].0, pair[1].1));
                assert!(
                    creek.beyond(a).min(creek.beyond(b)) > 3.0,
                    "paddock fence {i} stands by the creek"
                );
                self.paddock_fence(stretch, a, b);
                stretch += 1;
            }
        }
        let mut stretch = 0;
        for (i, points) in OUTSIDE_FENCES.iter().enumerate() {
            for pair in points.windows(2) {
                let (a, b) = (vec2(pair[0].0, pair[0].1), vec2(pair[1].0, pair[1].1));
                assert!(
                    border::beyond(a).min(border::beyond(b)) > 2.5,
                    "outside paddock fence {i} stands inside the border"
                );
                let name = format!("Arena Prop Outside Paddock Fence {stretch}");
                self.fence_run(self.arena, &name, a, b);
                stretch += 1;
            }
        }
        for (i, &(x, z, yaw)) in OUTSIDE_BALES.iter().enumerate() {
            assert!(
                border::beyond(vec2(x, z)) > 2.5,
                "outside bale {i} stands inside the border"
            );
            self.kit(
                "hay_bale",
                &format!("Arena Prop Outside Hay Bale {i}"),
                vec3(x, 0.0, z),
                yaw,
            );
        }
    }

    /// The paddock's stretch of fence `index`, from `a` to `b` inside the
    /// pen: an obstacle of its own length, with one solid along it, that
    /// stops tanks but lets rounds and sight through, as the bridges' rails
    /// do.
    fn paddock_fence(&mut self, index: usize, a: Vec2, b: Vec2) {
        let along = b - a;
        let middle = (a + b) * 0.5;
        self.obstacle(
            &format!("paddock_fence_{index}"),
            &format!("Arena Prop Paddock Fence {index}"),
            vec3(middle.x, 0.0, middle.y),
            (-along.y).atan2(along.x).to_degrees(),
            |author| {
                let title = "Arena Prop Paddock Fence";
                let length = along.norm();
                let root = author.object(title, author.arena, Vec3::zeros());
                let end = vec2(length * 0.5, 0.0);
                author.fence_run(root, title, -end, end);
                let solid = author.collider(
                    root,
                    &format!("Arena Paddock Fence {index}"),
                    vec3(0.0, 0.6, 0.0),
                    vec3(length + 0.2, 1.2, 0.3),
                );
                author
                    .scene
                    .write_component::<ComponentCollider, _>(solid, |collider| {
                        collider.groups = TANK_BLOCKER;
                    });
                root
            },
        );
    }

    /// The meshes of a stretch of fence from `a` to `b` in `parent`'s
    /// frame, `{name} Piece ...`: the kit's 4 m fence modules stretched to
    /// fill it.
    fn fence_run(&mut self, parent: GameObject, name: &str, a: Vec2, b: Vec2) {
        let along = b - a;
        let length = along.norm();
        let yaw = (-along.y).atan2(along.x).to_degrees();
        let modules = (length / 4.0).round().max(1.0) as usize;
        let step = length / modules as f32;
        for k in 0..modules {
            let at = a + along * ((k as f32 + 0.5) / modules as f32);
            let piece = self.kit_under(
                parent,
                "fence",
                &format!("{name} Piece {k}"),
                vec3(at.x, 0.0, at.y),
                yaw,
            );
            let mut pose = self.scene.transform(piece);
            pose.scale = vec3(step / 4.0, 1.0, 1.0);
            self.scene.set_transform(piece, &pose.matrix());
        }
    }
}
