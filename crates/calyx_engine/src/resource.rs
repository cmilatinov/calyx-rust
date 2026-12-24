use crate::audio::AudioManager;
use crate::core::Time;
use crate::input::InputState;
use crate::net::Network;
use crate::physics::PhysicsConfiguration;
use crate::runtime::HostCommands;
use crate::steam::Steam;
pub use calyx_engine_derive::Resource;
use std::any::{Any, TypeId};
use std::collections::HashMap;

/// Marker trait for values stored inside a [`ResourceMap`].
pub trait Resource: Any {}

impl dyn Resource {
    /// Returns `true` when this resource is a `T`.
    pub fn is<T: Resource>(&self) -> bool {
        let resource: &dyn Any = self;
        resource.is::<T>()
    }

    /// Downcasts this resource to `T` by shared reference.
    pub fn downcast_ref<T: Resource>(&self) -> Option<&T> {
        let resource: &dyn Any = self;
        resource.downcast_ref()
    }

    /// Downcasts this resource to `T` by mutable reference.
    pub fn downcast_mut<T: Resource>(&mut self) -> Option<&mut T> {
        let resource: &mut dyn Any = self;
        resource.downcast_mut()
    }
}

/// The runtime resources a game loop updates the scene with: the engine's
/// built-ins as fields, and the resources a project or host adds in
/// `extensions`.
#[derive(Default)]
pub struct Resources {
    /// Frame time and fixed-tick conversion.
    pub time: Time,
    /// Plays sounds.
    pub audio: AudioManager,
    /// The active client, the optional host server and replication state.
    pub network: Network,
    /// Gravity and the other physics settings.
    pub physics_configuration: PhysicsConfiguration,
    /// The action map and the input state carried across frames.
    pub input: InputState,
    /// The commands game code issued for its host this frame: see
    /// [`HostCommand`](crate::runtime::HostCommand).
    pub host_commands: HostCommands,
    /// The connection to Steam, which only the standalone player starts.
    pub steam: Steam,
    /// Resources added by project code or the host, by type.
    pub extensions: ResourceMap,
}

/// Type-keyed storage for the resources project code or a host adds.
#[derive(Default)]
pub struct ResourceMap {
    inner: HashMap<TypeId, Box<dyn Resource>>,
}

impl ResourceMap {
    #[inline]
    /// Inserts `resource`, replacing any existing value of the same type.
    pub fn insert<T: Resource>(&mut self, resource: T) {
        self.inner.insert(TypeId::of::<T>(), Box::new(resource));
    }

    #[inline]
    /// Inserts `T::default()`.
    pub fn insert_default<T: Resource + Default>(&mut self) {
        self.insert(T::default());
    }

    #[inline]
    /// Removes and returns the resource of type `T`.
    pub fn remove<T: Resource>(&mut self) -> Option<T> {
        let resource: Box<dyn Any> = self.inner.remove(&TypeId::of::<T>())?;
        resource.downcast().ok().map(|resource| *resource)
    }

    #[inline]
    /// Returns the resource of type `T`.
    pub fn resource<T: Resource>(&self) -> Option<&T> {
        self.inner
            .get(&TypeId::of::<T>())
            .and_then(|r| r.downcast_ref())
    }

    #[inline]
    /// Returns the mutable resource of type `T`.
    pub fn resource_mut<T: Resource>(&mut self) -> Option<&mut T> {
        self.inner
            .get_mut(&TypeId::of::<T>())
            .and_then(|r| r.downcast_mut())
    }

    #[inline]
    /// Returns mutable references to two distinct resources when both exist.
    pub fn resource_pair_mut<T1: Resource, T2: Resource>(&mut self) -> Option<(&mut T1, &mut T2)> {
        let id1 = TypeId::of::<T1>();
        let id2 = TypeId::of::<T2>();
        match self.inner.get_disjoint_mut([&id1, &id2]) {
            [Some(value1), Some(value2)] => {
                if let (Some(value1), Some(value2)) =
                    (value1.downcast_mut::<T1>(), value2.downcast_mut::<T2>())
                {
                    Some((value1, value2))
                } else {
                    None
                }
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
