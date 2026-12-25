//! The arena's obstacles as prefabs: each holds its kit model's meshes and
//! the fewest box or capsule colliders that keep its blocking footprint,
//! and the arena places linked instances of it. A fix to a shape is made
//! once, here, and reaches every instance.
//!
//! The prefabs are written to `assets/game/prefabs/obstacles/<palette>/`, a
//! file per obstacle, with ids that derive from its name. They hold a copy
//! of the kit prefab's parts, so run `remake_arena` after regenerating a
//! kit model. Dressing no tank reaches, such as the trees outside the
//! border, places the kit prefab itself, which has no collider.
//!
//! A collider keeps the name its prefab gives it, and vision goes by that
//! name (`sandbox/src/vision.rs`): `Arena Cover` colliders are outlined on
//! the minimap, and those of crates, the supply shed, hedgerows, the
//! windmill and walls block sight.

use std::rc::Rc;

use calyx_authoring::TYPE_PREFAB;
use calyx_engine::component::{ColliderShape, ComponentCollider, Orientation};
use calyx_engine::scene::{GameObject, Prefab};
use calyx_engine::utils::Uuid;
use nalgebra_glm::{vec3, Vec3};

use super::{asset_meta, barn_yard, farmland, orchard, read_prefab, remap, stable, Author};

/// An obstacle's prefab asset and its id.
pub type Obstacle = (Uuid, Rc<Prefab>);

/// Top of every obstacle collider above the ground the obstacle stands on.
/// Rounds fly at the gun's height, about 1.6 m with a 0.18 m radius, above
/// the ground under the shooter and under the aim point, so cover drawn
/// lower than that would let them pass over it.
const SHELL_BLOCKING_TOP: f32 = 2.0;

/// Stretches a solid upward to [`SHELL_BLOCKING_TOP`] in its prop's frame,
/// keeping its bottom and footprint, so rounds stop at the obstacle instead
/// of flying over it. The frame's origin is the ground the prop stands on,
/// so cover on a raised deck rises above the deck, not above the floor.
pub fn blocking_shells(center: Vec3, size: Vec3) -> (Vec3, Vec3) {
    let bottom = center.y - size.y * 0.5;
    let top = (center.y + size.y * 0.5).max(SHELL_BLOCKING_TOP);
    (
        vec3(center.x, (bottom + top) * 0.5, center.z),
        vec3(size.x, top - bottom, size.z),
    )
}

/// The name of a kit model's obstacle and its one box, `(name, centre,
/// size)`, before [`blocking_shells`] raises it. Decoration such as leaves,
/// lifting loops, sails, a hose and a ladder reaches past it.
pub fn solid(model: &str) -> (&'static str, Vec3, Vec3) {
    let on_ground =
        |width, height: f32, depth| (vec3(0.0, height * 0.5, 0.0), vec3(width, height, depth));
    let (name, (center, size)) = match model {
        // The foot: raised to the shell-blocking top, it covers the
        // tapered body above it.
        "barrier_hazard" => ("Arena Cover Hazard Barrier", on_ground(2.55, 0.16, 1.12)),
        "barrier_plain" => ("Arena Cover Plain Barrier", on_ground(2.55, 0.16, 1.12)),
        "crate_framed" => ("Arena Cover Framed Crate", on_ground(1.1, 1.1, 1.1)),
        "crate_large" => ("Arena Cover Large Crate", on_ground(1.65, 1.65, 1.65)),
        // The bottom row, and the middle one's 3 cm overhang behind it.
        "sandbag_stack" => (
            "Arena Cover Sandbags",
            (vec3(0.0, 0.635, 0.015), vec3(1.94, 1.27, 0.46)),
        ),
        // The bounds of the rock's body, without the grass at its foot.
        "rock_small" => ("Arena Cover Small Rock", on_ground(0.85, 0.6, 0.75)),
        "rock_large" => ("Arena Cover Large Rock", on_ground(2.05, 1.6, 1.6)),
        "flag" => ("Arena Prop Flag", on_ground(0.32, 1.5, 0.32)),
        "lamp" => ("Arena Prop Lamp", on_ground(0.32, 1.5, 0.32)),
        // The hedge's dense body.
        "hedgerow" => ("Arena Cover Hedgerow", on_ground(4.4, 1.6, 1.3)),
        // The tower's legs and footings: its tank and roof stand high above
        // rounds and tanks.
        "water_tower" => (
            "Arena Prop Water Tower",
            on_ground(farmland::TOWER_SOLID, 2.0, farmland::TOWER_SOLID),
        ),
        "hay_bale" => ("Arena Cover Hay Bale", on_ground(1.24, 1.24, 1.24)),
        "barn" => {
            let walls = barn_yard::BARN_WALLS;
            ("Arena Prop Barn", on_ground(walls.x, walls.y, walls.z))
        }
        "feed_trough" => ("Arena Cover Feed Trough", on_ground(2.4, 0.75, 1.1)),
        // The shed's body.
        "depot_shed" => ("Arena Cover Supply Shed", on_ground(5.6, 2.6, 3.8)),
        // The fuel tank's stand.
        "fuel_tank" => ("Arena Cover Fuel Tank", on_ground(3.9, 2.0, 2.1)),
        // From the rear wheels to the front weights.
        "tractor" => (
            "Arena Cover Tractor",
            (vec3(0.25, 0.85, 0.0), vec3(3.9, 1.7, 1.95)),
        ),
        "windmill" => (
            "Arena Cover Windmill",
            on_ground(orchard::WINDMILL_SOLID, 2.0, orchard::WINDMILL_SOLID),
        ),
        // The trunk: the crown is decoration.
        "orchard_tree" => (
            "Arena Prop Orchard Tree",
            on_ground(orchard::TRUNK, 1.2, orchard::TRUNK),
        ),
        _ => panic!("no solid for {model}"),
    };
    (name, center, size)
}

impl Author {
    /// An obstacle standing on the ground at `x`, `z`; see [`Self::prop_at`].
    pub fn prop(&mut self, model: &str, name: &str, x: f32, z: f32, yaw: f32) -> GameObject {
        self.prop_at(model, name, vec3(x, 0.0, z), yaw)
    }

    /// An obstacle at `position`, which may be on a raised deck: the kit's
    /// `model` with its [`solid`].
    pub fn prop_at(&mut self, model: &str, name: &str, position: Vec3, yaw: f32) -> GameObject {
        let (title, center, size) = solid(model);
        self.obstacle(model, name, position, yaw, |author| {
            let root = author.kit(model, title, Vec3::zeros(), 0.0);
            let (center, size) = blocking_shells(center, size);
            author.collider(root, &format!("{title} collision 0"), center, size);
            root
        })
    }

    /// A linked instance, `name`, of the obstacle prefab `key` under the
    /// Arena, at `position` turned `yaw` degrees. The first instance makes
    /// the prefab: `build` authors it at the Arena's origin and returns its
    /// root. The names it gives its objects are the prefab's own, apart from
    /// the scene's.
    pub fn obstacle(
        &mut self,
        key: &str,
        name: &str,
        position: Vec3,
        yaw: f32,
        build: impl FnOnce(&mut Self) -> GameObject,
    ) -> GameObject {
        if !self.obstacles.contains_key(key) {
            let obstacle = self.make_obstacle(key, build);
            self.obstacles.insert(key.into(), obstacle);
        }
        let (id, prefab) = self.obstacles[key].clone();
        self.instantiate(self.arena, id, &prefab, name, position, yaw)
    }

    /// Writes the prefab `key` of the subtree `build` authors, and takes the
    /// subtree out of the scene again.
    fn make_obstacle(
        &mut self,
        key: &str,
        build: impl FnOnce(&mut Self) -> GameObject,
    ) -> Obstacle {
        let names = std::mem::take(&mut self.names);
        let identity_bases = std::mem::take(&mut self.identity_bases);
        let root = build(self);
        // The parts of the kit model at its root keep the kit's object ids,
        // so an instance's parts have the ids a kit instance's would.
        let kit = self.scene.uuid(root);
        for object in self.scene.descendants(root) {
            if let Some(link) = self.scene.prefab_link(object) {
                if link.instance == kit {
                    self.remap
                        .insert(self.scene.uuid(object).to_string(), link.object.to_string());
                }
            }
        }
        let mut value = serde_json::to_value(self.scene.create_prefab(root)).unwrap();
        self.scene.delete(root);
        self.scene.flush_deletes();
        self.names = names;
        self.identity_bases = identity_bases;

        remap(&mut value, &self.remap);
        let prefab = read_prefab(&value);
        let asset = format!("game/prefabs/obstacles/{}/{key}", self.palette.folder());
        let id = stable(&format!("asset/{asset}"));
        let path = self.assets.join(format!("{asset}.cxprefab"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, serde_json::to_string_pretty(&prefab).unwrap()).unwrap();
        std::fs::write(
            path.with_extension("meta"),
            asset_meta(id, &asset, TYPE_PREFAB),
        )
        .unwrap();
        (id, Rc::new(prefab))
    }

    /// An upright capsule collider under `parent`, a circle of `radius` on
    /// the ground: as wide from the ground to `top`.
    pub fn round_collider(
        &mut self,
        parent: GameObject,
        name: &str,
        center: (f32, f32),
        radius: f32,
        top: f32,
    ) -> GameObject {
        let half = top * 0.5;
        let object = self.collider(
            parent,
            name,
            vec3(center.0, half, center.1),
            Vec3::repeat(1.0),
        );
        self.scene
            .write_component::<ComponentCollider, _>(object, |collider| {
                collider.shape = ColliderShape::Capsule {
                    orientation: Orientation::Y,
                    height: half,
                    radius,
                };
            });
        object
    }
}
