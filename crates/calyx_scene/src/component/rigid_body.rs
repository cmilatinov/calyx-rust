use crate as calyx_engine;
use crate::component::component;
use crate::physics::RigidBodyMotion;
use crate::reflect::Reflect;
use crate::scene::{GameObject, Scene};
use crate::utils::TypeUuid;
use nalgebra_glm::Vec3;
use rapier3d::dynamics;
use serde::{Deserialize, Serialize};

/// How a rigid body moves.
// Saved by variant name, so a rename breaks saved scenes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, TypeUuid, Serialize, Deserialize, Reflect)]
#[uuid = "187b0475-fcfa-4c36-88a6-c2d35510fd51"]
pub enum RigidBodyType {
    /// Moved by physics: forces, gravity and contacts.
    Dynamic,
    /// Never moves.
    Fixed,
    /// Moved by writing the object's transform. It pushes dynamic bodies and
    /// nothing pushes it.
    KinematicPositionBased,
    /// Moved by the velocity set on it. It pushes dynamic bodies and nothing
    /// pushes it.
    KinematicVelocityBased,
}

impl From<RigidBodyType> for dynamics::RigidBodyType {
    fn from(ty: RigidBodyType) -> Self {
        match ty {
            RigidBodyType::Dynamic => Self::Dynamic,
            RigidBodyType::Fixed => Self::Fixed,
            RigidBodyType::KinematicPositionBased => Self::KinematicPositionBased,
            RigidBodyType::KinematicVelocityBased => Self::KinematicVelocityBased,
        }
    }
}

/// Physics rigid-body component for dynamic or kinematic simulation.
// Physics leaves a disabled rigid body out of the simulation.
#[component(uuid = "8cac1bae-e3c3-4ee6-b672-7689e9c10f7e", can_disable)]
#[derive(Clone)]
#[reflect_attr(name = "Rigid Body")]
#[serde(default)]
pub struct ComponentRigidBody {
    /// How the body moves.
    #[reflect_attr(name = "Type")]
    pub ty: RigidBodyType,
    /// Mass value used by the physics backend.
    pub mass: f32,
    /// Gravity multiplier applied to this rigid body.
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub gravity_scale: f32,
    /// Whether the body may enter Rapier's sleep state.
    pub can_sleep: bool,
}

impl Default for ComponentRigidBody {
    fn default() -> Self {
        Self {
            ty: RigidBodyType::Dynamic,
            mass: 100.0,
            gravity_scale: 1.0,
            can_sleep: true,
        }
    }
}

/// Velocity changes on the rigid body of a game object, for hooks and game
/// code holding the scene.
///
/// Each change is queued and reaches Rapier before the scene's next physics
/// step, in call order, waking the body. A body created this frame, whose
/// Rapier body the next [`Scene::prepare`] creates, keeps its changes until
/// then. A setter returns `false`, and queues nothing, when `game_object`
/// holds no rigid body. Rapier changes only dynamic bodies, and a velocity on
/// a kinematic velocity-based one.
impl ComponentRigidBody {
    /// Sets the linear velocity of `game_object`'s body, in world units per
    /// second.
    pub fn set_linear_velocity(scene: &mut Scene, game_object: GameObject, velocity: Vec3) -> bool {
        Self::queue(
            scene,
            game_object,
            RigidBodyMotion::LinearVelocity(velocity),
        )
    }

    /// Sets the angular velocity of `game_object`'s body, in radians per
    /// second about each world axis.
    pub fn set_angular_velocity(
        scene: &mut Scene,
        game_object: GameObject,
        velocity: Vec3,
    ) -> bool {
        Self::queue(
            scene,
            game_object,
            RigidBodyMotion::AngularVelocity(velocity),
        )
    }

    /// Applies `impulse`, in mass times world units per second, at the
    /// centre of mass of `game_object`'s body: its linear velocity changes by
    /// `impulse` over its mass.
    pub fn apply_impulse(scene: &mut Scene, game_object: GameObject, impulse: Vec3) -> bool {
        Self::queue(scene, game_object, RigidBodyMotion::Impulse(impulse))
    }

    /// Applies the torque impulse `impulse` to `game_object`'s body: its
    /// angular velocity changes by its inverse world inertia times `impulse`.
    pub fn apply_torque_impulse(scene: &mut Scene, game_object: GameObject, impulse: Vec3) -> bool {
        Self::queue(scene, game_object, RigidBodyMotion::TorqueImpulse(impulse))
    }

    /// The linear velocity of `game_object`'s body as of the last physics
    /// step and the changes applied before it, or `None` while it has no
    /// Rapier body.
    pub fn linear_velocity(scene: &Scene, game_object: GameObject) -> Option<Vec3> {
        scene.physics().linear_velocity(game_object.entity())
    }

    /// The angular velocity of `game_object`'s body, in radians per second,
    /// as [`Self::linear_velocity`] reads it.
    pub fn angular_velocity(scene: &Scene, game_object: GameObject) -> Option<Vec3> {
        scene.physics().angular_velocity(game_object.entity())
    }

    fn queue(scene: &mut Scene, game_object: GameObject, motion: RigidBodyMotion) -> bool {
        if !scene.has::<Self>(game_object) {
            return false;
        }
        scene
            .physics_mut()
            .queue_motion(game_object.entity(), motion);
        true
    }
}
