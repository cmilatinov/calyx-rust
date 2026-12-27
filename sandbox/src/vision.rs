//! What a side can see, and fog of war over what it cannot.
//!
//! A side sees a ground point when the point lies within any of its live
//! tanks' vision range and no block of arena cover stands between that tank
//! and the point ([`line_of_sight`]). [`TeamVision`] answers that question; the minimap, the HUD
//! and [`apply_fog`] all ask it, so the map and the main view always agree.
//!
//! Fog only changes what the local player sees. A hidden object keeps its
//! colliders, health, update hooks and rounds; fog clears its render flag and
//! disables its lights and particle systems, and restores exactly what it
//! changed once the object is seen again. What the side stops seeing stays
//! for [`FADE_TIME`] while it fades from the HUD and fog closes over it.
//!
//! Brush ([`crate::brush`]) hides an enemy tank on top of that: a side sees
//! a tank in a patch of tall grass only from inside the same patch, or for a
//! while after the tank fires from it. [`TeamVision::sees_unit`] applies
//! both, for fog and the HUD alike.

use crate::arena::ComponentArena;
use crate::brush::BrushPatches;
use crate::combat::{is_tank_combatant, same_side};
use crate::combat_vfx::ComponentCombatEffectLifetime;
use crate::health::ComponentHealth;
use crate::hud::ComponentTankHud;
use crate::poise::hud::ComponentPoiseHud;
use crate::poise::{is_player, ComponentKnockout};
use crate::projectile::{ComponentProjectile, ComponentProjectileTarget};
use crate::sentry::ComponentSentry;
use crate::spawn::ComponentRespawnState;
use crate::tank::ComponentTankController;
use calyx_engine::component::{
    ColliderShape, ComponentCollider, ComponentID, ComponentParticleSystem, ComponentPointLight,
};
use calyx_engine::profile_scope;
use calyx_engine::scene::{GameObject, GameObjectRef, Scene};
use calyx_engine::utils::Uuid;
use calyx_engine::water::{ComponentWater, WaterPath};
use line_of_sight::{clear_line, GroundRect, SightBorder, TOUCHING};
use nalgebra::UnitQuaternion;
use nalgebra_glm::{vec2, vec3, Vec2, Vec3};
use std::collections::HashMap;

/// The ground position of a world position.
pub(crate) fn ground(position: Vec3) -> Vec2 {
    vec2(position.x, position.z)
}

/// `vector` on the ground plane, normalised: its X and Z, with no Y. Zero
/// when `vector` has no horizontal part.
pub(crate) fn flatten_xz(vector: Vec3) -> Vec3 {
    let flattened = vec3(vector.x, 0.0, vector.z);
    if flattened.magnitude_squared() <= f32::EPSILON {
        Vec3::zeros()
    } else {
        flattened.normalize()
    }
}

/// The upright rotation whose forward axis faces `direction` on the ground.
pub(crate) fn yaw_rotation(direction: &Vec3) -> UnitQuaternion<f32> {
    UnitQuaternion::from_euler_angles(0.0, direction.x.atan2(direction.z), 0.0)
}

/// Whether an authored arena collider named `name` is part of the border,
/// whatever it is built of.
fn is_border(name: &str) -> bool {
    name.starts_with("Arena Wall Border") || name.starts_with("Arena Cover Border")
}

/// Whether an authored arena collider named `name` is one of the two rails
/// of the bridge that holds it.
fn is_bridge_rail(name: &str) -> bool {
    name.starts_with("Arena Bridge Rail")
}

/// Whether an authored arena collider named `name` is a wall, the border's
/// included.
fn is_wall(name: &str) -> bool {
    name.starts_with("Arena Wall") || is_border(name)
}

/// The arena's floor, perimeter walls included, each wall-height block of
/// cover and interior wall, and the blocks that stop sight.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ArenaGeometry {
    pub floor: GroundRect,
    /// The cover and interior walls the minimap outlines inside its edge.
    pub cover: Vec<GroundRect>,
    /// The walls and the cover in [`crate::collision::SIGHT_GROUP`].
    /// When the arena has a [`Self::border`], the border's own solids are
    /// left out: the border blocks sight as one wall.
    pub sight_blockers: Vec<GroundRect>,
    /// The wall round the arena, as fog of war bounds sight by it, in
    /// world ground positions; empty when the arena gives none.
    pub border: SightBorder,
    /// The playable area's edge, as one closed ring of world ground
    /// positions: the inner face of the [`Self::border`], or else the
    /// floor's rectangle.
    pub edge: Vec<Vec2>,
    /// The centrelines and widths of the scene's water, in world ground
    /// positions.
    pub water: Vec<WaterPath>,
    /// Each bridge's deck, from rail to rail along its first half-axis and
    /// from end to end along its second.
    pub bridges: Vec<GroundRect>,
}

/// The scene's water the minimap draws, in world ground positions.
fn water_paths(scene: &Scene) -> Vec<WaterPath> {
    scene
        .objects_with::<ComponentWater>()
        .filter(|&object| scene.is_visible_in_hierarchy(object))
        .filter_map(|object| {
            let transform = scene.world_transform(object);
            let place = |point: &mut Vec2| {
                *point = ground(transform.transform_position(&vec3(point.x, 0.0, point.y)));
            };
            let mut path = scene.read_component::<ComponentWater, _, _>(object, |w| w.path())?;
            path.points.iter_mut().for_each(|p| place(&mut p.position));
            path.openings.iter_mut().for_each(|o| place(&mut o.center));
            path.land.iter_mut().flatten().for_each(place);
            Some(path)
        })
        .collect()
}

/// The deck between two rails of a bridge, which run along its length.
fn deck_between([a, b]: [GroundRect; 2]) -> GroundRect {
    let [x, z] = a.half_axes;
    GroundRect {
        center: (a.center + b.center) * 0.5,
        half_axes: [
            (b.center - a.center) * 0.5,
            if x.norm() > z.norm() { x } else { z },
        ],
    }
}

/// Reads the first arena's ground geometry from its live cover objects.
pub(crate) fn arena_geometry(scene: &Scene) -> Option<ArenaGeometry> {
    let (object, transform, ((width, depth), cell_size, cover, generated, border)) =
        scene.objects_with::<ComponentArena>().find_map(|object| {
            scene
                .read_component::<ComponentArena, _, _>(object, |arena| {
                    Some((
                        arena.extent()?,
                        arena.cell_size,
                        arena.cover_positions(),
                        arena.generate_on_start,
                        [arena.border_inner.clone(), arena.border_outer.clone()],
                    ))
                })
                .flatten()
                .map(|arena| (object, scene.world_transform(object), arena))
        })?;
    let floor = GroundRect::placed(&transform, Vec3::zeros(), vec2(width, depth));
    let [inner, outer] = border.map(|ring| {
        ring.iter()
            .map(|point| ground(transform.transform_position(&vec3(point.x, 0.0, point.y))))
            .collect::<Vec<_>>()
    });
    let border = SightBorder { inner, outer };
    let edge = if border.is_empty() {
        floor.corners().to_vec()
    } else {
        border.inner.clone()
    };
    let live = |child: &GameObject| {
        scene.is_visible_in_hierarchy(*child)
            && scene.is_component_enabled::<ComponentCollider>(*child)
    };
    // Only colliders in the sight group block sight; water, which stops
    // only tanks, does not.
    let in_sight_group = |child: &GameObject| {
        scene
            .read_component::<ComponentCollider, _, _>(*child, |collider| {
                collider.groups.interacts_with(&crate::collision::SIGHT)
            })
            .unwrap_or(false)
    };
    let children = scene.children(object).collect::<Vec<_>>();
    if generated {
        if children.is_empty() {
            let cover: Vec<GroundRect> = cover
                .iter()
                .map(|position| {
                    GroundRect::placed(&transform, *position, vec2(cell_size, cell_size))
                })
                .collect();
            return Some(ArenaGeometry {
                floor,
                sight_blockers: cover.clone(),
                cover,
                border,
                edge,
                water: water_paths(scene),
                bridges: Vec::new(),
            });
        }
        // Generated cover is one unit cube per cell; follow its live pose
        // and visibility.
        let cubes: Vec<(GroundRect, bool)> = children
            .iter()
            .filter(|child| live(child) && scene.transform(**child).position.y > 0.0)
            .map(|child| {
                let rect = GroundRect::placed(
                    &scene.world_transform(*child),
                    Vec3::zeros(),
                    vec2(1.0, 1.0),
                );
                (rect, in_sight_group(child))
            })
            .collect();
        return Some(ArenaGeometry {
            floor,
            cover: cubes.iter().map(|(rect, _)| *rect).collect(),
            sight_blockers: cubes
                .iter()
                .filter(|(_, blocks)| *blocks)
                .map(|(rect, _)| *rect)
                .collect(),
            border,
            edge,
            water: water_paths(scene),
            bridges: Vec::new(),
        });
    }
    // Authored kit instances have independent collider children; read their
    // actual pose, including edits.
    let mut cover = Vec::new();
    let mut sight_blockers = Vec::new();
    // Each bridge's first rail, by the bridge, until the second is found.
    let mut rails = HashMap::new();
    let mut bridges = Vec::new();
    for child in scene.descendants(object) {
        let (is_cover, is_wall, border_solid, is_rail) = scene
            .read_component::<ComponentID, _, _>(child, |id| {
                (
                    id.name.starts_with("Arena Cover"),
                    is_wall(&id.name),
                    is_border(&id.name),
                    is_bridge_rail(&id.name),
                )
            })
            .unwrap_or_default();
        let blocks = (is_cover || is_wall)
            && in_sight_group(&child)
            && !(border_solid && !border.is_empty());
        if (!is_cover && !is_wall && !is_rail) || !live(&child) {
            continue;
        }
        // The solids of the border and of the perimeter's strips, the
        // arena's own children, stand along the edge; the solids of interior
        // walls, nested under each wall, stand inside it as cover does.
        let is_cover = if border_solid && !border.is_empty() {
            false
        } else {
            is_cover || (is_wall && scene.parent(child) != Some(object))
        };
        let Some(ColliderShape::Cuboid { half_extents }) = scene
            .read_component::<ComponentCollider, _, _>(child, |collider| collider.shape.clone())
        else {
            continue;
        };
        let rect = GroundRect::placed(
            &scene.world_transform(child),
            Vec3::zeros(),
            vec2(half_extents.x * 2.0, half_extents.z * 2.0),
        );
        if is_rail {
            let bridge = scene.parent(child);
            match rails.remove(&bridge) {
                Some(first) => bridges.push(deck_between([first, rect])),
                None => {
                    rails.insert(bridge, rect);
                }
            }
        }
        if is_cover {
            cover.push(rect);
        }
        if blocks {
            sight_blockers.push(rect);
        }
    }
    Some(ArenaGeometry {
        floor,
        cover,
        sight_blockers,
        border,
        edge,
        water: water_paths(scene),
        bridges,
    })
}

/// What vision reads from the scene that holds still through a frame: the
/// arena's geometry and the tanks that may lend a side their sight.
///
/// Reading it walks the whole arena, so the player's HUD reads it once a frame,
/// when it updates ([`update_fog`]), and everything that asks what the local player's side
/// sees until its next update shares it: the HUD and its minimap, world
/// health bars and damage numbers, fog of war, and the fog [`refresh`] of a
/// moving tank, a round in flight or a sentry's shot. Each of them still
/// reads where the tanks are and whether they live when it asks, from the
/// tanks listed here, since tanks move and die between the HUD's update and
/// the next.
#[derive(Clone, Debug, Default)]
pub(crate) struct VisionFrame {
    /// The arena's floor, cover and sight blockers, when there is an arena.
    pub arena: Option<ArenaGeometry>,
    /// Every tank combatant, in world order.
    tanks: Vec<GameObject>,
    /// The scene's patches of brush.
    brush: BrushPatches,
}

impl VisionFrame {
    /// Reads the scene's arena and tanks now.
    pub fn read(scene: &Scene) -> Self {
        Self {
            arena: arena_geometry(scene),
            tanks: tank_combatants(scene).collect(),
            brush: BrushPatches::read(scene),
        }
    }

    /// The blocks of the arena that stop sight.
    pub fn sight_blockers(&self) -> Vec<GroundRect> {
        self.arena
            .as_ref()
            .map(|arena| arena.sight_blockers.clone())
            .unwrap_or_default()
    }

    /// What `player`'s side sees now, over the arena read.
    pub fn vision(&self, scene: &Scene, player: GameObject) -> TeamVision {
        let mut vision = TeamVision::of_tanks(
            scene,
            player,
            self.tanks.iter().copied(),
            self.sight_blockers(),
            &self.brush,
        );
        if let Some(arena) = &self.arena {
            vision.border.clone_from(&arena.border);
        }
        vision
    }
}

/// How long fog takes to close over or clear away from what a side stops or
/// starts seeing, in seconds: fog over the ground, and enemy units fading
/// from the HUD and minimap before fog hides them.
pub(crate) const FADE_TIME: f32 = 0.3;

/// One tank lending its sight to its side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Viewer {
    /// The tank lending its sight.
    pub id: Uuid,
    pub position: Vec2,
    pub range: f32,
}

/// Everything one side can currently see.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct TeamVision {
    pub viewers: Vec<Viewer>,
    pub cover: Vec<GroundRect>,
    /// The wall round the arena, past which the side sees nothing.
    pub border: SightBorder,
    /// The enemy tanks brush hides from the side wherever they are in its
    /// sight; see [`crate::brush`].
    pub concealed: Vec<Uuid>,
}

impl TeamVision {
    /// Whether brush hides `tank` from the side.
    pub(crate) fn conceals(&self, tank: Option<GameObjectRef>) -> bool {
        tank.is_some_and(|tank| self.concealed.contains(&tank.id()))
    }

    /// Whether the side sees any of the straight line from `from` to `to`.
    pub(crate) fn sees_any(&self, from: Vec2, to: Vec2) -> bool {
        // Close enough together that none passes a tank between two.
        let steps = (to - from).magnitude().ceil().max(1.0) as usize;
        (0..=steps).any(|step| self.visible(from.lerp(&to, step as f32 / steps as f32)))
    }

    /// The vision of `player`'s side: every live tank on `player`'s team,
    /// `player` included, sees over `cover`.
    #[cfg(test)]
    pub fn of_player(scene: &Scene, player: GameObject, cover: Vec<GroundRect>) -> Self {
        Self::of_tanks(
            scene,
            player,
            tank_combatants(scene),
            cover,
            &BrushPatches::read(scene),
        )
    }

    /// [`Self::of_player`], looking for the side's tanks only among
    /// `candidates`, in their order, with `brush` hiding the enemy tanks in
    /// it.
    fn of_tanks(
        scene: &Scene,
        player: GameObject,
        candidates: impl Iterator<Item = GameObject>,
        cover: Vec<GroundRect>,
        brush: &BrushPatches,
    ) -> Self {
        let (friends, enemies): (Vec<_>, Vec<_>) = candidates
            .filter(|&object| is_live_tank(scene, object))
            .partition(|&object| is_friendly(scene, player, object));
        let viewer_patches = friends
            .iter()
            .map(|&friend| brush.patch_of(scene, friend))
            .collect::<Vec<_>>();
        let concealed = enemies
            .into_iter()
            .filter(|&enemy| {
                crate::brush::conceals(
                    brush.patch_of(scene, enemy),
                    crate::brush::is_revealed(scene, enemy),
                    viewer_patches.iter().copied(),
                )
            })
            .map(|enemy| scene.uuid(enemy))
            .collect();
        let viewers = friends
            .into_iter()
            .filter_map(|object| {
                let range = scene
                    .read_component::<ComponentTankController, _, _>(object, |controller| {
                        controller.vision_range
                    })?;
                Some(Viewer {
                    id: scene.uuid(object),
                    position: ground(scene.world_transform(object).position),
                    range: range.max(0.0),
                })
            })
            .collect();
        Self {
            viewers,
            cover,
            border: SightBorder::default(),
            concealed,
        }
    }

    /// Reads the scene's arena cover and `player`'s side's vision over it.
    pub fn in_scene(scene: &Scene, player: GameObject) -> Self {
        VisionFrame::read(scene).vision(scene, player)
    }

    /// Whether sight reaches `to` from `from`, by the rule the fog of war
    /// renders: it carries on through the run of touching cover it meets
    /// first, so only ground past that run's far side is out of sight, and
    /// never past the border.
    pub fn clear_line(&self, from: Vec2, to: Vec2) -> bool {
        clear_line(&self.cover, &self.border, from, to)
    }

    /// Whether the side sees the ground point `point`.
    pub fn visible(&self, point: Vec2) -> bool {
        self.viewers.iter().any(|viewer| {
            (point - viewer.position).norm() <= viewer.range
                && self.clear_line(viewer.position, point)
        })
    }

    /// Whether the side sees the unit with id `id` standing at the ground
    /// point `position`: brush does not hide it, and the side sees the
    /// point.
    pub fn sees_unit(&self, id: Uuid, position: Vec2) -> bool {
        !self.concealed.contains(&id) && self.visible(position)
    }

    /// [`Self::visible`] for many points, with the cover out of each viewer's
    /// reach left out once rather than tested for every point.
    pub fn points(&self) -> VisiblePoints<'_> {
        VisiblePoints {
            viewers: self
                .viewers
                .iter()
                .map(|&viewer| {
                    // A line of sight is at most the viewer's range long, so
                    // cover beyond that, and the touching margin, from the
                    // viewer never meets one.
                    let near = self
                        .cover
                        .iter()
                        .copied()
                        .filter(|cover| {
                            (cover.center - viewer.position).norm()
                                <= viewer.range + cover.radius() + TOUCHING + 1.0
                        })
                        .collect();
                    (viewer, near)
                })
                .collect(),
            border: &self.border,
        }
    }
}

/// What a side sees, ready to ask about many points; see
/// [`TeamVision::points`].
pub(crate) struct VisiblePoints<'a> {
    /// Each viewer, with the cover near enough to block its sight.
    viewers: Vec<(Viewer, Vec<GroundRect>)>,
    border: &'a SightBorder,
}

impl VisiblePoints<'_> {
    /// Whether the side sees the ground point `point`, as
    /// [`TeamVision::visible`] says.
    pub fn visible(&self, point: Vec2) -> bool {
        self.viewers.iter().any(|(viewer, near)| {
            (point - viewer.position).norm() <= viewer.range
                && clear_line(near, self.border, viewer.position, point)
        })
    }
}

/// Every tank combatant of `scene`, in world order: the objects with a tank
/// controller that are not sentries.
pub(crate) fn tank_combatants(scene: &Scene) -> impl Iterator<Item = GameObject> + '_ {
    scene
        .objects_with::<ComponentTankController>()
        .filter(|&object| is_tank_combatant(scene, object))
}

/// Every unit of `scene` (tank, sentry or practice target), each once, in
/// world order by kind.
pub(crate) fn units(scene: &Scene) -> Vec<GameObject> {
    each_once(
        scene
            .objects_with::<ComponentTankController>()
            .chain(scene.objects_with::<ComponentSentry>())
            .chain(scene.objects_with::<ComponentProjectileTarget>()),
    )
}

/// The objects fog of war decides on: units, rounds, combat effects and what
/// the knockout abilities leave in the arena, each once. Every other object has no [`sighting`], so fog leaves it as
/// it is.
fn fog_managed(scene: &Scene) -> Vec<GameObject> {
    each_once(
        units(scene)
            .into_iter()
            .chain(scene.objects_with::<ComponentProjectile>())
            .chain(scene.objects_with::<ComponentCombatEffectLifetime>())
            .chain(crate::poise::owned_objects(scene)),
    )
}

/// `objects` in order, without repeats.
fn each_once(objects: impl Iterator<Item = GameObject>) -> Vec<GameObject> {
    let mut seen = std::collections::HashSet::new();
    objects.filter(|object| seen.insert(*object)).collect()
}

/// Whether `object` is a tank that is alive and in play: neither destroyed nor
/// knocked out.
pub(crate) fn is_live_tank(scene: &Scene, object: GameObject) -> bool {
    is_tank_combatant(scene, object)
        && scene
            .read_component::<ComponentRespawnState, _, _>(object, |state| state.alive)
            .unwrap_or(true)
        && !scene
            .read_component::<ComponentHealth, _, _>(object, |health| health.dead)
            .unwrap_or(false)
        && !scene
            .read_component::<ComponentKnockout, _, _>(object, |knockout| {
                knockout.state.is_knocked_out()
            })
            .unwrap_or(false)
}

/// Whether `object` is on `viewer`'s side: `viewer` itself, or a tank of its
/// team. Sentries and practice targets belong to no side.
pub(crate) fn is_friendly(scene: &Scene, viewer: GameObject, object: GameObject) -> bool {
    object == viewer || same_side(scene, viewer, object)
}

/// What fog decides for one object it manages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sighting {
    Seen,
    Hidden,
}

/// What fog of war changed in the scene, so it can undo exactly that.
#[derive(Clone, Debug, Default)]
pub(crate) struct FogState {
    /// Each object fog hid, with the lights and particle systems in its
    /// hierarchy that fog disabled.
    hidden: HashMap<Uuid, Vec<(Uuid, Effect)>>,
    /// How present each object fog manages is, and whether the side saw it
    /// when fog last looked.
    presence: HashMap<Uuid, Presence>,
}

/// How far an object fog manages has faded in.
#[derive(Clone, Copy, Debug, Default)]
struct Presence {
    /// From 0, hidden, to 1, in full view; it moves a step towards whether
    /// the side sees the object each time fog time passes.
    value: f32,
    seen: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Effect {
    Light,
    Particles,
}

impl FogState {
    /// Whether fog currently hides the object with id `id`.
    #[cfg(test)]
    pub fn hides(&self, id: Uuid) -> bool {
        self.hidden.contains_key(&id)
    }

    /// Lets `dt` seconds of fog time pass: every object the side sees fades
    /// in and every object it no longer sees fades out, each over
    /// [`FADE_TIME`]. Fog hides an object once it has faded out.
    pub fn advance(&mut self, dt: f32) {
        let step = if dt.is_finite() {
            dt.max(0.0) / FADE_TIME
        } else {
            0.0
        };
        for presence in self.presence.values_mut() {
            presence.value = if presence.seen {
                (presence.value + step).min(1.0)
            } else {
                (presence.value - step).max(0.0)
            };
        }
    }

    /// How present the object with id `id` is, from 0 (hidden by fog) to 1
    /// (in full view), or `None` for an object fog has not looked at.
    pub fn presence(&self, id: Uuid) -> Option<f32> {
        if self.hidden.contains_key(&id) {
            return Some(0.0);
        }
        self.presence.get(&id).map(|presence| presence.value)
    }
}

/// Decides what fog does with `object` for `viewer`'s side, or `None` when
/// fog does not manage it.
fn sighting(
    scene: &Scene,
    viewer: GameObject,
    vision: &TeamVision,
    object: GameObject,
) -> Option<Sighting> {
    let seen = |visible: bool| {
        Some(if visible {
            Sighting::Seen
        } else {
            Sighting::Hidden
        })
    };
    let position = ground(scene.world_transform(object).position);
    if let Some(round) = scene.read_component::<ComponentProjectile, _, _>(object, |round| *round) {
        let friendly = round
            .shooter
            .game_object(scene)
            .is_some_and(|shooter| is_friendly(scene, viewer, shooter));
        return seen(
            friendly
                || vision.visible(position)
                || heads_for(
                    scene,
                    vision,
                    object,
                    viewer,
                    Flight {
                        direction: round.direction,
                        radius: round.radius,
                        reach: round.speed.max(0.0) * round.lifetime_remaining.max(0.0),
                    },
                ),
        );
    }
    if let Some(effect) =
        scene.read_component::<ComponentCombatEffectLifetime, _, _>(object, |effect| *effect)
    {
        // A smoke trail shows exactly while the round it follows does.
        if let Some(source) = effect.follow.game_object(scene) {
            if source != object {
                return sighting(scene, viewer, vision, source).or(Some(Sighting::Seen));
            }
        }
        return seen(vision.visible(position) && !vision.conceals(effect.gives_away));
    }
    if let Some(owned) = crate::poise::owned(scene, object) {
        // A bomb a tank carries shows exactly while the tank does.
        if let Some(carrier) = owned.carrier {
            return sighting(scene, viewer, vision, carrier);
        }
        let friendly = owned
            .owner
            .is_some_and(|owner| is_friendly(scene, viewer, owner));
        return seen(
            friendly
                || vision.visible(position)
                || owned
                    .flight
                    .is_some_and(|flight| heads_for(scene, vision, object, viewer, flight)),
        );
    }
    if !is_unit(scene, object) {
        return None;
    }
    seen(is_friendly(scene, viewer, object) || vision.sees_unit(scene.uuid(object), position))
}

/// Whether `object` is a unit: a tank, sentry or practice target.
fn is_unit(scene: &Scene, object: GameObject) -> bool {
    scene.has::<ComponentTankController>(object)
        || scene.has::<ComponentSentry>(object)
        || scene.has::<ComponentProjectileTarget>(object)
}

/// What is left of a round's flight.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Flight {
    pub direction: Vec3,
    /// The round's own radius, in metres.
    pub radius: f32,
    /// How far it still flies, in metres.
    pub reach: f32,
}

/// Whether the round `object`, with `flight` left, is on course to hit
/// `player`: that flight passes through `player`'s hit sphere with no cover in the way.
fn heads_for(
    scene: &Scene,
    vision: &TeamVision,
    object: GameObject,
    player: GameObject,
    flight: Flight,
) -> bool {
    let start = ground(scene.world_transform(object).position);
    let target = ground(scene.world_transform(player).position);
    let reach = flight.radius
        + scene
            .read_component::<ComponentProjectileTarget, _, _>(player, |target| target.hit_radius)
            .unwrap_or(1.0);
    let Some(direction) = ground(flight.direction).try_normalize(f32::EPSILON) else {
        return false;
    };
    let along = (target - start)
        .dot(&direction)
        .clamp(0.0, flight.reach.max(0.0));
    let closest = start + direction * along;
    (closest - target).norm() <= reach && vision.clear_line(start, closest)
}

/// Hides or reveals `object` and the lights and particle systems in its
/// hierarchy, recording what it changed in `fog`.
fn conceal(scene: &mut Scene, fog: &mut FogState, object: GameObject, hide: bool) {
    let id = scene.uuid(object);
    if !hide {
        let Some(effects) = fog.hidden.remove(&id) else {
            return;
        };
        let _ = scene.write_component::<ComponentID, _>(object, |id| id.visible = true);
        for (part, effect) in effects {
            let Some(part) = scene.find(part) else {
                continue;
            };
            match effect {
                Effect::Light => scene.set_component_enabled::<ComponentPointLight>(part, true),
                Effect::Particles => {
                    scene.set_component_enabled::<ComponentParticleSystem>(part, true)
                }
            };
        }
        return;
    }
    if let std::collections::hash_map::Entry::Vacant(entry) = fog.hidden.entry(id) {
        if !scene.is_visible(object) {
            // Hidden by someone else; fog leaves it alone.
            return;
        }
        let _ = scene.write_component::<ComponentID, _>(object, |id| id.visible = false);
        entry.insert(Vec::new());
    }
    // Catch lights and emitters added since the object was hidden.
    let parts = scene.descendants(object).collect::<Vec<_>>();
    for part in parts {
        for effect in [Effect::Light, Effect::Particles] {
            let enabled = match effect {
                Effect::Light => {
                    scene.has::<ComponentPointLight>(part)
                        && scene.is_component_enabled::<ComponentPointLight>(part)
                }
                Effect::Particles => {
                    scene.has::<ComponentParticleSystem>(part)
                        && scene.is_component_enabled::<ComponentParticleSystem>(part)
                }
            };
            if !enabled {
                continue;
            }
            let disabled = match effect {
                Effect::Light => scene.set_component_enabled::<ComponentPointLight>(part, false),
                Effect::Particles => {
                    scene.set_component_enabled::<ComponentParticleSystem>(part, false)
                }
            };
            if disabled {
                let part = scene.uuid(part);
                if let Some(effects) = fog.hidden.get_mut(&id) {
                    effects.push((part, effect));
                }
            }
        }
    }
}

/// Applies `viewer`'s side's fog of war to `objects`: enemy units, rounds and
/// combat effects it cannot see are hidden, and the ones it now sees reappear.
fn apply_fog_to(
    scene: &mut Scene,
    viewer: GameObject,
    fog: &mut FogState,
    vision: &TeamVision,
    objects: &[GameObject],
) {
    let decisions = objects
        .iter()
        .filter_map(|&object| Some((object, sighting(scene, viewer, vision, object)?)))
        .collect::<Vec<_>>();
    for (object, sighting) in decisions {
        // A unit the side stops seeing fades out before it hides; rounds and
        // effects have no fade to show, so they hide at once rather than
        // giving away their path behind cover. What the side sees shows at
        // once and fades in.
        let fades = is_unit(scene, object);
        let presence = fog.presence.entry(scene.uuid(object)).or_default();
        presence.seen = sighting == Sighting::Seen;
        let hide = !presence.seen && (presence.value <= 0.0 || !fades);
        conceal(scene, fog, object, hide);
    }
}

/// Applies fog of war for `viewer`'s side to the whole scene, and reveals
/// whatever fog hid that has since left the scene's managed objects.
#[cfg(test)]
pub(crate) fn apply_fog(scene: &mut Scene, viewer: GameObject, fog: &mut FogState) {
    let vision = TeamVision::in_scene(scene, viewer);
    apply_fog_seen(scene, viewer, fog, &vision);
}

/// [`apply_fog`] by the side's `vision`, read beforehand.
pub(crate) fn apply_fog_seen(
    scene: &mut Scene,
    viewer: GameObject,
    fog: &mut FogState,
    vision: &TeamVision,
) {
    let objects = fog_managed(scene);
    apply_fog_to(scene, viewer, fog, vision, &objects);
    fog.hidden.retain(|id, _| scene.find(*id).is_some());
    fog.presence.retain(|id, _| scene.find(*id).is_some());
}

/// Fog of war as the local player's HUD keeps it from frame to frame.
#[derive(Clone, Debug, Default)]
pub(crate) struct PlayerFog {
    /// What fog hid from the player.
    pub state: FogState,
    /// The side's sight as the renderer's fog of war shows it, eased from
    /// one update to the next.
    pub sight: sight::FogSight,
    /// The arena and tanks read at the last update, shared by everything
    /// that asks what a side sees until the next.
    pub frame: Option<VisionFrame>,
}

/// The local player: the tank showing the tank HUD, or the one the player
/// drives among the tanks with a knockout HUD.
pub(crate) fn local_player(scene: &Scene) -> Option<GameObject> {
    scene.objects_with::<ComponentTankHud>().next().or_else(|| {
        scene
            .objects_with::<ComponentPoiseHud>()
            .find(|&tank| is_player(scene, tank))
    })
}

/// Reads the fog the HUD on `player` keeps.
pub(crate) fn read_fog<R>(
    scene: &Scene,
    player: GameObject,
    read: impl FnOnce(&PlayerFog) -> R,
) -> Option<R> {
    if scene.has::<ComponentTankHud>(player) {
        scene.read_component::<ComponentTankHud, _, _>(player, |hud| read(&hud.fog))
    } else {
        scene.read_component::<ComponentPoiseHud, _, _>(player, |hud| read(&hud.fog))
    }
}

/// Changes the fog the HUD on `player` keeps.
fn write_fog<R>(
    scene: &mut Scene,
    player: GameObject,
    write: impl FnOnce(&mut PlayerFog) -> R,
) -> Option<R> {
    if scene.has::<ComponentTankHud>(player) {
        scene.write_component::<ComponentTankHud, _>(player, |hud| write(&mut hud.fog))
    } else {
        scene.write_component::<ComponentPoiseHud, _>(player, |hud| write(&mut hud.fog))
    }
}

/// Runs the fog of war of the local player `player` on by `dt` seconds: hides
/// and shows what its side stops and starts seeing, and hands its sight to the
/// fog drawn over the ground. The player's HUD calls it once a frame.
pub(crate) fn update_fog(scene: &mut Scene, player: GameObject, dt: f32) {
    // Read the arena once this frame; fog, the HUD, the bots and every fog
    // refresh until the next update share it.
    let frame = {
        profile_scope!("Read arena");
        VisionFrame::read(scene)
    };
    let vision = frame.vision(scene, player);
    let Some(mut fog) = write_fog(scene, player, std::mem::take) else {
        return;
    };
    fog.state.advance(dt);
    apply_fog_seen(scene, player, &mut fog.state, &vision);
    fog.sight.update(&vision, dt);
    fog.frame = Some(frame);
    sight::show_sight(scene, fog.sight.sight());
    write_fog(scene, player, |kept| *kept = fog);
}

/// What the side of `tank` sees now, over the [`VisionFrame`] the local
/// player's HUD read at its last update.
pub(crate) fn side_vision(scene: &Scene, tank: GameObject) -> TeamVision {
    // While no HUD updates, there is no frame to share.
    local_player(scene)
        .filter(|&player| {
            scene.is_component_enabled::<ComponentTankHud>(player)
                && scene.is_component_enabled::<ComponentPoiseHud>(player)
        })
        .and_then(|player| {
            read_fog(scene, player, |fog| {
                fog.frame.as_ref().map(|frame| frame.vision(scene, tank))
            })
            .flatten()
        })
        .unwrap_or_else(|| TeamVision::in_scene(scene, tank))
}

/// Re-applies the local player's fog of war after `objects` spawned or moved
/// this frame, so they hide or reappear the same frame whatever order the
/// update hooks run in. A move by a tank on the local player's side changes
/// what the side sees and refreshes the whole scene; any other object only
/// refreshes itself and the effects that follow it.
pub(crate) fn refresh(scene: &mut Scene, objects: &[GameObject]) {
    let Some(viewer) = local_player(scene) else {
        return;
    };
    let vision = side_vision(scene, viewer);
    let Some(mut fog) = write_fog(scene, viewer, |fog| std::mem::take(&mut fog.state)) else {
        return;
    };
    if objects
        .iter()
        .any(|&object| is_live_tank(scene, object) && is_friendly(scene, viewer, object))
    {
        apply_fog_seen(scene, viewer, &mut fog, &vision);
    } else {
        let ids = objects
            .iter()
            .map(|&object| scene.uuid(object))
            .collect::<Vec<_>>();
        let mut affected = objects.to_vec();
        affected.extend(
            scene
                .query::<ComponentCombatEffectLifetime>()
                .filter(|(_, effect)| ids.contains(&effect.follow.id()))
                .map(|(object, _)| object),
        );
        affected.dedup();
        apply_fog_to(scene, viewer, &mut fog, &vision, &affected);
    }
    write_fog(scene, viewer, |kept| kept.state = fog);
}

pub mod fog_of_war;
pub mod line_of_sight;
pub(crate) mod sight;
#[cfg(test)]
mod tests;
