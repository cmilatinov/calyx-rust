//! What a surface's mesh is generated from: its settings and the colliders
//! that count, read from the scene.

use nalgebra::{Isometry3, Translation3};
use nalgebra_glm::Vec3;
use rapier3d::parry::bounding_volume::BoundingVolume;
use rapier3d::parry::shape::TypedShape;
use rapier3d::prelude::{Aabb, SharedShape};

use crate::component::{ColliderShape, ComponentCollider, ComponentRigidBody, RigidBodyType};
use crate::navigation::{Agent, ComponentNavMeshSurface, GenerateError, NavMesh, Shape, WalkBox};
use crate::physics::{MeshShapeKind, MeshShapes, PhysicsContext};
use crate::scene::{GameObject, Scene};

/// How many sides a round shape gets.
const ROUND_SIDES: u32 = 16;
/// How far a collider must move, in world units, or turn, in radians, to count
/// as moved. Physics writes the pose of every body back on each frame, and the
/// rounding makes even fixed ones creep.
const MOVED: f32 = 0.01;
const TURNED: f32 = 0.001;

/// Everything that decides what a surface's mesh looks like. It reads nothing
/// else, so another thread can generate the mesh.
#[derive(Clone, PartialEq)]
pub(super) struct BuildInput {
    agent: Agent,
    walk_box: WalkBox,
    colliders: Vec<StillCollider>,
}

/// An enabled collider that does not move.
#[derive(Clone)]
pub(super) struct StillCollider {
    groups: u32,
    source: ColliderShape,
    shape: SharedShape,
    /// Whether the object's scale mirrors the shape.
    is_mirrored: bool,
    position: Isometry3<f32>,
}

impl PartialEq for StillCollider {
    fn eq(&self, other: &Self) -> bool {
        // A mesh keeps its shape until it reloads or its scale changes.
        let is_same_mesh = || std::ptr::addr_eq(&*self.shape.0, &*other.shape.0);
        self.groups == other.groups
            && self.source == other.source
            && self.is_mirrored == other.is_mirrored
            && !self.has_moved(other)
            && (PhysicsContext::primitive_shape(&self.source).is_some() || is_same_mesh())
    }
}

impl StillCollider {
    fn has_moved(&self, other: &Self) -> bool {
        let (from, to) = (&self.position, &other.position);
        (from.translation.vector - to.translation.vector).norm() > MOVED
            || from.rotation.angle_to(&to.rotation) > TURNED
    }

    /// All of `scene`'s, whatever surface they are for. `shapes` keeps the
    /// shapes of mesh colliders from call to call.
    pub(super) fn collect(scene: &Scene, shapes: &mut MeshShapes) -> Vec<Self> {
        shapes.begin(scene.registries());
        let mut colliders: Vec<_> = scene
            .query::<ComponentCollider>()
            .filter(|&(object, _)| {
                scene.is_component_enabled::<ComponentCollider>(object) && is_still(scene, object)
            })
            .filter_map(|(object, collider)| {
                let transform = scene.world_transform(object);
                let mut mesh_shape =
                    |kind, mesh| shapes.get(scene.registries(), kind, mesh, transform.scale);
                let shape = match &collider.shape {
                    ColliderShape::ConvexHull { mesh } => {
                        mesh_shape(MeshShapeKind::ConvexHull, mesh)
                    }
                    ColliderShape::TriangleMesh { mesh } => {
                        mesh_shape(MeshShapeKind::TriangleMesh, mesh)
                    }
                    primitive => PhysicsContext::primitive_shape(primitive),
                }?;
                let collider = Self {
                    groups: collider.groups.memberships,
                    source: collider.shape.clone(),
                    shape,
                    is_mirrored: transform.scale.product() < 0.0,
                    position: Isometry3::from_parts(
                        Translation3::from(transform.position),
                        transform.rotation,
                    ),
                };
                Some((scene.uuid(object), collider))
            })
            .collect();
        shapes.end();
        // The query's order changes when any object gains a component, which
        // must not count as a change of the colliders.
        colliders.sort_unstable_by_key(|(id, _)| *id);
        colliders
            .into_iter()
            .map(|(_, collider)| collider)
            .collect()
    }

    /// Its surface in world space, or `None` for a shape no collider component
    /// makes.
    fn world_shape(&self) -> Option<Shape> {
        let sides = ROUND_SIDES;
        let (points, triangles) = match self.shape.as_typed_shape() {
            TypedShape::Ball(ball) => ball.to_trimesh(sides, sides),
            TypedShape::Capsule(capsule) => capsule.to_trimesh(sides, sides),
            TypedShape::Cuboid(cuboid) => cuboid.to_trimesh(),
            TypedShape::Cone(cone) => cone.to_trimesh(sides),
            TypedShape::ConvexPolyhedron(hull) => hull.to_trimesh(),
            TypedShape::TriMesh(mesh) => (mesh.vertices().to_vec(), mesh.indices().to_vec()),
            _ => return None,
        };
        let is_triangle_mesh = matches!(self.source, ColliderShape::TriangleMesh { .. });
        let points: Vec<Vec3> = points
            .iter()
            .map(|point| (self.position * point).coords)
            .collect();
        let is_flipped = is_triangle_mesh && self.is_mirrored;
        Some(Shape {
            triangles: triangles
                .iter()
                .map(|&[a, b, c]| if is_flipped { [a, c, b] } else { [a, b, c] })
                .map(|triangle| triangle.map(|index| points[index as usize]))
                .collect(),
            is_convex: !is_triangle_mesh,
        })
    }
}

/// Whether a collider on `object` is on a fixed body or on none.
pub(super) fn is_still(scene: &Scene, object: GameObject) -> bool {
    PhysicsContext::collider_body(scene, object).is_none_or(|body| {
        scene.is_component_enabled::<ComponentRigidBody>(body)
            && scene.read_component::<ComponentRigidBody, _, _>(body, |body| body.ty)
                == Some(RigidBodyType::Fixed)
    })
}

impl BuildInput {
    /// The input of the surface on `object`, with those of `colliders` that
    /// count for it. `None` when the object has no surface.
    pub(super) fn new(
        scene: &Scene,
        object: GameObject,
        colliders: &[StillCollider],
    ) -> Option<Self> {
        let position = scene.world_transform(object).position;
        scene.read_component::<ComponentNavMeshSurface, _, _>(object, |surface| {
            let walk_box = surface.walk_box(position);
            let bounds = Aabb::new(walk_box.min.into(), walk_box.max.into());
            Self {
                agent: surface.agent(),
                walk_box,
                colliders: colliders
                    .iter()
                    .filter(|collider| {
                        collider.groups & surface.groups.0 != 0
                            && collider
                                .shape
                                .compute_aabb(&collider.position)
                                .intersects(&bounds)
                    })
                    .cloned()
                    .collect(),
            }
        })
    }

    pub(super) fn generate(&self) -> Result<NavMesh, GenerateError> {
        let shapes: Vec<_> = self
            .colliders
            .iter()
            .filter_map(StillCollider::world_shape)
            .collect();
        NavMesh::generate(&shapes, &self.walk_box, &self.agent)
    }
}
