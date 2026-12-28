//! PROTOTYPE (#195): props that shots, blasts and thrown tanks break. A broken
//! prop falls apart into the pieces its model was cut into. It is back, whole,
//! when the match starts over.

use super::domination;
use crate::combat_vfx::spawn_dust;
use calyx_engine::assets::AssetRef;
use calyx_engine::component::{
    component, ComponentCollider, ComponentEventContext, ComponentID, ComponentRigidBody,
    ComponentUpdate, HookTarget,
};
use calyx_engine::input::Input;
use calyx_engine::math::Color;
use calyx_engine::resource::Resources;
use calyx_engine::scene::{GameObject, GameObjectRef, Prefab, Scene};
use nalgebra_glm::{vec3, Vec3};

/// Damage a tank thrown into a prop does to it, for each metre per second.
const RAM_DAMAGE_PER_SPEED: f32 = 1.6;
/// How much of its speed a thrown tank keeps when it breaks through a prop.
const RAM_KEEPS: f32 = 0.8;
/// How fast pieces fly off along the blow, away from it and up, in metres per
/// second.
const PIECE_ALONG: f32 = 4.0;
const PIECE_AWAY: f32 = 2.5;
const PIECE_UP: f32 = 3.0;
/// The fastest a piece spins, in radians per second.
const PIECE_SPIN: f32 = 7.0;
/// How long pieces lie about for, and how long they then take to sink into the
/// ground, in seconds.
const PIECES_LIE: f32 = 6.0;
const PIECES_SINK: f32 = 1.2;
/// How deep they sink, in metres.
const SINK_DEPTH: f32 = 1.6;
/// The most pieces that lie about. The oldest sink early to make room.
const MOST_PIECES: usize = 160;
/// Until the physics has taken a prop's colliders out, or back in, the bots'
/// ground is as it was. Seconds.
const PHYSICS_CATCHES_UP: f32 = 0.1;

/// PROTOTYPE (#195). A prop that breaks. Its colliders are the object's own
/// descendants.
#[component(uuid = "4c0c8f0e-52a7-4d0b-a0a5-6f5e0d1b7a95", hooks(Update))]
#[derive(Clone)]
#[reflect_attr(name = "Breakable (prototype)")]
#[serde(default)]
pub struct ComponentBreakable {
    /// The damage it takes. A rifle round does 6.
    #[reflect_attr(min = 0.0, speed = 0.5)]
    pub strength: f32,
    /// What is drawn of it.
    pub look: GameObjectRef,
    /// What it falls apart into: a rigid body for each piece that flies off.
    /// The rest stays where it stood.
    pub pieces: AssetRef<Prefab>,
    pub dust: Color,
    #[serde(skip)]
    #[reflect_skip]
    taken: f32,
    #[serde(skip)]
    #[reflect_skip]
    broken: bool,
    /// The box round its colliders when it broke.
    #[serde(skip)]
    #[reflect_skip]
    ground: Option<[Vec3; 2]>,
    /// Seconds until the bots look at its ground again.
    #[serde(skip)]
    #[reflect_skip]
    look_again: Option<f32>,
}

impl Default for ComponentBreakable {
    fn default() -> Self {
        Self {
            strength: 6.0,
            look: Default::default(),
            pieces: Default::default(),
            dust: Color::from_rgb(150, 125, 95),
            taken: 0.0,
            broken: false,
            ground: None,
            look_again: None,
        }
    }
}

impl ComponentUpdate for ComponentBreakable {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext { scene, .. }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        let Some((Some(wait), ground)) = this.read(scene, |prop| (prop.look_again, prop.ground))
        else {
            return;
        };
        let wait = wait - resources.time.delta_time();
        let left = (wait > 0.0).then_some(wait);
        let _ = this.write(scene, |prop| prop.look_again = left);
        if let (None, Some(ground)) = (left, ground) {
            domination::resample_ground(scene, ground);
        }
    }
}

/// PROTOTYPE (#195). The pieces of a broken prop.
#[component(uuid = "b7f3a1d2-0c5e-4f4b-9a67-2e8d5c91f3b0", hooks(Update))]
#[derive(Clone, Copy, Default)]
#[reflect_attr(name = "Broken Pieces (prototype)")]
#[serde(default)]
pub struct ComponentBrokenPieces {
    /// Seconds since the prop broke.
    pub age: f32,
}

impl ComponentUpdate for ComponentBrokenPieces {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext {
            scene, game_object, ..
        }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        let dt = resources.time.delta_time().max(0.0);
        let Some(age) = this.write(scene, |pieces| {
            pieces.age += dt;
            pieces.age
        }) else {
            return;
        };
        if age < PIECES_LIE {
            return;
        }
        for piece in moving_pieces(scene, game_object) {
            if age >= PIECES_LIE + PIECES_SINK {
                scene.delete(piece);
                continue;
            }
            scene.set_component_enabled::<ComponentRigidBody>(piece, false);
            scene.set_component_enabled::<ComponentCollider>(piece, false);
            let mut transform = scene.transform(piece);
            transform.position.y -= SINK_DEPTH * dt / PIECES_SINK;
            scene.set_transform(piece, &transform.matrix());
        }
    }
}

/// The pieces of `pieces` that fly off, and not what stays.
fn moving_pieces(scene: &Scene, pieces: GameObject) -> Vec<GameObject> {
    scene
        .children(pieces)
        .filter(|&piece| scene.has::<ComponentRigidBody>(piece))
        .collect()
}

/// A blow to a prop.
#[derive(Clone, Copy)]
pub(crate) struct Blow {
    pub damage: f32,
    /// Where it lands.
    pub point: Vec3,
    /// The way it pushes: a unit direction, or none for a blast, which throws
    /// the pieces away from its `point`.
    pub direction: Vec3,
}

/// Deals `blow` to the prop that `solid` is a collider of, if it is one that
/// breaks. Returns whether it broke.
pub(crate) fn hit(scene: &mut Scene, solid: GameObject, blow: Blow) -> bool {
    prop_of(scene, solid).is_some_and(|prop| damage(scene, prop, blow))
}

/// The prop that `solid` is a collider of, if it is one that breaks.
pub(crate) fn prop_of(scene: &Scene, solid: GameObject) -> Option<GameObject> {
    if scene.has::<ComponentBreakable>(solid) {
        Some(solid)
    } else {
        scene.ancestor_with::<ComponentBreakable>(solid)
    }
}

/// What becomes of a thrown tank flying at `velocity` that runs into `prop` at
/// `point`, `speed` metres per second square to it: the velocity it goes on
/// with when it breaks through, or `None` when `prop` stops it.
pub(crate) fn ram(
    scene: &mut Scene,
    prop: GameObject,
    velocity: Vec3,
    speed: f32,
    point: Vec3,
) -> Option<Vec3> {
    let blow = Blow {
        damage: speed * RAM_DAMAGE_PER_SPEED,
        point,
        direction: velocity.normalize(),
    };
    damage(scene, prop, blow).then(|| velocity * RAM_KEEPS)
}

/// A blast at `point` damages every prop within `radius` of it, half as much
/// at its edge.
pub(crate) fn blast(scene: &mut Scene, point: Vec3, radius: f32, amount: f32) {
    let props: Vec<_> = scene.objects_with::<ComponentBreakable>().collect();
    for prop in props {
        let Some([least, most]) = bounds(scene, prop) else {
            continue;
        };
        let nearest = point.sup(&least).inf(&most);
        let distance = (nearest - point).magnitude();
        if distance <= radius {
            let blow = Blow {
                damage: amount * (1.0 - 0.5 * distance / radius.max(f32::EPSILON)),
                point,
                direction: Vec3::zeros(),
            };
            damage(scene, prop, blow);
        }
    }
}

/// Every prop whole again, and every piece gone.
pub(crate) fn reset(scene: &mut Scene) {
    let pieces: Vec<_> = scene.objects_with::<ComponentBrokenPieces>().collect();
    for pieces in pieces {
        scene.delete(pieces);
    }
    let props: Vec<_> = scene.objects_with::<ComponentBreakable>().collect();
    for prop in props {
        let broken = scene
            .write_component::<ComponentBreakable, _>(prop, |prop| {
                prop.taken = 0.0;
                std::mem::take(&mut prop.broken)
            })
            .unwrap_or(false);
        if broken {
            set_whole(scene, prop, true);
        }
    }
}

fn damage(scene: &mut Scene, prop: GameObject, blow: Blow) -> bool {
    let breaks = scene
        .write_component::<ComponentBreakable, _>(prop, |prop| {
            prop.taken += blow.damage.max(0.0);
            let breaks = !prop.broken && prop.taken >= prop.strength;
            prop.broken |= breaks;
            breaks
        })
        .unwrap_or(false);
    if breaks {
        fall_apart(scene, prop, blow);
    }
    breaks
}

fn solids(scene: &Scene, prop: GameObject) -> Vec<GameObject> {
    scene.descendants_with::<ComponentCollider>(prop).collect()
}

/// The box round the colliders `prop` has now, along the world's axes.
fn bounds(scene: &Scene, prop: GameObject) -> Option<[Vec3; 2]> {
    solids(scene, prop)
        .into_iter()
        .filter(|&solid| scene.is_component_enabled::<ComponentCollider>(solid))
        .filter_map(|solid| scene.physics().collider_bounds(solid))
        .map(|(least, most)| [least, most])
        .reduce(|a, b| [a[0].inf(&b[0]), a[1].sup(&b[1])])
}

/// Shows `prop` and lets it stop things, or neither.
fn set_whole(scene: &mut Scene, prop: GameObject, whole: bool) {
    for solid in solids(scene, prop) {
        scene.set_component_enabled::<ComponentCollider>(solid, whole);
    }
    let look = scene
        .read_component::<ComponentBreakable, _, _>(prop, |prop| prop.look)
        .and_then(|look| look.game_object(scene));
    if let Some(look) = look {
        let _ = scene.write_component::<ComponentID, _>(look, |id| id.visible = whole);
    }
    let _ = scene.write_component::<ComponentBreakable, _>(prop, |prop| {
        prop.look_again = Some(PHYSICS_CATCHES_UP);
    });
}

fn fall_apart(scene: &mut Scene, prop: GameObject, blow: Blow) {
    let ground = bounds(scene, prop);
    let Some(breakable) = scene.write_component::<ComponentBreakable, _>(prop, |prop| {
        prop.ground = ground;
        prop.clone()
    }) else {
        return;
    };
    set_whole(scene, prop, false);
    let place = scene.world_transform(prop);
    if let Some([least, most]) = ground {
        spawn_dust(scene, least, most, breakable.dust);
    }
    let Some(prefab) = breakable.pieces.get_ref(scene.registries()) else {
        return;
    };
    let pieces = match scene.instantiate_prefab(&prefab.read(), None) {
        Ok(pieces) => pieces,
        Err(error) => {
            log::warn!("A broken prop has no pieces: {error}");
            return;
        }
    };
    scene.set_world_transform(pieces, place.matrix());
    scene.add_component(pieces, ComponentBrokenPieces::default());
    let center = ground.map_or(place.position, |[least, most]| (least + most) * 0.5);
    for (i, piece) in moving_pieces(scene, pieces).into_iter().enumerate() {
        let at = scene.world_transform(piece).position;
        let roll = |axis: u32| super::guns::scatter(at.x.to_bits() ^ (i as u32 * 3 + axis));
        // A shot throws the pieces its own way, and a blast away from itself.
        let from = if blow.direction == Vec3::zeros() {
            blow.point
        } else {
            center
        };
        let away = (at - from).try_normalize(1e-3).unwrap_or_else(Vec3::y);
        let velocity = blow.direction * PIECE_ALONG * (1.0 + 0.4 * roll(0))
            + away * PIECE_AWAY
            + Vec3::y() * PIECE_UP * (1.0 + 0.4 * roll(1));
        ComponentRigidBody::set_linear_velocity(scene, piece, velocity);
        let spin = vec3(roll(0), roll(1), roll(2)) * PIECE_SPIN;
        ComponentRigidBody::set_angular_velocity(scene, piece, spin);
    }
    make_room(scene);
}

/// Has the oldest pieces sink when more than [`MOST_PIECES`] lie about.
fn make_room(scene: &mut Scene) {
    let mut lying: Vec<_> = scene
        .objects_with::<ComponentBrokenPieces>()
        .filter_map(|pieces| {
            let age =
                scene.read_component::<ComponentBrokenPieces, _, _>(pieces, |pieces| pieces.age)?;
            (age < PIECES_LIE).then(|| (age, pieces, moving_pieces(scene, pieces).len()))
        })
        .collect();
    lying.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut count = 0;
    for (_, pieces, more) in lying {
        count += more;
        if count > MOST_PIECES {
            let _ = scene.write_component::<ComponentBrokenPieces, _>(pieces, |pieces| {
                pieces.age = PIECES_LIE;
            });
        }
    }
}

#[cfg(test)]
mod tests;
