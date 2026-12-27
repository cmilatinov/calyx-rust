use std::collections::VecDeque;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

use nalgebra::UnitQuaternion;
use nalgebra_glm::{vec3, vec4, Vec3};

use crate as calyx_engine;
use crate::component::{
    component, ComponentCollider, ComponentEventContext, ComponentGizmos, ComponentReadContext,
    ComponentUpdate, HookTarget,
};
use crate::input::Input;
use crate::math::Transform;
use crate::navigation::build::is_still;
use crate::navigation::{ComponentNavMeshSurface, NavMesh};
use crate::physics::PhysicsQuery;
use crate::render::{GizmoCategory, Gizmos};
use crate::resource::Resources;
use crate::scene::{GameObject, GameObjectRef, Scene};

/// Distances up to this count as none, in world units.
const CLOSE: f32 = 1e-3;

/// How far above the ground the gizmo draws the path and each velocity, so
/// that they do not cover each other.
const GIZMO_PATH_LIFT: f32 = 0.1;
const GIZMO_DESIRED_LIFT: f32 = 0.6;
const GIZMO_ACTUAL_LIFT: f32 = 0.9;
/// How long the pieces of the drawn path are, which follow the ground.
const GIZMO_PATH_PIECE: f32 = 0.5;
const GIZMO_TARGET_RADIUS: f32 = 0.5;
/// The marker sticks out of a model at the target.
const GIZMO_TARGET_HEIGHT: f32 = 2.0;

/// Walks its object across the mesh of a navigation surface, to a target
/// object or to a destination that code sets.
///
/// The object's position is where the agent stands on the ground, and it faces
/// along its +Z axis. Put a model whose centre is its origin on a child object.
///
/// The agent writes the object's transform and does not use physics. A rigid
/// body on the object should be kinematic. A collider without a body would
/// count as an obstacle in the mesh.
///
/// ```ignore
/// scene.write_component::<ComponentNavMeshAgent, _>(guard, |agent| {
///     agent.set_destination(door);
/// });
/// ```
// A disabled agent skips its update hook, so the object stays put.
#[component(
    uuid = "9c2b6e17-5d40-4f8a-8b3e-71a0d4c5f296",
    hooks(Update, Gizmos),
    can_disable
)]
#[derive(Clone)]
#[reflect_attr(name = "Navigation Agent", category = "Navigation")]
#[serde(default)]
pub struct ComponentNavMeshAgent {
    /// The object with the navigation surface to walk on.
    pub surface: GameObjectRef,
    /// The object to follow. It comes before a destination set from code.
    pub target: GameObjectRef,
    /// The top speed along the ground, in world units per second.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub speed: f32,
    /// How fast it speeds up and slows down, in world units per second
    /// squared.
    #[reflect_attr(min = 0.01, speed = 0.1)]
    pub acceleration: f32,
    /// How fast it turns to face where it goes, in degrees per second.
    #[reflect_attr(min = 0.0, speed = 1.0, unit = "°/s")]
    pub turn_speed: f32,
    /// How far from the end of its path it stops, measured along the path.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub stopping_distance: f32,
    /// Whether the agent moves its object. When off, it leaves the object
    /// alone, and other code moves it by [`Self::desired_velocity`].
    pub move_object: bool,
    #[serde(skip)]
    #[reflect_skip]
    destination: Option<Vec3>,
    #[serde(skip)]
    #[reflect_skip]
    state: NavMeshAgentState,
    #[serde(skip)]
    #[reflect_skip]
    route: Option<Route>,
    #[serde(skip)]
    #[reflect_skip]
    desired_velocity: Vec3,
    #[serde(skip)]
    #[reflect_skip]
    velocity: Vec3,
    /// Where the object was after the last update.
    #[serde(skip)]
    #[reflect_skip]
    last_position: Option<Vec3>,
    #[serde(skip)]
    #[reflect_skip]
    has_warned: bool,
}

/// What a [`ComponentNavMeshAgent`] is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NavMeshAgentState {
    /// It has no target and no destination.
    #[default]
    NoDestination,
    /// It is on its way.
    Moving,
    /// It is within its stopping distance of the target.
    Arrived,
    /// It cannot reach the target. It goes to the reachable point nearest to
    /// it and stays there. Without a mesh it stays where it is.
    Partial,
}

/// A planned path, and what it was planned for.
#[derive(Clone, Debug)]
struct Route {
    mesh: Arc<NavMesh>,
    target: Vec3,
    /// Where the object is when only the agent moves it.
    position: Vec3,
    /// The points still ahead.
    points: VecDeque<Vec3>,
    is_partial: bool,
}

impl Default for ComponentNavMeshAgent {
    fn default() -> Self {
        Self {
            surface: Default::default(),
            target: Default::default(),
            speed: 3.5,
            acceleration: 8.0,
            turn_speed: 360.0,
            stopping_distance: 0.0,
            move_object: true,
            destination: None,
            state: Default::default(),
            route: None,
            desired_velocity: Vec3::zeros(),
            velocity: Vec3::zeros(),
            last_position: None,
            has_warned: false,
        }
    }
}

impl ComponentNavMeshAgent {
    /// Sends the agent to the ground at or below `point`, and stops following
    /// [`Self::target`].
    pub fn set_destination(&mut self, point: Vec3) {
        let followed = std::mem::take(&mut self.target);
        if self.destination != Some(point) || !followed.id().is_nil() {
            self.destination = Some(point);
            self.state = NavMeshAgentState::Moving;
        }
    }

    /// Stops the agent where it is, and clears its destination and
    /// [`Self::target`].
    pub fn stop(&mut self) {
        self.target = Default::default();
        self.destination = None;
        self.rest(NavMeshAgentState::NoDestination);
    }

    /// What the agent is doing, as of its last update.
    pub fn state(&self) -> NavMeshAgentState {
        self.state
    }

    /// The points still ahead of the agent, ending where its path does. Empty
    /// without a path.
    pub fn remaining_path(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.route
            .iter()
            .flat_map(|route| route.points.iter().copied())
    }

    /// The velocity along the ground that the agent wants, in world units per
    /// second. Its Y is zero. It speeds up and slows down by
    /// [`Self::acceleration`].
    pub fn desired_velocity(&self) -> Vec3 {
        self.desired_velocity
    }

    /// The velocity its object had in the last update, whatever moved it.
    pub fn velocity(&self) -> Vec3 {
        self.velocity
    }

    /// Where the agent should go, before it is put on the ground.
    fn goal(&self, scene: &Scene) -> Option<Vec3> {
        self.target
            .game_object(scene)
            .map(|target| scene.world_transform(target).position)
            .or(self.destination)
    }

    fn rest(&mut self, state: NavMeshAgentState) {
        self.state = state;
        self.route = None;
        self.desired_velocity = Vec3::zeros();
    }

    fn advance(&mut self, scene: &mut Scene, object: GameObject, seconds: f32) {
        let mut transform = scene.world_transform(object);
        let last = self.last_position.unwrap_or(transform.position);
        self.steer(scene, object, &mut transform, seconds);
        self.velocity = (transform.position - last) / seconds;
        self.last_position = Some(transform.position);
    }

    /// Plans if it has to, and takes this frame's step.
    fn steer(
        &mut self,
        scene: &mut Scene,
        object: GameObject,
        transform: &mut Transform,
        seconds: f32,
    ) {
        let Some(target) = self.goal(scene) else {
            self.rest(NavMeshAgentState::NoDestination);
            return;
        };
        let Some(ground) = Ground::new(scene, &self.surface) else {
            self.rest(NavMeshAgentState::Partial);
            if !std::mem::replace(&mut self.has_warned, true) {
                log::warn!(
                    "The navigation agent {} ({}) stays where it is: its surface has no mesh",
                    scene.name(object),
                    scene.uuid(object)
                );
            }
            return;
        };
        self.plan(scene, &ground, transform.position, target);
        let Some(route) = &mut self.route else {
            self.rest(NavMeshAgentState::Partial);
            return;
        };
        let distance = route.length_from(transform.position) - self.stopping_distance.max(0.0);
        let has_arrived = distance <= CLOSE;
        self.state = match (route.is_partial, has_arrived) {
            (true, _) => NavMeshAgentState::Partial,
            (false, true) => NavMeshAgentState::Arrived,
            (false, false) => NavMeshAgentState::Moving,
        };
        let direction = route.direction_from(transform.position);
        let Some(direction) = direction.filter(|_| !has_arrived) else {
            self.desired_velocity = Vec3::zeros();
            return;
        };
        // Only the part of its speed that points the new way is kept, so a
        // sharp corner slows it down.
        let acceleration = self.acceleration.max(0.0);
        let speed = (self.desired_velocity.dot(&direction).max(0.0) + acceleration * seconds)
            .min(self.speed.max(0.0))
            .min((2.0 * acceleration * distance).sqrt());
        let step = (speed * seconds).min(distance);
        self.desired_velocity = direction * (step / seconds);
        if !self.move_object {
            return;
        }
        let position = route.walk(transform.position, step);
        transform.position = ground.put_on(scene, object, position);
        route.position = transform.position;
        turn(transform, direction, self.turn_speed.to_radians() * seconds);
        scene.set_world_transform(object, transform.matrix());
    }

    /// Finds a new path when there is none, or when the target, the mesh or
    /// the object's position is not the one the path was made for.
    fn plan(&mut self, scene: &Scene, ground: &Ground, position: Vec3, target: Vec3) {
        let is_current = self.route.as_ref().is_some_and(|route| {
            route.target == target
                && Arc::ptr_eq(&route.mesh, &ground.mesh)
                && (position - route.position).norm() <= CLOSE
        });
        if is_current {
            return;
        }
        crate::profile_scope!("Navigation path");
        self.route = ground
            .mesh
            .find_path(position, ground.below(scene, target))
            .map(|path| {
                let mut points = VecDeque::from(path.points);
                // The path starts on the mesh. An agent beside the mesh must
                // go there first, and one that is only a cell of the grid
                // away can go straight on.
                let to_mesh = points.front().map(|start| flat(start - position).norm());
                if points.len() > 1 && to_mesh.is_some_and(|way| way <= ground.cell_size) {
                    points.pop_front();
                }
                Route {
                    mesh: ground.mesh.clone(),
                    target,
                    position,
                    points,
                    is_partial: path.is_partial,
                }
            });
    }
}

impl Route {
    /// How long the way from `position` to the end is, seen from above.
    fn length_from(&self, position: Vec3) -> f32 {
        let mut from = position;
        self.points
            .iter()
            .map(|&point| flat(point - std::mem::replace(&mut from, point)).norm())
            .sum()
    }

    /// The way to the next point that is not where the agent already is.
    fn direction_from(&self, position: Vec3) -> Option<Vec3> {
        self.points
            .iter()
            .map(|point| flat(point - position))
            .find(|way| way.norm() > CLOSE)
            .map(|way| way.normalize())
    }

    /// The point `distance` further along, dropping the points on the way.
    fn walk(&mut self, position: Vec3, mut distance: f32) -> Vec3 {
        let mut position = position;
        while let Some(&next) = self.points.front() {
            let length = flat(next - position).norm();
            if length > distance {
                return position + (next - position) * (distance / length);
            }
            distance -= length;
            position = next;
            self.points.pop_front();
        }
        position
    }
}

/// The mesh and the colliders of an agent's surface.
struct Ground {
    mesh: Arc<NavMesh>,
    /// How exact the mesh's edges are.
    cell_size: f32,
    groups: u32,
    /// The clearance the agent needs, and the highest step it climbs.
    height: f32,
    step_height: f32,
    /// The lowest point of the surface's box.
    bottom: f32,
}

impl Ground {
    fn new(scene: &Scene, surface: &GameObjectRef) -> Option<Self> {
        let object = surface.game_object(scene)?;
        let mesh = scene.nav_mesh(object)?;
        let position = scene.world_transform(object).position;
        scene.read_component::<ComponentNavMeshSurface, _, _>(object, |surface| Self {
            mesh,
            cell_size: surface.agent().cell_size(),
            groups: surface.groups.0,
            height: surface.agent_height,
            step_height: surface.step_height,
            bottom: surface.walk_box(position).min.y,
        })
    }

    /// The ground below `target`, or `target` itself when there is none.
    fn below(&self, scene: &Scene, target: Vec3) -> Vec3 {
        let start = target + vec3(0.0, self.step_height, 0.0);
        self.cast_down(scene, None, start, start.y - self.bottom)
            .unwrap_or(target)
    }

    /// `position`, which is close to the ground, at the ground's height.
    fn put_on(&self, scene: &Scene, agent: GameObject, position: Vec3) -> Vec3 {
        // The mesh has at least this much room above it.
        let start = position + vec3(0.0, self.height, 0.0);
        let height = self
            .cast_down(scene, Some(agent), start, self.height * 2.0)
            .or_else(|| self.mesh.nearest_point(position))
            .map_or(position.y, |ground| ground.y);
        vec3(position.x, height, position.z)
    }

    /// Where a ray down from `start` meets the top of a collider that counts
    /// for the surface.
    fn cast_down(
        &self,
        scene: &Scene,
        exclude: Option<GameObject>,
        start: Vec3,
        distance: f32,
    ) -> Option<Vec3> {
        let counts = |object: GameObject| {
            is_still(scene, object)
                && scene
                    .read_component::<ComponentCollider, _, _>(object, |collider| {
                        collider.groups.memberships & self.groups != 0
                    })
                    .unwrap_or(false)
        };
        let query = PhysicsQuery {
            exclude,
            ..PhysicsQuery::default().filtered(&counts)
        };
        scene
            .physics()
            .cast_ray(start, vec3(0.0, -1.0, 0.0), distance, true, query)
            // A ray that starts inside a collider has no such normal.
            .filter(|hit| hit.normal.y > 0.0)
            .map(|hit| hit.point)
    }
}

/// Turns `transform` around the vertical towards `direction`, by at most
/// `max_angle`.
fn turn(transform: &mut Transform, direction: Vec3, max_angle: f32) {
    let forward = transform.rotation * vec3(0.0, 0.0, 1.0);
    let angle = direction.x.atan2(direction.z) - forward.x.atan2(forward.z);
    let angle = (angle + PI).rem_euclid(TAU) - PI;
    let turn = angle.clamp(-max_angle, max_angle);
    transform.rotation =
        UnitQuaternion::from_axis_angle(&nalgebra::Vector3::y_axis(), turn) * transform.rotation;
}

/// `way` as seen from above.
fn flat(way: Vec3) -> Vec3 {
    vec3(way.x, 0.0, way.z)
}

impl ComponentUpdate for ComponentNavMeshAgent {
    fn update(
        this: HookTarget<Self>,
        ctx: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        let ComponentEventContext {
            scene, game_object, ..
        } = ctx;
        let seconds = resources.time.delta_time;
        if seconds <= 0.0 {
            return;
        }
        let Some(mut agent) = this.write(scene, std::mem::take) else {
            return;
        };
        agent.advance(scene, game_object, seconds);
        this.write(scene, |component| *component = agent);
    }
}

impl ComponentGizmos for ComponentNavMeshAgent {
    const CATEGORY: GizmoCategory = GizmoCategory::Navigation;

    /// The target, the remaining path, the desired velocity and the actual
    /// one. A velocity's arrow is as long as the way it covers in a second.
    fn draw_gizmos(this: HookTarget<Self>, ctx: ComponentReadContext, gizmos: &mut Gizmos) {
        let ComponentReadContext {
            scene, game_object, ..
        } = ctx;
        if !scene.is_component_enabled::<Self>(game_object) {
            return;
        }
        let position = scene.world_transform(game_object).position;
        let above = |point: Vec3, lift: f32| point + vec3(0.0, lift, 0.0);
        this.read(scene, |agent| {
            if let Some(target) = agent.goal(scene) {
                gizmos.set_color(&vec4(1.0, 0.85, 0.1, 1.0));
                gizmos.wire_sphere(&target, GIZMO_TARGET_RADIUS);
                gizmos.line(&target, &above(target, GIZMO_TARGET_HEIGHT));
            }
            gizmos.set_color(&vec4(0.2, 1.0, 0.35, 1.0));
            if let Some(ground) = Ground::new(scene, &agent.surface) {
                let mut corner = position;
                let mut from = above(position, GIZMO_PATH_LIFT);
                for next in agent.remaining_path() {
                    let way = next - corner;
                    let pieces = (flat(way).norm() / GIZMO_PATH_PIECE).ceil().max(1.0);
                    for piece in 1..=pieces as u32 {
                        let point = corner + way * (piece as f32 / pieces);
                        let point = ground.put_on(scene, game_object, point);
                        let to = above(point, GIZMO_PATH_LIFT);
                        gizmos.line(&from, &to);
                        from = to;
                    }
                    corner = next;
                }
            }
            gizmos.set_color(&vec4(0.2, 0.5, 1.0, 1.0));
            let from = above(position, GIZMO_DESIRED_LIFT);
            draw_arrow(gizmos, from, agent.desired_velocity);
            gizmos.set_color(&vec4(1.0, 0.35, 0.1, 1.0));
            draw_arrow(gizmos, above(position, GIZMO_ACTUAL_LIFT), agent.velocity);
        });
    }
}

fn draw_arrow(gizmos: &mut Gizmos, from: Vec3, way: Vec3) {
    let length = way.norm();
    if length <= CLOSE {
        return;
    }
    let to = from + way;
    gizmos.line(&from, &to);
    let back = way * (-(length * 0.25).min(0.4) / length);
    let side = vec3(-back.z, 0.0, back.x) * 0.5;
    gizmos.line(&to, &(to + back + side));
    gizmos.line(&to, &(to + back - side));
}

#[cfg(test)]
mod tests;
