use crate::component::{
    ColliderShape, ComponentCollider, ComponentRigidBody, ComponentTransform, Orientation,
    RigidBodyType,
};
use crate::core::{Time, TimeType};
use crate::math::Transform;
use crate::physics::events::{CollisionEvents, ContactKind};
use crate::physics::mesh_shapes::{MeshShapeKind, MeshShapes};
use crate::physics::{PhysicsConfiguration, PhysicsQuery, PhysicsRayHit, PhysicsShapeCastHit};
use crate::scene::{GameObject, Scene};
use indexmap::IndexMap;
use legion::Entity;
use nalgebra::{Point3, Translation3, UnitQuaternion, Vector3};
use rapier3d::parry::query::ShapeCastOptions;
use rapier3d::prelude::*;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct PhysicsContext {
    /// The island manager, which detects what object is sleeping
    /// (not moving much) to reduce computations.
    pub islands: IslandManager,
    /// The broad-phase, which detects potential contact pairs.
    pub broad_phase: DefaultBroadPhase,
    /// The narrow-phase, which computes contact points, tests intersections,
    /// and maintain the contact and intersection graphs.
    pub narrow_phase: NarrowPhase,
    /// The set of rigid-bodies part of the simulation.
    pub bodies: RigidBodySet,
    /// The set of colliders part of the simulation.
    pub colliders: ColliderSet,
    /// The set of impulse joints part of the simulation.
    pub impulse_joints: ImpulseJointSet,
    /// The set of multibody joints part of the simulation.
    pub multibody_joints: MultibodyJointSet,
    /// The solver, which handles Continuous Collision Detection (CCD).
    pub ccd_solver: CCDSolver,
    /// The physics pipeline, which advance the simulation step by step.
    pub physics_pipeline: PhysicsPipeline,
    /// The query pipeline, which performs scene queries (ray-casting, point projection, etc.)
    pub query_pipeline: QueryPipeline,
    /// The integration parameters, controlling various low-level coefficient of the simulation.
    pub integration_parameters: IntegrationParameters,
    // Rapier's results depend on the order it is called in, so the maps that
    // are iterated keep the same order in every run.
    pub(crate) entity_rigid_body: IndexMap<Entity, RigidBodyHandle>,
    pub(crate) entity_collider: IndexMap<Entity, ColliderHandle>,
    pub(crate) collider_object: HashMap<ColliderHandle, GameObject>,
    /// Velocity changes queued on each rigid body, in call order, applied
    /// before the next step once the body is in the physics world.
    pending_motion: IndexMap<Entity, Vec<RigidBodyMotion>>,
    /// The shapes of the mesh colliders.
    pub(super) mesh_shapes: MeshShapes,
    /// The objects whose triangle mesh collider is left out because its body
    /// is dynamic, so each is warned about once.
    pub(super) refused_colliders: HashSet<Entity>,
    accumulated_time: TimeType,
    /// Collision and contact-force events from the most recent physics step.
    pub events: CollisionEvents,
}

impl PhysicsContext {
    const TIME_STEP: f32 = 1.0 / 60.0;

    fn isometry(transform: &Transform) -> Isometry<f32> {
        Isometry::from_parts(Translation3::from(transform.position), transform.rotation)
    }

    /// A Rapier body for `rigid_body`, enabled as the scene holds the
    /// component.
    pub(super) fn rigid_body_from_component(
        transform: &Transform,
        rigid_body: &ComponentRigidBody,
        enabled: bool,
    ) -> RigidBody {
        RigidBodyBuilder::new(rigid_body.ty.into())
            .position(Self::isometry(transform))
            .enabled(enabled)
            .additional_mass(rigid_body.mass)
            .gravity_scale(rigid_body.gravity_scale)
            .can_sleep(rigid_body.can_sleep)
            .build()
    }

    /// The Rapier shape of a primitive, or `None` for a mesh shape, which
    /// [`MeshShapes`] builds.
    pub(crate) fn primitive_shape(shape: &ColliderShape) -> Option<SharedShape> {
        Some(match *shape {
            ColliderShape::Sphere { radius } => SharedShape::ball(radius),
            ColliderShape::Capsule {
                orientation,
                height,
                radius,
            } => match orientation {
                Orientation::X => SharedShape::capsule_x(height, radius),
                Orientation::Y => SharedShape::capsule_y(height, radius),
                Orientation::Z => SharedShape::capsule_z(height, radius),
            },
            ColliderShape::Cuboid { half_extents } => {
                SharedShape::cuboid(half_extents.x, half_extents.y, half_extents.z)
            }
            ColliderShape::Cone { height, radius } => SharedShape::cone(height, radius),
            ColliderShape::ConvexHull { .. } | ColliderShape::TriangleMesh { .. } => return None,
        })
    }

    /// A Rapier collider of `shape` for `collider`, enabled as the scene
    /// holds the component.
    pub(super) fn collider_from_component(
        transform: &Transform,
        shape: SharedShape,
        collider: &ComponentCollider,
        enabled: bool,
    ) -> Collider {
        ColliderBuilder::new(shape)
            .position(Self::isometry(transform))
            .enabled(enabled)
            .friction(collider.friction)
            .density(collider.density)
            .collision_groups(collider.groups.into())
            .active_events(ActiveEvents::COLLISION_EVENTS | ActiveEvents::CONTACT_FORCE_EVENTS)
            .build()
    }

    pub fn prepare(scene: &mut Scene) {
        Self::remove_stale_physics_objects(scene);
        Self::sync_rigid_bodies(scene);
        Self::sync_colliders(scene);
        Self::sync_transforms(scene);
        let physics = scene.physics_mut();
        physics.query_pipeline.update(&physics.colliders);
    }

    /// The object `collider` was made for, which may have been deleted since
    /// the last [`Self::prepare`].
    pub(crate) fn collider_object(&self, collider: ColliderHandle) -> Option<GameObject> {
        self.collider_object.get(&collider).copied()
    }

    /// Calls `cast` with the Rapier filter that sees what `query` does.
    fn with_filter<T>(&self, query: PhysicsQuery, cast: impl FnOnce(QueryFilter) -> T) -> T {
        // A step puts a collider that was just disabled back into Rapier's query
        // pipeline.
        let accepts = |handle: ColliderHandle, collider: &Collider| {
            collider.is_enabled()
                && self
                    .collider_object(handle)
                    .is_some_and(|object| query.accepts(object))
        };
        let mut filter = QueryFilter::default().predicate(&accepts);
        filter.groups = query.groups.map(Into::into);
        cast(filter)
    }

    /// Casts a normalized ray through the current physics world.
    ///
    /// `max_distance` is measured in world units. A zero-length direction
    /// returns no hit.
    ///
    /// `query` picks the colliders it sees.
    pub fn cast_ray(
        &self,
        origin: Vector3<f32>,
        direction: Vector3<f32>,
        max_distance: f32,
        solid: bool,
        query: PhysicsQuery,
    ) -> Option<PhysicsRayHit> {
        let distance = direction.norm();
        if distance <= f32::EPSILON || max_distance <= 0.0 {
            return None;
        }

        let ray_direction = direction / distance;
        let ray = Ray::new(Point3::from(origin), ray_direction);
        let (collider, intersection) = self.with_filter(query, |filter| {
            self.query_pipeline.cast_ray_and_get_normal(
                &self.bodies,
                &self.colliders,
                &ray,
                max_distance,
                solid,
                filter,
            )
        })?;

        Some(PhysicsRayHit {
            object: self.collider_object(collider)?,
            distance: intersection.time_of_impact,
            point: origin + ray_direction * intersection.time_of_impact,
            normal: intersection.normal,
        })
    }

    /// Casts a collider primitive through the current physics world.
    ///
    /// The velocity vector determines the cast direction and distance. Use
    /// `max_time_of_impact` to clamp how far along that velocity the query may
    /// report hits. Only a primitive can be cast: a mesh `shape` hits nothing.
    ///
    /// `query` picks the colliders it sees.
    pub fn cast_shape(
        &self,
        shape: ColliderShape,
        position: Vector3<f32>,
        rotation: UnitQuaternion<f32>,
        velocity: Vector3<f32>,
        max_time_of_impact: f32,
        query: PhysicsQuery,
    ) -> Option<PhysicsShapeCastHit> {
        if velocity.norm_squared() <= f32::EPSILON || max_time_of_impact <= 0.0 {
            return None;
        }

        let shape = Self::primitive_shape(&shape)?;
        let shape_pos = Isometry::from_parts(Translation3::from(position), rotation);
        let options = ShapeCastOptions::with_max_time_of_impact(max_time_of_impact);
        let (collider, hit) = self.with_filter(query, |filter| {
            self.query_pipeline.cast_shape(
                &self.bodies,
                &self.colliders,
                &shape_pos,
                &velocity,
                shape.as_ref(),
                options,
                filter,
            )
        })?;

        Some(PhysicsShapeCastHit {
            object: self.collider_object(collider)?,
            time_of_impact: hit.time_of_impact,
            // The query pipeline reports `normal1` on the hit collider in
            // world space.
            normal: hit.normal1.into_inner(),
        })
    }

    /// Returns the object of a collider that overlaps a collider primitive
    /// placed at `position` and `rotation`, if any. A mesh `shape` overlaps
    /// nothing.
    ///
    /// `query` picks the colliders it sees.
    pub fn intersect_shape(
        &self,
        shape: ColliderShape,
        position: Vector3<f32>,
        rotation: UnitQuaternion<f32>,
        query: PhysicsQuery,
    ) -> Option<GameObject> {
        let shape = Self::primitive_shape(&shape)?;
        let shape_pos = Isometry::from_parts(Translation3::from(position), rotation);
        let collider = self.with_filter(query, |filter| {
            self.query_pipeline.intersection_with_shape(
                &self.bodies,
                &self.colliders,
                &shape_pos,
                shape.as_ref(),
                filter,
            )
        })?;
        self.collider_object(collider)
    }

    /// The world-space box round the collider on `object`, as its least and
    /// greatest corners, or `None` while the physics world has none for it.
    pub fn collider_bounds(&self, object: GameObject) -> Option<(Vector3<f32>, Vector3<f32>)> {
        let handle = self.entity_collider.get(&object.entity())?;
        let bounds = self.colliders.get(*handle)?.compute_aabb();
        Some((bounds.mins.coords, bounds.maxs.coords))
    }

    /// Queues `motion` on `entity`'s rigid body for the next physics step,
    /// after the changes already queued on it.
    pub(crate) fn queue_motion(&mut self, entity: Entity, motion: RigidBodyMotion) {
        self.pending_motion.entry(entity).or_default().push(motion);
    }

    /// The linear velocity of `entity`'s rigid body in the physics world.
    pub(crate) fn linear_velocity(&self, entity: Entity) -> Option<Vector3<f32>> {
        let handle = self.entity_rigid_body.get(&entity)?;
        Some(*self.bodies.get(*handle)?.linvel())
    }

    /// The angular velocity of `entity`'s rigid body in the physics world.
    pub(crate) fn angular_velocity(&self, entity: Entity) -> Option<Vector3<f32>> {
        let handle = self.entity_rigid_body.get(&entity)?;
        Some(*self.bodies.get(*handle)?.angvel())
    }

    /// Applies the queued velocity changes of every body already in the
    /// physics world, in call order, waking it. A body not created yet keeps
    /// its queue for a later step.
    fn apply_pending_motion(&mut self) {
        if self.pending_motion.is_empty() {
            return;
        }
        let bodies = &mut self.bodies;
        let colliders = &self.colliders;
        let entity_rigid_body = &self.entity_rigid_body;
        self.pending_motion.retain(|entity, motions| {
            let Some(rb) = entity_rigid_body
                .get(entity)
                .and_then(|handle| bodies.get_mut(*handle))
            else {
                return true;
            };
            // Rapier folds a new collider or mass into the body's mass only
            // when it steps, and an impulse is divided by that mass now.
            rb.recompute_mass_properties_from_colliders(colliders);
            for motion in motions.drain(..) {
                match motion {
                    RigidBodyMotion::LinearVelocity(velocity) => rb.set_linvel(velocity, true),
                    RigidBodyMotion::AngularVelocity(velocity) => rb.set_angvel(velocity, true),
                    RigidBodyMotion::Impulse(impulse) => rb.apply_impulse(impulse, true),
                    RigidBodyMotion::TorqueImpulse(impulse) => {
                        rb.apply_torque_impulse(impulse, true)
                    }
                }
            }
            false
        });
    }

    /// Removes Rapier objects whose owning scene entities have been deleted
    /// or no longer carry the rigid body / collider component.
    fn remove_stale_physics_objects(scene: &mut Scene) {
        let live_bodies: HashSet<Entity> = scene
            .objects_with::<ComponentRigidBody>()
            .map(GameObject::entity)
            .collect();
        let live_colliders: HashSet<Entity> = scene
            .objects_with::<ComponentCollider>()
            .map(GameObject::entity)
            .collect();
        let physics = scene.physics_mut();
        physics
            .pending_motion
            .retain(|entity, _| live_bodies.contains(entity));
        let stale_bodies: Vec<_> = physics
            .entity_rigid_body
            .iter()
            .filter_map(|(&entity, &handle)| {
                (!live_bodies.contains(&entity)).then_some((entity, handle))
            })
            .collect();

        for (entity, handle) in stale_bodies {
            physics.entity_rigid_body.swap_remove(&entity);
            physics.bodies.remove(
                handle,
                &mut physics.islands,
                &mut physics.colliders,
                &mut physics.impulse_joints,
                &mut physics.multibody_joints,
                true,
            );
        }

        let stale_colliders: Vec<_> = physics
            .entity_collider
            .iter()
            .filter_map(|(&entity, &handle)| {
                (!live_colliders.contains(&entity) || physics.colliders.get(handle).is_none())
                    .then_some((entity, handle))
            })
            .collect();

        for (entity, handle) in stale_colliders {
            physics.remove_collider(entity, handle);
        }

        let colliders = &physics.colliders;
        physics.collider_object.retain(|handle, object| {
            live_colliders.contains(&object.entity()) && colliders.get(*handle).is_some()
        });
    }

    /// Removes `entity`'s collider from the physics world.
    fn remove_collider(&mut self, entity: Entity, handle: ColliderHandle) {
        self.entity_collider.swap_remove(&entity);
        if self.colliders.get(handle).is_some() {
            self.colliders
                .remove(handle, &mut self.islands, &mut self.bodies, true);
        }
        self.collider_object.remove(&handle);
    }

    /// Creates a Rapier body for each new rigid body component, and reapplies
    /// the properties of each rigid body written since the last sync, as the
    /// scene's change set records.
    fn sync_rigid_bodies(scene: &mut Scene) {
        let written = scene.take_writes::<ComponentRigidBody>();
        let physics = scene.physics();
        // Read the scene first, then apply what changed to its physics world.
        let changed: Vec<_> = scene
            .query::<ComponentRigidBody>()
            .filter_map(|(go, c_rb)| {
                let handle = physics.entity_rigid_body.get(&go.entity()).copied();
                if handle.is_some() && !written.contains(&go.entity()) {
                    return None;
                }
                let enabled = scene.is_component_enabled::<ComponentRigidBody>(go);
                Some(match handle {
                    None => {
                        let transform = scene.world_transform(go);
                        let rigid_body = Self::rigid_body_from_component(&transform, c_rb, enabled);
                        RigidBodySync::Insert(go.entity(), Box::new(rigid_body))
                    }
                    Some(handle) => RigidBodySync::Apply(
                        handle,
                        ComponentRigidBody {
                            ty: c_rb.ty,
                            mass: c_rb.mass,
                            gravity_scale: c_rb.gravity_scale,
                            can_sleep: c_rb.can_sleep,
                        },
                        enabled,
                    ),
                })
            })
            .collect();
        let physics = scene.physics_mut();
        for change in changed {
            match change {
                RigidBodySync::Insert(entity, rigid_body) => {
                    let handle = physics.bodies.insert(*rigid_body);
                    physics.entity_rigid_body.insert(entity, handle);
                }
                RigidBodySync::Apply(handle, c_rb, enabled) => {
                    Self::apply_rigid_body(&mut physics.bodies[handle], &c_rb, enabled);
                }
            }
        }
    }

    /// Applies `component`'s properties, and whether the scene holds it
    /// enabled, to an existing Rapier body.
    fn apply_rigid_body(rb: &mut RigidBody, component: &ComponentRigidBody, enabled: bool) {
        rb.set_enabled(enabled);
        rb.set_body_type(component.ty.into(), true);
        rb.set_additional_mass(component.mass, true);
        rb.set_gravity_scale(component.gravity_scale, true);
        let activation = rb.activation_mut();
        if component.can_sleep {
            activation.normalized_linear_threshold =
                RigidBodyActivation::default_normalized_linear_threshold();
            activation.angular_threshold = RigidBodyActivation::default_angular_threshold();
        } else {
            activation.normalized_linear_threshold = -1.0;
            activation.angular_threshold = -1.0;
            rb.wake_up(true);
        }
    }

    /// Creates a Rapier collider for each new collider component, and
    /// reapplies the properties of each collider written since the last sync,
    /// as the scene's change set records.
    ///
    /// A mesh collider is also reapplied when its shape changes without a
    /// write, by its object's scale or its mesh reloading, and has no Rapier
    /// collider while its mesh makes no shape or its body refuses it.
    fn sync_colliders(scene: &mut Scene) {
        let written = scene.take_writes::<ComponentCollider>();
        let mut mesh_shapes = std::mem::take(&mut scene.physics_mut().mesh_shapes);
        mesh_shapes.begin(scene.registries());
        let mut refused = HashSet::new();
        let physics = scene.physics();
        // Read the scene first, then apply what changed to its physics world.
        let changed: Vec<_> = scene
            .query::<ComponentCollider>()
            .filter_map(|(go, c_collider)| {
                let handle = physics.entity_collider.get(&go.entity()).copied();
                let mut unchanged = handle.is_some() && !written.contains(&go.entity());
                let shape = match &c_collider.shape {
                    ColliderShape::ConvexHull { mesh } => {
                        let scale = scene.world_transform(go).scale;
                        mesh_shapes.get(scene.registries(), MeshShapeKind::ConvexHull, mesh, scale)
                    }
                    ColliderShape::TriangleMesh { .. } if Self::on_dynamic_body(scene, go) => {
                        refused.insert(go.entity());
                        if !physics.refused_colliders.contains(&go.entity()) {
                            log::warn!(
                                "The triangle mesh collider of {} ({}) is left out: its rigid \
                                 body is dynamic, and triangle meshes only work on static and \
                                 kinematic bodies. Use a convex hull or primitives.",
                                scene.name(go),
                                scene.uuid(go)
                            );
                        }
                        None
                    }
                    ColliderShape::TriangleMesh { mesh } => {
                        let scale = scene.world_transform(go).scale;
                        mesh_shapes.get(
                            scene.registries(),
                            MeshShapeKind::TriangleMesh,
                            mesh,
                            scale,
                        )
                    }
                    _ if unchanged => return None,
                    primitive => Self::primitive_shape(primitive),
                };
                let Some(shape) = shape else {
                    return handle.map(|handle| ColliderSync::Remove(go.entity(), handle));
                };
                if unchanged {
                    // Only a mesh shape gets here: compare it to the one held.
                    unchanged = handle.is_some_and(|handle| {
                        Arc::ptr_eq(&physics.colliders[handle].shared_shape().0, &shape.0)
                    });
                }
                if unchanged {
                    return None;
                }
                let enabled = scene.is_component_enabled::<ComponentCollider>(go);
                Some(match handle {
                    None => {
                        let parent = Self::collider_body(scene, go);
                        let rb_handle = parent
                            .and_then(|p| physics.entity_rigid_body.get(&p.entity()).copied());
                        let transform = parent
                            .map(|p| scene.transform_relative_to(go, p))
                            .unwrap_or_else(|| scene.world_transform(go));
                        let collider =
                            Self::collider_from_component(&transform, shape, c_collider, enabled);
                        ColliderSync::Insert(go, Box::new(collider), rb_handle)
                    }
                    Some(handle) => ColliderSync::Apply(
                        handle,
                        shape,
                        ComponentCollider {
                            shape: c_collider.shape.clone(),
                            friction: c_collider.friction,
                            density: c_collider.density,
                            groups: c_collider.groups,
                        },
                        enabled,
                    ),
                })
            })
            .collect();
        mesh_shapes.end();
        let physics = scene.physics_mut();
        physics.mesh_shapes = mesh_shapes;
        physics.refused_colliders = refused;
        for change in changed {
            match change {
                ColliderSync::Insert(object, collider, rb_handle) => {
                    let handle = match rb_handle {
                        None => physics.colliders.insert(*collider),
                        Some(rb_handle) => physics.colliders.insert_with_parent(
                            *collider,
                            rb_handle,
                            &mut physics.bodies,
                        ),
                    };
                    physics.entity_collider.insert(object.entity(), handle);
                    physics.collider_object.insert(handle, object);
                }
                ColliderSync::Apply(handle, shape, c_collider, enabled) => {
                    let collider = &mut physics.colliders[handle];
                    Self::apply_collider(collider, shape, &c_collider, enabled);
                }
                ColliderSync::Remove(entity, handle) => physics.remove_collider(entity, handle),
            }
        }
    }

    /// Applies `shape`, `component`'s properties, and whether the scene holds
    /// it enabled, to an existing Rapier collider.
    fn apply_collider(
        collider: &mut Collider,
        shape: SharedShape,
        component: &ComponentCollider,
        enabled: bool,
    ) {
        collider.set_enabled(enabled);
        collider.set_shape(shape);
        collider.set_friction(component.friction);
        collider.set_density(component.density);
        collider.set_collision_groups(component.groups.into());
    }

    /// Sync explicit scene transform edits into Rapier before stepping.
    ///
    /// Dynamic bodies normally flow Rapier -> scene in `update()`, so their
    /// scene transforms already match their rigid bodies on the next frame.
    /// When editor tools or gameplay code intentionally teleport a dynamic
    /// object, this catches the mismatch before Rapier overwrites it with a
    /// stale body pose.
    fn sync_transforms(scene: &mut Scene) {
        let physics = scene.physics();
        // Read every pose from the scene first, then place the bodies and
        // colliders.
        let bodies: Vec<_> = scene
            .query::<ComponentRigidBody>()
            .filter_map(|(go, c_rb)| {
                let handle = *physics.entity_rigid_body.get(&go.entity())?;
                Some((handle, c_rb.ty, scene.world_transform(go)))
            })
            .collect();
        let colliders: Vec<_> = scene
            .objects_with::<ComponentCollider>()
            .filter_map(|go| {
                let handle = *physics.entity_collider.get(&go.entity())?;
                let parent = Self::collider_body(scene, go);
                let body = parent.and_then(|p| physics.entity_rigid_body.get(&p.entity()));
                let transform = parent
                    .map(|p| scene.transform_relative_to(go, p))
                    .unwrap_or_else(|| scene.world_transform(go));
                Some((handle, body.copied(), Self::isometry(&transform)))
            })
            .collect();
        let physics = scene.physics_mut();
        for (handle, ty, transform) in bodies {
            let rb = &mut physics.bodies[handle];
            let position_changed =
                (*rb.translation() - transform.position).magnitude_squared() > 1e-8;
            let rotation_changed = rb.rotation().angle_to(&transform.rotation).abs() > 1e-5;
            if ty != RigidBodyType::Dynamic || position_changed {
                rb.set_translation(transform.position, true);
            }
            if ty != RigidBodyType::Dynamic || rotation_changed {
                rb.set_rotation(transform.rotation, true);
            }
        }
        for (c_handle, body, position) in colliders {
            // The object may have gained a body, or moved under another one,
            // since its collider was made.
            let held_by = physics.colliders[c_handle].parent();
            if held_by != body {
                // A sleeping body may have rested on the collider it loses.
                if let Some(body) = held_by {
                    physics.bodies[body].wake_up(true);
                }
                physics
                    .colliders
                    .set_parent(c_handle, body, &mut physics.bodies);
            }
            let c = &mut physics.colliders[c_handle];
            // An attached collider's position is relative to its body; setting
            // its world position would move it off the body until the body moves.
            match c.position_wrt_parent() {
                Some(current) if *current != position => c.set_position_wrt_parent(position),
                Some(_) => {}
                None => c.set_position(position),
            }
            // Rapier moves attached colliders to their body only when it steps,
            // so place them now: `prepare` rebuilds the query pipeline next.
            if let (Some(body), Some(offset)) = (c.parent(), c.position_wrt_parent().copied()) {
                let world = physics.bodies[body].position() * offset;
                if *c.position() != world {
                    c.set_position(world);
                }
            }
        }
    }

    /// The object whose rigid body a collider on `game_object` attaches to: its
    /// own, else the nearest ancestor's.
    pub(crate) fn collider_body(scene: &Scene, game_object: GameObject) -> Option<GameObject> {
        scene
            .read_component::<ComponentRigidBody, _, _>(game_object, |_| game_object)
            .or_else(|| scene.ancestor_with::<ComponentRigidBody>(game_object))
    }

    /// Whether a collider on `game_object` attaches to a dynamic body.
    fn on_dynamic_body(scene: &Scene, game_object: GameObject) -> bool {
        Self::collider_body(scene, game_object)
            .and_then(|body| scene.read_component::<ComponentRigidBody, _, _>(body, |rb| rb.ty))
            .is_some_and(|ty| ty == RigidBodyType::Dynamic)
    }

    pub fn update(scene: &mut Scene, time: &Time, config: &PhysicsConfiguration) {
        let physics = scene.physics_mut();
        let poses_before: HashMap<_, _> = physics
            .bodies
            .iter()
            .map(|(handle, body)| (handle, *body.position()))
            .collect();
        let (raw_collisions, raw_forces) = physics.step_simulation(time, config);

        // Resolve raw Rapier events directly to GameObjects.
        let resolve = |h: ColliderHandle| scene.collider_object(h);

        let collisions = raw_collisions
            .iter()
            .filter_map(|event| {
                let (h1, h2, started, sensor) = match *event {
                    rapier3d::geometry::CollisionEvent::Started(h1, h2, flags) => (
                        h1,
                        h2,
                        true,
                        flags.contains(rapier3d::geometry::CollisionEventFlags::SENSOR),
                    ),
                    rapier3d::geometry::CollisionEvent::Stopped(h1, h2, flags) => (
                        h1,
                        h2,
                        false,
                        flags.contains(rapier3d::geometry::CollisionEventFlags::SENSOR),
                    ),
                };
                Some(crate::physics::events::CollisionEvent {
                    object_a: resolve(h1)?,
                    object_b: resolve(h2)?,
                    kind: if started {
                        ContactKind::Started
                    } else {
                        ContactKind::Stopped
                    },
                    sensor,
                })
            })
            .collect();

        let contact_forces = raw_forces
            .iter()
            .filter_map(|&(h1, h2, magnitude)| {
                Some(crate::physics::events::ContactForceEvent {
                    object_a: resolve(h1)?,
                    object_b: resolve(h2)?,
                    total_force_magnitude: magnitude,
                })
            })
            .collect();

        let events = &mut scene.physics_mut().events;
        events.collisions = collisions;
        events.contact_forces = contact_forces;

        let physics = scene.physics();
        let poses: Vec<_> = scene
            .query::<(ComponentTransform, ComponentRigidBody)>()
            .filter_map(|(go, _)| {
                let handle = *physics.entity_rigid_body.get(&go.entity())?;
                let body = &physics.bodies[handle];
                let pose = *body.position();
                // A step rounds the pose of a kinematic body without velocity.
                let is_resting = body.is_kinematic() && !body.is_moving();
                let is_moved = !is_resting && poses_before.get(&handle) != Some(&pose);
                Some((go, pose, is_moved, scene.world_transform(go)))
            })
            .collect();
        for (go, pose, is_moved, old_transform) in poses {
            // Writing a pose rounds it, and the next `prepare` reads it back, so
            // a body that is written on every frame drifts. One that did not move
            // needs it only when a body above it has just moved its object.
            if !is_moved && scene.world_transform(go) == old_transform {
                continue;
            }
            let transform = Transform::from_components(
                pose.translation.vector,
                pose.rotation,
                old_transform.scale,
            );
            scene.set_world_transform(go, transform.matrix());
        }
    }

    pub fn step_simulation(
        &mut self,
        time: &Time,
        config: &PhysicsConfiguration,
    ) -> (
        Vec<rapier3d::geometry::CollisionEvent>,
        Vec<(ColliderHandle, ColliderHandle, f32)>,
    ) {
        self.events.clear();

        let collector = PhysicsEventCollector::default();

        // The frame's delta is scaled already.
        self.accumulated_time += time.delta_time;
        while self.accumulated_time >= Self::TIME_STEP {
            self.apply_pending_motion();
            self.integration_parameters.dt = Self::TIME_STEP;
            self.physics_pipeline.step(
                &config.gravity,
                &self.integration_parameters,
                &mut self.islands,
                &mut self.broad_phase,
                &mut self.narrow_phase,
                &mut self.bodies,
                &mut self.colliders,
                &mut self.impulse_joints,
                &mut self.multibody_joints,
                &mut self.ccd_solver,
                Some(&mut self.query_pipeline),
                &(),
                &collector,
            );
            self.accumulated_time -= Self::TIME_STEP;
        }

        collector.take()
    }
}

/// Collects Rapier physics events during `step_simulation()`.
///
/// `Mutex` is needed because Rapier's `EventHandler` requires `Sync`
/// (the handler is called via `&self`). No `Arc` — the collector owns
/// the vecs outright and is consumed via `take()` after stepping.
#[derive(Default)]
struct PhysicsEventCollector {
    collisions: Mutex<Vec<rapier3d::geometry::CollisionEvent>>,
    forces: Mutex<Vec<(ColliderHandle, ColliderHandle, f32)>>,
}

impl PhysicsEventCollector {
    fn take(
        self,
    ) -> (
        Vec<rapier3d::geometry::CollisionEvent>,
        Vec<(ColliderHandle, ColliderHandle, f32)>,
    ) {
        (
            self.collisions.into_inner().unwrap(),
            self.forces.into_inner().unwrap(),
        )
    }
}

impl EventHandler for PhysicsEventCollector {
    fn handle_collision_event(
        &self,
        _bodies: &RigidBodySet,
        _colliders: &ColliderSet,
        event: rapier3d::geometry::CollisionEvent,
        _contact_pair: Option<&ContactPair>,
    ) {
        self.collisions.lock().unwrap().push(event);
    }

    fn handle_contact_force_event(
        &self,
        _dt: Real,
        _bodies: &RigidBodySet,
        _colliders: &ColliderSet,
        contact_pair: &ContactPair,
        total_force_magnitude: Real,
    ) {
        self.forces.lock().unwrap().push((
            contact_pair.collider1,
            contact_pair.collider2,
            total_force_magnitude,
        ));
    }
}

/// A velocity change queued on a rigid body, which reaches Rapier before the
/// next physics step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum RigidBodyMotion {
    /// Replaces the linear velocity, in world units per second.
    LinearVelocity(Vector3<f32>),
    /// Replaces the angular velocity, in radians per second about each world
    /// axis.
    AngularVelocity(Vector3<f32>),
    /// Adds an impulse at the centre of mass.
    Impulse(Vector3<f32>),
    /// Adds a torque impulse.
    TorqueImpulse(Vector3<f32>),
}

/// What [`PhysicsContext::sync_rigid_bodies`] does for one rigid body, read
/// from the scene before its physics world changes.
enum RigidBodySync {
    /// Adds the object's new body.
    Insert(Entity, Box<RigidBody>),
    /// Reapplies a written component, and whether it is enabled, to a body.
    Apply(RigidBodyHandle, ComponentRigidBody, bool),
}

/// What [`PhysicsContext::sync_colliders`] does for one collider, read from
/// the scene before its physics world changes.
enum ColliderSync {
    /// Adds the object's new collider, attached to the body if it has one.
    Insert(GameObject, Box<Collider>, Option<RigidBodyHandle>),
    /// Reapplies a shape, a component, and whether it is enabled, to a
    /// collider.
    Apply(ColliderHandle, SharedShape, ComponentCollider, bool),
    /// Removes the object's collider, whose component makes no shape now.
    Remove(Entity, ColliderHandle),
}
